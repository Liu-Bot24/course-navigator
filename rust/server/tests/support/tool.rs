//! Standalone, network-free command double for process and pipe tests.
use std::{
    env, fs,
    io::{Read, Write},
    path::Path,
    process::{exit, Command},
    thread::sleep,
    time::Duration,
};
fn fail(s: &str) -> ! {
    eprintln!("{s}");
    exit(1)
}
fn main() {
    let args: Vec<_> = env::args().skip(1).collect();
    let value = |key: &str| args.windows(2).find(|w| w[0] == key).map(|w| w[1].as_str());
    let last = args.last().unwrap();
    if let Some(root) = env::var_os("FIXTURE_ROOT") {
        let path = Path::new(&root);
        let mut f = fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(path.join("commands"))
            .unwrap();
        writeln!(f, "{}", args.join("|")).unwrap();
    }
    if args[0] == "env" {
        println!("{}", env::var(last).unwrap_or_default());
        return;
    }
    if args[0] == "-v" {
        if last.ends_with("broken.mp4") {
            exit(1)
        }
        println!("100");
        return;
    }
    if args[0] == "-y" {
        if last.ends_with(".wav") {
            fs::write(last, b"wav").unwrap();
            return;
        }
        assert_eq!(value("-b:a"), Some("64k"));
        if let Some(t) = value("-ss") {
            assert!(t == "0.000" || t == "45.000");
            assert_eq!(value("-t"), Some("55.000"));
            fs::write(last, b"mp3").unwrap()
        } else {
            assert!(value("-af").unwrap().contains("sample_rates=16000"));
            fs::File::create(last)
                .unwrap()
                .set_len(21 * 1024 * 1024)
                .unwrap()
        }
        return;
    }
    if let Some(dir) = value("--output_dir") {
        assert_eq!(value("--language"), Some("Chinese"));
        assert_eq!(fs::read(&args[0]).unwrap(), b"wav");
        fs::write(
            Path::new(dir).join("sample.vtt"),
            "WEBVTT\n\n00:00.000 --> 00:01.000\n語音",
        )
        .unwrap();
        return;
    }
    if args[0] == "tree" {
        let mut child = Command::new(env::current_exe().unwrap())
            .args(["grandchild", last])
            .spawn()
            .unwrap();
        child.wait().unwrap();
        return;
    }
    if args[0] == "grandchild" {
        let lock = fs::File::create(last).unwrap();
        lock.lock().unwrap();
        println!("ready");
        sleep(Duration::from_secs(15));
        return;
    }
    if args[0] == "--cpu" {
        if env::current_exe().unwrap().file_stem().unwrap() == "portable" {
            println!("portable")
        } else {
            println!("avx2")
        }
        return;
    }
    if args[0] == "-nostdin" {
        assert_eq!(
            &args[args.len() - 8..],
            ["-vn", "-ar", "16000", "-ac", "1", "-f", "s16le", "pipe:1"]
        );
        let mode = value("-i").unwrap();
        std::io::stdout().write_all(b"pcm").unwrap();
        if mode == "bad_decode" {
            exit(1)
        }
        if mode == "cancel" {
            sleep(Duration::from_secs(15))
        }
        return;
    }
    if args.len() == 3 && args[1] == "Chinese" {
        if args[0] == "crash" {
            fail("worker crash")
        }
        let mut pcm = vec![];
        std::io::stdin().read_to_end(&mut pcm).unwrap();
        assert_eq!(pcm, b"pcm");
        println!("{{\"progress\":75}}");
        fs::write(last, "WEBVTT\n\n00:00.000 --> 00:01.000\n語音").unwrap();
        return;
    }
    if value("--load-info-json") == Some("-") {
        let mut input = String::new();
        std::io::stdin().read_to_string(&mut input).unwrap();
        assert!(input.contains("test-signed-link"));
        assert!(!input.contains("private-fixture-only"));
        assert!(!args.iter().any(|s| s.contains("test-signed-link")));
        let imported = input.contains("TestMedia07");
        if imported {
            assert_eq!(value("--sub-langs"), Some("ja-orig"));
            assert_eq!(
                fs::read_to_string(value("--cookies").unwrap()).unwrap(),
                "current-task-only"
            );
        } else {
            assert_eq!(value("--sub-langs"), Some("en"));
        }
        assert_eq!(value("--cookies-from-browser"), None);
        let dest = value("--output")
            .unwrap()
            .replace(
                "%(id)s",
                if imported {
                    "TestMedia07"
                } else {
                    "TestMedia05"
                },
            )
            .replace("%(ext)s", if imported { "ja-orig.vtt" } else { "en.vtt" });
        fs::write(
            dest,
            "WEBVTT\n\n00:00:01.000 --> 00:00:03.000\nReused caption",
        )
        .unwrap();
        return;
    }
    assert_eq!(args[args.len() - 2], "--");
    assert!(args.iter().any(|s| s == "--no-playlist"));
    let browser = value("--cookies-from-browser");
    let output = value("--output");
    if last.ends_with("watch?v=TestMedia07") {
        assert_eq!(
            value("--extractor-args"),
            Some("youtube:skip=translated_subs")
        );
        assert!(output.is_none() && browser.is_none());
        let jar = value("--cookies").unwrap();
        assert_eq!(fs::read_to_string(jar).unwrap(), "original-test-input");
        fs::write(jar, "current-task-only").unwrap();
        println!(
            r#"{{"id":"TestMedia07","title":"Imported","extractor":"youtube","duration":3,"automatic_captions":{{"ja-orig":[{{"url":"https://www.youtube.com/api/timedtext?v=TestMedia07&kind=asr&expire=test-signed-link","ext":"vtt"}}],"en":[{{"url":"https://www.youtube.com/api/timedtext?v=TestMedia07&tlang=en","ext":"vtt"}}]}}}}"#
        );
        return;
    }
    if last == "chat-only-login" || last == "chat-only-limit" {
        if last == "chat-only-limit" {
            eprintln!("WARNING: HTTP Error 429: Too Many Requests");
        }
        eprintln!("WARNING: Sign in to confirm you're not a bot");
        println!(
            r#"{{"id":"lesson","title":"Fixture","extractor":"youtube","formats":[],"subtitles":{{"live_chat":[{{"ext":"json","url":"https://example.test/chat"}}]}},"automatic_captions":{{}}}}"#
        );
        return;
    }
    if last == "limited-empty"
        || last == "limited-with-track"
        || (last.ends_with("watch?v=TestMedia04") || last.ends_with("watch?v=TestMedia06"))
            && browser.is_none()
    {
        if !args.iter().any(|arg| arg == "--no-warnings") {
            eprintln!("WARNING: HTTP Error 429: Too Many Requests. Sign in to confirm. private-fixture-only");
        }
        if last.ends_with("watch?v=TestMedia06") {
            println!(
                r#"{{"id":"TestMedia06","title":"Title from preview","extractor":"youtube","formats":[],"subtitles":{{}},"automatic_captions":{{}}}}"#
            );
        } else if last == "limited-with-track" {
            println!(
                r#"{{"id":"lesson","title":"Fixture","subtitles":{{"en":[{{"url":"https://example.test/en"}}]}}}}"#
            );
        } else {
            println!(
                r#"{{"id":"lesson","title":"Fixture","formats":[],"subtitles":{{}},"automatic_captions":{{}}}}"#
            );
        }
        return;
    }
    if last.ends_with("watch?v=TestMedia05") {
        if browser.is_some() {
            fail("Could not copy cookie database");
        }
        if output.is_some() {
            fail("unexpected second watch page request");
        }
        println!(
            r#"{{"id":"TestMedia05","title":"Fixture","extractor":"youtube","language":"en","automatic_captions":{{"en":[{{"url":"https://www.youtube.com/api/timedtext?v=TestMedia05&expire=test-signed-link","ext":"vtt","other":"private-fixture-only"}}]}},"http_headers":{{"Cookie":"private-fixture-only"}}}}"#
        );
        return;
    }
    if last.starts_with("https://www.youtube.com/watch?v=TestMedia") {
        assert!(args.iter().any(|s| s == "--ignore-config"));
        assert!(args.iter().any(|s| s == "--no-cache-dir"));
        assert!(value("--cookies").is_none());
        if browser != Some("firefox") {
            fail("Sign in to confirm - private-fixture-only")
        }
        if last.ends_with("02") || last.ends_with("04") || last.ends_with("06") {
            fail("Could not copy cookie database - private-fixture-only")
        }
        if last.ends_with("03") {
            sleep(Duration::from_secs(15))
        }
        if output.is_none() {
            println!(
                r#"{{"id":"TestMedia01","title":"Fixture","extractor":"youtube","language":"ja","subtitles":{{"ja":[]}},"url":"https://example.org/secret?private-fixture-only","manifest_url":"https://example.org/private-fixture-only","http_headers":{{"Cookie":"private-fixture-only"}}}}"#
            );
            return;
        }
    }
    if let Some(b) = browser {
        if last == "profile-lock" && b == "chrome:Default" {
            fail("Could not copy cookie database")
        }
        if last == "profile-lock" || last == "profile" && b != "chrome:Default" {
            fail("Sign in to confirm")
        }
        if last == "lock" {
            fail("Could not copy cookie database")
        }
        if last == "denied" || last == "cache" || last == "retry" {
            if let Some(path) = output {
                fs::write(path.replace("%(ext)s", "part"), "bad").unwrap()
            }
            fail("Failed to decrypt with DPAPI")
        }
    }
    if last == "profile-lock" && browser.is_none() {
        fail("Sign in to confirm")
    }
    if (last == "denied" || last == "cache" && value("--cookies").is_none()) && browser.is_none() {
        fail("Sign in to confirm")
    }
    if let Some(path) = output {
        let path = path.replace("%(id)s", "lesson");
        if last == "hang" {
            sleep(Duration::from_secs(15))
        }
        if args.iter().any(|s| s == "--write-subs") {
            assert_eq!(value("--sub-langs"), Some("ja"));
            fs::write(
                path.replace("%(ext)s", "ja.vtt"),
                "WEBVTT\n\n00:00.000 --> 00:03.000\n字幕",
            )
            .unwrap()
        } else {
            assert!(!Path::new(&path.replace("%(ext)s", "part")).exists());
            let ext = match value("--format") {
                Some("bv*+ba/b") => "mp4",
                Some("bestaudio/best") => "webm",
                _ => "opus",
            };
            println!("[download] 42.4%");
            fs::write(path.replace("%(ext)s", ext), "video").unwrap()
        }
    } else {
        assert_eq!(value("--format"), Some("best/bestvideo*+bestaudio/best"));
        assert_eq!(value("--sub-langs"), Some("all"));
        println!(r#"{{"id":"lesson","title":"Fixture","language":"ja","subtitles":{{"ja":[]}}}}"#);
    }
}
