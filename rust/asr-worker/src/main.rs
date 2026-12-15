//! stdin is mono 16 kHz signed little-endian PCM from the parent's ffmpeg.
//! Only the parent publishes the VTT after both pipeline processes succeed.
use std::{
    env,
    ffi::{c_void, CStr, CString},
    fs, io,
    io::{Read, Write},
    process::ExitCode,
};
use whisper_rs::whisper_rs_sys as sys;

fn cpu_variant() -> &'static str {
    #[cfg(all(windows, target_arch = "x86_64"))]
    if is_x86_feature_detected!("avx2")
        && is_x86_feature_detected!("fma")
        && is_x86_feature_detected!("f16c")
        && is_x86_feature_detected!("bmi1")
        && is_x86_feature_detected!("bmi2")
    {
        return "avx2";
    }
    "portable"
}

fn pcm(mut source: impl Read) -> io::Result<Vec<f32>> {
    let mut samples = Vec::new();
    let mut buf = [0u8; 32768];
    let mut carry = 0;
    loop {
        let n = source.read(&mut buf[carry..])?;
        if n == 0 {
            if carry != 0 || samples.is_empty() {
                return Err(io::Error::new(
                    io::ErrorKind::InvalidData,
                    "empty or incomplete PCM",
                ));
            }
            return Ok(samples);
        }
        let len = n + carry;
        samples.extend(
            buf[..len]
                .chunks_exact(2)
                .map(|b| i16::from_le_bytes([b[0], b[1]]) as f32 / 32768.0),
        );
        carry = len % 2;
        buf[0] = buf[len - 1];
    }
}

fn timestamp(ticks: i64) -> String {
    let t = ticks.max(0);
    format!(
        "{:02}:{:02}:{:02}.{:03}",
        t / 360000,
        t / 6000 % 60,
        t / 100 % 60,
        t % 100 * 10
    )
}

fn cue(start: i64, end: i64, text: &str) -> String {
    let text = text.trim().replace(['\r', '\n'], " ").replace("-->", "->");
    if text.is_empty() {
        return String::new();
    }
    format!(
        "{} --> {}\n{}\n\n",
        timestamp(start),
        timestamp(end.max(start + 1)),
        text
    )
}

fn progress(value: i32) {
    // Never unwind through the C callback when the parent closes the pipe.
    let mut out = io::stdout().lock();
    if writeln!(out, "{{\"progress\":{value}}}")
        .and_then(|_| out.flush())
        .is_err()
    {
        std::process::exit(1);
    }
}

unsafe extern "C" fn report(
    _: *mut sys::whisper_context,
    _: *mut sys::whisper_state,
    percent: i32,
    _: *mut c_void,
) {
    progress(percent.clamp(0, 99));
}

struct Context(*mut sys::whisper_context);

impl Drop for Context {
    fn drop(&mut self) {
        // SAFETY: constructed only from a successful init and uniquely owned.
        unsafe { sys::whisper_free(self.0) }
    }
}

type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;

fn transcribe(model: &CStr, language: &CStr, samples: &[f32]) -> Result<String> {
    whisper_rs::install_logging_hooks();
    let n = i32::try_from(samples.len())?;
    // The high-level SamplingStrategy cannot set both beam width and the
    // best-of count used by whisper.cpp on non-zero temperature retries.
    // SAFETY: both C strings and PCM outlive the synchronous call. No pointers
    // escape. The text is borrowed only until the next call or context drop.
    unsafe {
        let mut options = sys::whisper_context_default_params();
        options.use_gpu = cfg!(target_os = "macos");
        let ptr = sys::whisper_init_from_file_with_params(model.as_ptr(), options);
        if ptr.is_null() {
            return Err("could not load Whisper model".into());
        }
        let ctx = Context(ptr);
        let mut params = sys::whisper_full_default_params(
            sys::whisper_sampling_strategy_WHISPER_SAMPLING_BEAM_SEARCH,
        );
        params.language = language.as_ptr();
        params.beam_search.beam_size = 5;
        params.greedy.best_of = 5;
        params.no_context = false;
        params.n_threads =
            std::thread::available_parallelism().map_or(4, |n| n.get().min(8) as i32);
        params.print_progress = false;
        params.print_realtime = false;
        params.print_timestamps = false;
        params.progress_callback = Some(report);
        if sys::whisper_full(ctx.0, params, samples.as_ptr(), n) != 0 {
            return Err("Whisper transcription failed".into());
        }
        let mut vtt = String::from("WEBVTT\n\n");
        for i in 0..sys::whisper_full_n_segments(ctx.0) {
            let text = sys::whisper_full_get_segment_text(ctx.0, i);
            if text.is_null() {
                return Err("missing Whisper segment".into());
            }
            vtt.push_str(&cue(
                sys::whisper_full_get_segment_t0(ctx.0, i),
                sys::whisper_full_get_segment_t1(ctx.0, i),
                &CStr::from_ptr(text).to_string_lossy(),
            ));
        }
        Ok(vtt)
    }
}

fn run() -> Result<()> {
    let args: Vec<_> = env::args().skip(1).collect();
    if args == ["--cpu"] {
        println!("{}", cpu_variant());
        return Ok(());
    }
    let [model, language, output] = args.as_slice() else {
        return Err("usage: asr-worker MODEL LANGUAGE|auto OUTPUT.vtt".into());
    };
    let language = language.to_lowercase();
    if language != "auto" && whisper_rs::get_lang_id(&language).is_none() {
        return Err("unsupported Whisper language".into());
    }
    let samples = pcm(io::stdin().lock())?;
    let vtt = transcribe(
        &CString::new(model.as_str())?,
        &CString::new(language)?,
        &samples,
    )?;
    fs::write(output, vtt)?;
    progress(100);
    Ok(())
}

fn main() -> ExitCode {
    match run() {
        Ok(()) => ExitCode::SUCCESS,
        Err(err) => {
            eprintln!("{err}");
            ExitCode::FAILURE
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn signed_little_endian_pcm() {
        let bytes = [0, 128, 0, 0, 255, 127];
        assert_eq!(pcm(&bytes[..]).unwrap(), [-1., 0., 32767. / 32768.]);
        assert!(pcm(&bytes[..5]).is_err());
        assert!(pcm(io::empty()).is_err());
    }

    #[test]
    fn vtt_centiseconds_and_multilingual_text() {
        assert_eq!(
            cue(365999, 366001, "  你好\n🌍 --> x "),
            "01:00:59.990 --> 01:01:00.010\n你好 🌍 -> x\n\n"
        );
        assert_eq!(cue(0, 0, " "), "");
        assert_eq!(cue(1, 1, "Hi"), "00:00:00.010 --> 00:00:00.020\nHi\n\n");
    }
}
