//! Launch the normal service with isolated executable doubles. This also
//! exercises the real multipart request / cancellation boundary without keys.
use axum::{body::Bytes, routing::post, Json, Router};
use serde_json::{json, Value};
use std::{
    env, fs,
    path::Path,
    process::{Command, Stdio},
    time::Duration,
};
use tokio::io::{AsyncBufReadExt, BufReader};

#[tokio::test]
async fn media_tool_paths_profiles_legacy_and_online_chunks() {
    let d = tempfile::tempdir().unwrap();
    let root = d.path();
    let tool = |name: &str| root.join(format!("{name}{}", env::consts::EXE_SUFFIX));
    let exe = tool("yt-dlp");
    assert!(Command::new("rustc")
        .args(["--edition", "2021", "tests/support/tool.rs", "-o"])
        .arg(&exe)
        .status()
        .unwrap()
        .success());
    for name in ["ffprobe", "ffmpeg", "whisper", "qjs"] {
        fs::copy(&exe, tool(name)).unwrap();
    }
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap();
    let (received, mut signal) = tokio::sync::mpsc::channel(4);
    let mode = std::sync::Arc::new(std::sync::atomic::AtomicUsize::new(0));
    let state = mode.clone();
    let route = post(move |bytes: Bytes| {
        let received = received.clone();
        let wait = state.load(std::sync::atomic::Ordering::SeqCst);
        async move {
            use axum::response::IntoResponse;
            if wait != 0 {
                received.send(wait).await.unwrap();
                if wait == 1 {
                    std::future::pending::<()>().await
                }
                let (mut tx, rx) = tokio::io::duplex(128);
                tokio::spawn(async move {
                    use tokio::io::AsyncWriteExt;
                    let _ = tx.write_all(b"{").await;
                    tokio::time::sleep(Duration::from_secs(10)).await;
                });
                return axum::body::Body::from_stream(tokio_util::io::ReaderStream::new(rx))
                    .into_response();
            }
            let body = String::from_utf8_lossy(&bytes);
            assert!(body.contains("mp3") && body.contains("audio/mpeg"));
            let index = if body.contains("part-001.mp3") {
                1
            } else {
                assert!(body.contains("part-002.mp3"));
                2
            };
            Json(json!({"segments":[{"start":0,"end":2,"text":index.to_string()}]})).into_response()
        }
    });
    let mock = tokio::spawn(async move {
        axum::serve(
            listener,
            Router::new().route("/audio/transcriptions", route),
        )
        .await
        .unwrap()
    });
    let workspace = root.join("workspace");
    let settings = root.join("fixture.env");
    fs::write(&settings,format!("COURSE_NAVIGATOR_ONLINE_ASR_PROVIDER=custom\nCOURSE_NAVIGATOR_CUSTOM_ASR_MODEL=fixture\nCOURSE_NAVIGATOR_CUSTOM_ASR_API_KEY=fixture\nCOURSE_NAVIGATOR_CUSTOM_ASR_BASE_URL=http://{address}\n")).unwrap();
    let mut child = tokio::process::Command::new(env!("CARGO_BIN_EXE_navigator-server"))
        .env("COURSE_NAVIGATOR_RUNTIME_TOOL_PATHS", root)
        .env("FIXTURE_ROOT", root)
        .env("COURSE_NAVIGATOR_WHISPER_BINARY", tool("whisper"))
        .env("COURSE_NAVIGATOR_EXTRACTOR_DIR", root.join("versions"))
        .env("LOCALAPPDATA", root)
        .env("APPDATA", root)
        .env("USERPROFILE", root)
        .env("HOME", root)
        .env("XDG_CONFIG_HOME", root)
        .env_remove("CN_FAKE")
        .env("COURSE_NAVIGATOR_JS_RUNTIME", "quickjs")
        .arg("--workspace")
        .arg(&workspace)
        .arg("--env")
        .arg(settings)
        .arg("--stop-on-eof")
        .kill_on_drop(true)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    let mut lines = BufReader::new(child.stdout.take().unwrap()).lines();
    let url = lines.next_line().await.unwrap().unwrap();
    let client = reqwest::Client::builder()
        .timeout(Duration::from_secs(10))
        .no_proxy()
        .build()
        .unwrap();
    let send = async |path: &str, body: Value| {
        client
            .post(format!("{url}/api/{path}"))
            .json(&body)
            .send()
            .await
            .unwrap()
            .json::<Value>()
            .await
            .unwrap()
    };
    let source = root.join("sample.mp4");
    fs::write(&source, "video").unwrap();
    let items = send("local-video-paths", json!({"paths":[source]})).await;
    assert_eq!(items[0]["duration"], 100.);
    let local = items[0]["source_url"].clone();
    let asr = send(
        "extract",
        json!({"url":local,"subtitle_source":"asr","language":"zh-TW"}),
    )
    .await;
    assert_eq!(asr["transcript"][0]["text"], "语音", "{asr}");
    let denied = send(
        "preview",
        json!({"url":"profile-lock","mode":"browser","browser":"chrome"}),
    )
    .await;
    assert!(denied["detail"].as_str().unwrap().contains("Cookie 数据库"));
    for src in [local, json!("profile")] {
        let result = send(
            "extract",
            json!({"url":src,"subtitle_source":"online_asr","mode":"browser","browser":"chrome"}),
        )
        .await;
        assert_eq!(result["transcript"][1]["start"], 45., "{result}");
        assert_eq!(result["transcript"][1]["text"], "2")
    }
    let commands = fs::read_to_string(root.join("commands")).unwrap();
    assert_eq!(commands.matches("-af|aformat=").count(), 2);
    assert_eq!(commands.matches("-ss|").count(), 4);
    assert!(commands.contains("--cookies-from-browser|chrome:Default|--|profile"));
    assert!(commands.contains("bestaudio/best"));
    assert!(commands.contains(tool("qjs").to_str().unwrap()));
    assert_eq!(commands.matches("-y|").count(), 7);
    let download = send(
        "items/lesson/download",
        json!({"url":"profile","mode":"normal"}),
    )
    .await;
    assert!(workspace
        .join(Path::new(download["path"].as_str().unwrap()))
        .is_file());
    let cached = workspace.join(download["path"].as_str().unwrap());
    let failed = send(
        "items/lesson/download",
        json!({"url":"profile","mode":"browser","browser":"chrome:Bad"}),
    )
    .await;
    assert!(failed["detail"].as_str().unwrap().contains("YouTube"));
    assert_eq!(fs::read(&cached).unwrap(), b"video");
    for wait in [1, 2] {
        mode.store(wait, std::sync::atomic::Ordering::SeqCst);
        let job=send("extract-jobs",json!({"url":"profile","subtitle_source":"online_asr","mode":"browser","browser":"chrome"})).await;
        let id = job["job_id"].as_str().unwrap();
        assert_eq!(
            tokio::time::timeout(Duration::from_secs(5), signal.recv())
                .await
                .unwrap(),
            Some(wait)
        );
        tokio::time::sleep(Duration::from_millis(80)).await;
        let status = send(&format!("jobs/{id}/cancel"), json!({})).await;
        assert_eq!(status["status"], "cancelling");
        tokio::time::timeout(Duration::from_secs(2), async {
            loop {
                let job = client
                    .get(format!("{url}/api/jobs/{id}"))
                    .send()
                    .await
                    .unwrap()
                    .json::<Value>()
                    .await
                    .unwrap();
                if job["status"] == "cancelled" {
                    break;
                }
                tokio::time::sleep(Duration::from_millis(25)).await;
            }
        })
        .await
        .unwrap();
        let saved = client
            .get(format!("{url}/api/items/lesson"))
            .send()
            .await
            .unwrap()
            .json::<Value>()
            .await
            .unwrap();
        assert_eq!(saved["transcript"][1]["start"], 45.);
        let folder = workspace
            .join("subtitles/lesson")
            .join(saved["instance_id"].as_str().unwrap());
        let kept: Vec<_> = folder.read_dir().unwrap().flatten().collect();
        assert_eq!(kept.len(), 1);
        assert_eq!(kept[0].path().read_dir().unwrap().count(), 3);
    }
    let broken = root.join("broken.mp4");
    fs::write(&broken, "invalid").unwrap();
    let item = send("local-video-paths", json!({"paths":[broken]})).await;
    assert!(item[0]["duration"].is_null());
    drop(child.stdin.take());
    assert!(tokio::time::timeout(Duration::from_secs(5), child.wait())
        .await
        .unwrap()
        .unwrap()
        .success());
    mock.abort();
}
