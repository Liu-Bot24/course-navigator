use crate::{
    processes::{self, tool},
    ytdlp::Run,
};
use navigator_core::{bad, simplify, string, subtitles, Result};
use serde_json::{json, Value as V};
use sha2::{Digest, Sha256};
use std::{
    env, fs,
    path::{Path, PathBuf},
    process::Stdio,
    time::Duration,
};
use tokio::io::{AsyncReadExt, AsyncWriteExt};

const SIZE: u64 = 147_951_465;
const HASH: &str = "60ed5bc3dd14eea856493d334349b405782ddcaf0028d4b5df4088345fba2efe";
const URL: &str = "https://huggingface.co/ggerganov/whisper.cpp/resolve/main/ggml-base.bin";
fn env_value(ctx: &Run, name: &str) -> Option<String> {
    ctx.environment.var(name).filter(|s| !s.trim().is_empty())
}
fn root(data: &Path, configured: Option<String>) -> PathBuf {
    // Dev service never defaults to a production installation's model directory.
    configured.map_or_else(|| data.join("models"), |p| processes::expand(p.trim()))
}
struct Model<'a> {
    url: &'a str,
    size: u64,
    hash: &'a str,
}
async fn model(ctx: &Run) -> Result<PathBuf> {
    let url =
        env_value(ctx, "COURSE_NAVIGATOR_WHISPER_MODEL_URL").unwrap_or_else(|| URL.to_string());
    Model {
        url: &url,
        size: SIZE,
        hash: HASH,
    }
    .ensure(
        ctx,
        root(&ctx.data, env_value(ctx, "COURSE_NAVIGATOR_MODEL_DIR")),
    )
    .await
}
impl Model<'_> {
    async fn verified(&self, ctx: &Run, path: &Path) -> Result<bool> {
        if !path.metadata().is_ok_and(|m| m.len() == self.size) {
            return Ok(false);
        }
        let mut f = tokio::fs::File::open(path).await?;
        let mut digest = Sha256::new();
        let mut buf = vec![0; 1024 * 1024];
        loop {
            ctx.check()?;
            let n = f.read(&mut buf).await?;
            if n == 0 {
                break;
            }
            digest.update(&buf[..n])
        }
        Ok(format!("{:x}", digest.finalize()) == self.hash)
    }
    fn resume(&self, status: u16, offset: u64, range: &str) -> Result<u64> {
        match status {
            200 => Ok(0),
            206 if range == format!("bytes {offset}-{}/{}", self.size - 1, self.size) => Ok(offset),
            206 => Err(bad("本地 ASR 模型下载范围不匹配")),
            _ => Err(bad(&format!("本地 ASR 模型下载失败 (HTTP {status})"))),
        }
    }
    async fn download(&self, ctx: &Run, part: &Path) -> Result<()> {
        let mut offset = part.metadata().map_or(0, |m| m.len());
        let network = |_| bad("本地 ASR 模型下载失败，请检查网络后重试");
        let timeout = Duration::from_secs(30);
        let client = crate::network::client(&ctx.environment)?
            .connect_timeout(timeout)
            .read_timeout(timeout)
            .build()
            .map_err(network)?;

        let mut request = client
            .get(self.url.trim())
            .header("Accept-Encoding", "identity");
        if offset != 0 {
            request = request.header("Range", format!("bytes={offset}-"))
        }
        let mut response = request.send().await.map_err(network)?;
        offset = self.resume(
            response.status().as_u16(),
            offset,
            response
                .headers()
                .get("content-range")
                .and_then(|v| v.to_str().ok())
                .unwrap_or(""),
        )?;
        let mut file = tokio::fs::OpenOptions::new()
            .create(true)
            .write(true)
            .truncate(offset == 0)
            .append(offset > 0)
            .open(part)
            .await?;
        let mut last = None;
        while let Some(block) = response.chunk().await.map_err(network)? {
            ctx.check()?;
            offset += block.len() as u64;
            if offset > self.size {
                return Err(bad("本地 ASR 模型大小不匹配"));
            }
            file.write_all(&block).await?;
            let n = (offset * 100 / self.size) as u8;
            if last != Some(n) {
                ctx.progress("asr", 33 + n / 5, &format!("正在下载本地 ASR 模型 {n}%"));
                last = Some(n)
            }
        }
        file.flush().await?;
        if offset != self.size {
            return Err(bad("本地 ASR 模型下载中断，重试可继续下载"));
        }
        Ok(())
    }
    async fn ensure(&self, ctx: &Run, root: PathBuf) -> Result<PathBuf> {
        ctx.check()?;

        fs::create_dir_all(&root)?;
        let path = root.join("ggml-base.bin");
        let part = root.join("ggml-base.bin.part");
        let lock = fs::File::options()
            .create(true)
            .truncate(false)
            .read(true)
            .write(true)
            .open(root.join("ggml-base.bin.lock"))?;
        loop {
            ctx.check()?;
            match lock.try_lock() {
                Ok(()) => break,
                Err(std::fs::TryLockError::WouldBlock) => {
                    ctx.progress("asr", 32, "正在等待本地 ASR 模型");
                    tokio::time::sleep(Duration::from_millis(200)).await
                }
                Err(std::fs::TryLockError::Error(e)) => return Err(e.into()),
            }
        }
        if self.verified(ctx, &path).await? {
            return Ok(path);
        }
        if part.metadata().is_ok_and(|m| m.len() >= self.size) {
            if self.verified(ctx, &part).await? {
                fs::rename(&part, &path)?;
                return Ok(path);
            }
            fs::remove_file(&part)?
        }
        let mut resumed = part.metadata().is_ok_and(|m| m.len() > 0);
        loop {
            ctx.check()?;
            ctx.progress("asr", 33, "正在连接本地 ASR 模型下载站");
            tokio::select! {_=ctx.token.cancelled()=>return Err(bad("ASR was cancelled")),result=self.download(ctx,&part)=>result?}
            ctx.progress("asr", 54, "正在校验本地 ASR 模型");
            if self.verified(ctx, &part).await? {
                ctx.check()?;
                fs::rename(&part, &path)?;
                return Ok(path);
            }
            fs::remove_file(&part)?;
            if !resumed {
                return Err(bad("本地 ASR 模型 SHA-256 校验失败"));
            }
            resumed = false
        }
    }
}
fn virtualenv(root: &Path) -> Option<PathBuf> {
    let path = root.join(if cfg!(windows) {
        "Scripts/whisper.exe"
    } else {
        "bin/whisper"
    });
    path.is_file().then_some(path)
}
fn language(s: &str) -> &str {
    match s {
        "zh" | "zh-CN" | "zh-Hans" | "zh-Hant" | "zh-TW" => "Chinese",
        "" => "auto",
        // Whisper accepts a base language (en), not a locale (en-US).
        _ => s.split(['-', '_']).next().unwrap_or(s),
    }
}
pub(crate) async fn select_worker(
    environment: &navigator_core::settings::Environment,
    worker: PathBuf,
    token: &tokio_util::sync::CancellationToken,
) -> PathBuf {
    let optimized = worker.with_file_name("asr-worker-avx2.exe");
    if cfg!(all(windows, target_arch = "x86_64"))
        && optimized.is_file()
        && processes::run(environment, &worker, &["--cpu"], token, 5, |_| {})
            .await
            .is_ok_and(|o| o.success && o.stdout == "avx2")
    {
        optimized
    } else {
        worker
    }
}
async fn pipe(ctx: &Run, source: &Path, subtitle: &Path, lang: &str) -> Result<()> {
    let worker = tool("asr-worker")
        .or_else(|| {
            // Keep the development fallback without embedding a builder's
            // source directory in distributed launchers.
            let target = if cfg!(debug_assertions) {
                Path::new(env!("CARGO_MANIFEST_DIR")).join("../target")
            } else {
                env::current_exe()
                    .ok()?
                    .ancestors()
                    .find(|p| p.ends_with("rust/target"))?
                    .to_path_buf()
            };
            let p = target
                .join("bin")
                .join(if cfg!(all(windows, target_arch = "aarch64")) {
                    "windows-arm64"
                } else {
                    ""
                })
                .join(format!("asr-worker{}", env::consts::EXE_SUFFIX));
            p.is_file().then_some(p)
        })
        .ok_or_else(|| {
            bad("未找到本地 ASR 程序，请检查 asr-worker 或 COURSE_NAVIGATOR_WHISPER_BINARY")
        })?;
    let ffmpeg = tool("ffmpeg").ok_or_else(|| bad("本地 ASR 需要 ffmpeg"))?;
    let worker = select_worker(&ctx.environment, worker, &ctx.token).await;
    let model = model(ctx).await?;
    pipeline(ctx, source, subtitle, lang, &ffmpeg, &worker, &model).await
}
pub(crate) async fn pipeline(
    ctx: &Run,
    source: &Path,
    subtitle: &Path,
    lang: &str,
    ffmpeg: &Path,
    worker: &Path,
    model: &Path,
) -> Result<()> {
    ctx.check()?;
    ctx.progress("asr", 55, "本地 ASR 正在解码音频");
    let (input, output) = std::io::pipe()?;
    let path = source.to_string_lossy();
    let mut args = vec!["-nostdin", "-loglevel", "error"];
    if ctx.desktop_progress.is_some() {
        // A remote payload is never a playlist, URL or arbitrary local file.
        args.extend(["-protocol_whitelist", "file,pipe", "-f", "mp3"]);
    }
    args.extend([
        "-i", &path, "-vn", "-ar", "16000", "-ac", "1", "-f", "s16le", "pipe:1",
    ]);
    let mut decoder = processes::spawn(
        &ctx.environment,
        ffmpeg,
        &args,
        Stdio::null(),
        output.into(),
    )?;

    let mut child = processes::spawn(
        &ctx.environment,
        worker,
        &[&model.to_string_lossy(), lang, &subtitle.to_string_lossy()],
        input.into(),
        Stdio::piped(),
    )?;
    let mut err = decoder.stderr().take().unwrap();
    let mut buffer = Vec::new();
    let report = |s: &str| {
        if let Ok(v) = serde_json::from_str::<V>(s) {
            if let Some(p) = v["progress"].as_i64() {
                let p = p.clamp(0, 100);
                ctx.progress(
                    "asr",
                    (56 + p * 35 / 100) as u8,
                    &format!("本地 ASR 正在转写音频 {p}%"),
                )
            }
        }
    };
    let worker = async {
        let result = processes::collect(child.as_mut(), &ctx.token, 0, report).await;
        if !result.as_ref().is_ok_and(|o| o.success) {
            let _ = decoder.start_kill();
        }
        let status = tokio::time::timeout(Duration::from_secs(5), decoder.wait()).await;
        if status.is_err() {
            let _ = decoder.start_kill();
            let _ = decoder.wait().await;
        }
        Ok::<_, navigator_core::Error>((
            result?,
            status.is_ok_and(|s| s.is_ok_and(|v| v.success())),
        ))
    };
    let (output, _) = tokio::join!(worker, err.read_to_end(&mut buffer));
    let (out, success) = output?;
    if !success || !out.success {
        let text = format!("{} {}", String::from_utf8_lossy(&buffer), out.stderr);
        return Err(bad(if text.trim().is_empty() {
            "本地 ASR 转写失败"
        } else {
            text.trim()
        }));
    }
    Ok(())
}
pub async fn transcribe(
    ctx: &Run,
    r: &V,
    dir: &Path,
    id: &str,
    source: Option<&Path>,
) -> Result<V> {
    ctx.check()?;
    let file;
    let explicit = env_value(ctx, "COURSE_NAVIGATOR_WHISPER_BINARY");
    let wav = dir.join(format!("{id}.wav"));
    let source = if let Some(path) = source {
        ctx.progress("asr", 3, "正在准备本地视频 ASR 音频");
        if explicit.is_some() {
            let ff = tool("ffmpeg").ok_or_else(|| bad("本地视频 ASR 需要 ffmpeg 来抽取音频"))?;
            let o = processes::run(
                &ctx.environment,
                &ff,
                &[
                    "-y",
                    "-i",
                    &path.to_string_lossy(),
                    "-vn",
                    "-ac",
                    "1",
                    "-ar",
                    "16000",
                    &wav.to_string_lossy(),
                ],
                &ctx.token,
                0,
                |_| {},
            )
            .await?;
            if !o.success || !wav.exists() {
                return Err(bad(if o.stderr.is_empty() {
                    "ffmpeg failed to extract local video audio"
                } else {
                    &o.stderr
                }));
            }
            wav.as_path()
        } else {
            path
        }
    } else {
        ctx.progress("asr", 3, "正在准备本地 ASR 音频");
        file = ctx.audio(r, dir, id, false).await?;
        ctx.progress("asr", 32, "音频已抽取，正在启动本地 ASR");
        &file
    };
    let lang = language(string(&r["language"]));
    let subtitle = dir.join("transcript.vtt");
    let legacy = explicit.map(|s| processes::expand(s.trim())).or_else(|| {
        if tool("asr-worker").is_some() {
            return None;
        }
        tool("whisper")
            .or_else(|| std::env::var_os("VIRTUAL_ENV").and_then(|v| virtualenv(Path::new(&v))))
    });
    if let Some(binary) = legacy {
        let path = source.to_string_lossy();
        let target = dir.to_string_lossy();
        let mut cmd = vec![
            path.as_ref(),
            "--model",
            "base",
            "--output_format",
            "vtt",
            "--output_dir",
            &target,
        ];
        if lang != "auto" {
            cmd.extend(["--language", lang])
        }
        ctx.progress("asr", 40, "本地 ASR 正在转写音频");
        let out = processes::run(
            &ctx.environment,
            Path::new(&binary),
            &cmd,
            &ctx.token,
            0,
            |_| {},
        )
        .await?;
        if !out.success {
            return Err(bad(&out.stderr));
        }
        let produced = dir.join(format!(
            "{}.vtt",
            source.file_stem().unwrap().to_string_lossy()
        ));
        if produced != subtitle && produced.is_file() {
            fs::rename(produced, &subtitle)?
        }
    } else {
        pipe(ctx, source, &subtitle, lang).await?
    }
    read_result(ctx, &subtitle)
}
#[cfg(feature = "picker")]
pub(crate) async fn assisted(ctx: &Run, audio: &Path, language_tag: &str, dir: &Path) -> Result<V> {
    let subtitle = dir.join("transcript.vtt");
    let tag = subtitles::language(language_tag).unwrap_or_else(|| "auto".into());
    pipe(ctx, audio, &subtitle, language(&tag)).await?;
    read_result(ctx, &subtitle)
}
fn read_result(ctx: &Run, subtitle: &Path) -> Result<V> {
    ctx.check()?;
    if !subtitle.is_file() {
        return Err(bad("本地 ASR 没有生成字幕文件"));
    }
    ctx.progress("asr", 92, "本地 ASR 已生成字幕，正在整理文本");
    let mut lines = subtitles::parse(&fs::read_to_string(subtitle)?, "vtt").map_err(|s| bad(&s))?;
    for v in lines.as_array_mut().unwrap() {
        v["text"] = json!(simplify::convert(string(&v["text"])))
    }
    Ok(lines)
}
#[test]
fn range_and_language() {
    let m = Model {
        url: URL,
        size: SIZE,
        hash: HASH,
    };
    assert_eq!(m.resume(200, 100, "").unwrap(), 0);
    assert!(m.resume(206, 100, "bytes 99-147951464/147951465").is_err());
    assert_eq!(
        m.resume(206, 100, "bytes 100-147951464/147951465").unwrap(),
        100
    );
    assert_eq!(language("zh-TW"), "Chinese");
    assert_eq!(language("en-US"), "en");
    assert_eq!(language("pt_BR"), "pt");
    assert_eq!(language("ja"), "ja")
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::{
        http::{HeaderMap, StatusCode},
        routing::get,
        Router,
    };
    use std::sync::{Arc, Mutex};

    async fn exercise(mode: &'static str) {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().to_path_buf();
        let part = root.join("ggml-base.bin.part");
        let path = root.join("ggml-base.bin");
        let ctx = Run {
            environment: Default::default(),
            job: None,
            desktop_progress: None,
            token: Default::default(),
            pin: None,
            data: root.clone(),
        };
        let observed = Arc::new(Mutex::new(Vec::new()));
        let hits = observed.clone();
        let token = ctx.token.clone();
        let route = get(move |headers: HeaderMap| {
            let hits = hits.clone();
            let token = token.clone();
            async move {
                let range = headers
                    .get("range")
                    .map(|s| s.to_str().unwrap().to_string());
                hits.lock().unwrap().push(range.clone());
                if mode == "stall" {
                    token.cancel();
                    std::future::pending::<()>().await;
                }
                let partial = range.is_some() && mode != "restart";
                let status = if partial {
                    StatusCode::PARTIAL_CONTENT
                } else {
                    StatusCode::OK
                };
                let body = if partial {
                    "def"
                } else if mode == "bad" {
                    "xxxxxx"
                } else {
                    "abcdef"
                };
                (
                    status,
                    [(
                        "content-range",
                        if mode == "invalid" {
                            "bytes 2-5/6"
                        } else {
                            "bytes 3-5/6"
                        },
                    )],
                    body,
                )
            }
        });
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let url = format!("http://{}/model", listener.local_addr().unwrap());
        let handle = tokio::spawn(async move {
            axum::serve(listener, Router::new().route("/model", route))
                .await
                .unwrap()
        });
        let hash = format!("{:x}", Sha256::digest(b"abcdef"));
        let model = Model {
            url: &url,
            size: 6,
            hash: &hash,
        };
        match mode {
            "stale" => {
                fs::write(&path, "broken").unwrap();
                fs::write(&part, "abcdex").unwrap()
            }
            "full" => fs::write(&part, "abcdef").unwrap(),
            "prefix" => fs::write(&part, "xxx").unwrap(),
            "stall" | "bad" => {}
            _ => fs::write(&part, "abc").unwrap(),
        }
        let result = tokio::time::timeout(Duration::from_secs(3), model.ensure(&ctx, root.clone()))
            .await
            .unwrap();
        handle.abort();
        let _ = handle.await;
        let seen = observed.lock().unwrap();
        match mode {
            "invalid" => {
                assert!(result.is_err());
                assert_eq!(fs::read(part).unwrap(), b"abc");
                assert!(!path.exists())
            }
            "bad" | "stall" => {
                assert!(result.is_err());
                assert!(!path.exists());
                assert!(!part.exists())
            }
            _ => {
                assert_eq!(fs::read(result.unwrap()).unwrap(), b"abcdef");
                assert!(!part.exists());
                let range = Some("bytes=3-".to_string());
                match mode {
                    "prefix" => assert_eq!(*seen, [range, None]),
                    "stale" => assert_eq!(*seen, [None]),
                    "full" => assert!(seen.is_empty()),
                    _ => assert_eq!(*seen, [range]),
                }
            }
        }
    }
    #[tokio::test]
    async fn cancel_while_waiting_for_headers() {
        exercise("stall").await
    }
    #[tokio::test]
    async fn resume_or_restart_without_duplicate_prefix() {
        for mode in ["resume", "restart"] {
            exercise(mode).await
        }
    }
    #[tokio::test]
    async fn reject_invalid_range_and_preserve_partial_file() {
        exercise("invalid").await
    }
    #[tokio::test]
    async fn corrupt_download_is_not_published() {
        exercise("bad").await
    }
    #[tokio::test]
    async fn repair_bad_cache_and_stale_partial() {
        for mode in ["stale", "full", "prefix"] {
            exercise(mode).await
        }
    }
    #[test]
    fn model_location() {
        let data = Path::new("isolated");
        assert_eq!(root(data, None), data.join("models"));
        assert_eq!(
            root(data, Some(" alternative ".into())),
            Path::new("alternative")
        );
    }
    #[test]
    fn virtualenv_fallback() {
        let root = tempfile::tempdir().unwrap();
        assert!(virtualenv(root.path()).is_none());
        let exe = root.path().join(if cfg!(windows) {
            "Scripts/whisper.exe"
        } else {
            "bin/whisper"
        });
        fs::create_dir(exe.parent().unwrap()).unwrap();
        fs::write(&exe, "fixture").unwrap();
        assert_eq!(virtualenv(root.path()), Some(exe))
    }
}
