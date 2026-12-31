use super::*;

#[test]
fn distinguish_traffic_limits_from_browser_and_login_errors() {
    let classify = |s: &str| problem(navigator_core::bad(s));
    assert_eq!(
        classify("HTTP Error 429: Too Many Requests. Sign in to confirm"),
        "limited"
    );
    assert_eq!(classify("Could not copy cookie database"), "browser");
    assert_eq!(classify("Sign in to confirm"), "login");
    assert_eq!(classify("failed for video abc429xyz"), "failed");
}

#[test]
fn restrict_to_individual_videos() {
    for raw in [
        "https://youtube.com/watch?v=TestMedia01&list=ignored",
        "https://youtu.be/TestMedia01?t=60",
        "https://m.youtube.com/shorts/TestMedia01",
        "https://www.youtube.com/embed/TestMedia01",
        "https://www.youtube.com/live/TestMedia01",
    ] {
        assert_eq!(
            media_url(raw).unwrap(),
            "https://www.youtube.com/watch?v=TestMedia01"
        );
    }
    assert_eq!(
        media_url("https://m.bilibili.com/video/BV1234567890/?p=3&sid=private").unwrap(),
        "https://www.bilibili.com/video/BV1234567890?p=3"
    );
    for raw in [
        "file:///etc/passwd",
        "http://127.0.0.1/watch?v=TestMedia01",
        "https://youtube.com.invalid/watch?v=TestMedia01",
        "https://youtu.be:123/TestMedia01",
        "https://a@youtube.com/watch?v=TestMedia01",
        "https://youtube.com/watch?v=--",
        "https://www.youtube.com/redirect?q=ignored",
        "https://youtu.be/TestMedia01/more",
        "https://www.bilibili.com/video/../x",
        "https://www.bilibili.com/video/BV1234567890?p=bad",
    ] {
        assert_eq!(media_url(raw), None)
    }
}
#[tokio::test]
async fn rejects_profile_paths_and_credentials() {
    use axum::http::Request;
    let origin = "http://127.0.0.1:11010";
    let req = |origin: &str, uri: &str, browser: &str, path: Value| {
        Request::post(uri)
        .header("origin",origin).header("x-cn-local-media","1").header("content-type","application/json")
        .body(Body::from(json!({"mode":"browser","url":"https://youtu.be/TestMedia01","browser":browser,"cookies_path":path,
            "unknown":"private-fixture-only"}).to_string())).unwrap().into_parts()
    };
    for (parts, body) in [
        req(origin, "/api/extract", "chrome:/profile", Value::Null),
        req(origin, "/api/extract", "firefox", json!("/private")),
        req(
            "https://not-the-relay",
            "/api/extract",
            "firefox",
            Value::Null,
        ),
        req(origin, "/api/nas/acquire/result", "firefox", Value::Null),
    ] {
        assert!(Task::from_request(&parts, "127.0.0.1:11010", body)
            .await
            .is_err())
    }
    let (parts, body) = req(origin, "/api/extract", "firefox", Value::Null);
    let (_, forwarded) = Task::from_request(&parts, "127.0.0.1:11010", body)
        .await
        .unwrap();
    let parsed: Value = serde_json::from_slice(&forwarded).unwrap();
    assert!(parsed.get("browser").is_none());
    assert!(parsed.get("unknown").is_none());
    assert!(parsed.get("cookies_path").is_none());
    for name in [
        "chrome",
        "edge",
        "brave",
        "firefox",
        "chromium",
        "opera",
        "vivaldi",
        #[cfg(target_os = "macos")]
        "safari",
    ] {
        let (parts, body) = req(origin, "/api/extract-jobs", name, Value::Null);
        let (local, forwarded) = Task::from_request(&parts, "127.0.0.1:11010", body)
            .await
            .unwrap();
        assert_eq!(local.request["browser"], name);
        assert_eq!(local.request["_read_panel"], true);
        assert_eq!(
            crate::desktop_transcript::target(&local.request)
                .unwrap()
                .id,
            "TestMedia01"
        );
        let clean: Value = serde_json::from_slice(&forwarded).unwrap();
        assert!(clean.get("_read_panel").is_none());
        assert!(clean.get("browser").is_none());
    }
    let (parts, body) = req(
        origin,
        "/api/items/course/download-jobs",
        "chrome",
        Value::Null,
    );
    let (video, _) = Task::from_request(&parts, "127.0.0.1:11010", body)
        .await
        .unwrap();
    assert_eq!(video.request["_read_panel"], false);
}

#[cfg(feature = "nas")]
#[tokio::test]
async fn through_relay_and_real_nas_queue() {
    use crate::{Config, Service};
    use std::fs;
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path().join("share/Study/Center");
    let data = tmp.path().join("private");
    let media = tmp.path().join("share/Study/Originals");
    for p in [&root, &data, &media] {
        fs::create_dir_all(p).unwrap()
    }
    let key = navigator_core::id() + &navigator_core::id();
    fs::write(data.join("access.key"), &key).unwrap();
    fs::write(
        root.join("catalog.json"),
        json!({"format":1,"center":"test","entries":{}}).to_string(),
    )
    .unwrap();
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let cfg = Config {
        workspace: root.clone(),
        data: data.clone(),
        env: None,
        dist: None,
        web_host: "127.0.0.1".into(),
        web_port: addr.port(),
        probe: None,
    };
    let service = Service::open_center(cfg, tmp.path().join("share"), media).unwrap();
    let router = service.router();
    let nas = tokio::spawn(async move { axum::serve(listener, router).await.unwrap() });
    let client = reqwest::Client::builder()
        .no_proxy()
        .timeout(Duration::from_secs(12))
        .build()
        .unwrap();
    // This router-only test uses loopback. Production connections require HTTPS.
    let link = Connection {
        test_tool: Some(crate::tool_tests::build(tmp.path())),
        client: client.clone(),
        origin: format!("http://{addr}/").parse().unwrap(),
        secret: key.clone(),
        desktop: navigator_core::id(),
    };
    let browser = link.clone().listen(0).await.unwrap();
    let base = browser.url.trim_end_matches('/');
    let request = |path: &str, number: &str| {
        client.post(format!("{base}{path}")).header("origin",base)
        .header("x-cn-local-media","1")
        .json(&json!({"url":format!("https://www.youtube.com/watch?v=TestMedia{number}"),"mode":"browser","browser":"firefox"}))
    };
    let connection = client
        .get(format!("{base}/_launcher/connection"))
        .send()
        .await
        .unwrap()
        .json::<Value>()
        .await
        .unwrap();
    assert_eq!(connection["desktop_media"], 1);
    assert_eq!(
        client
            .post(format!("{base}{NEXT}"))
            .send()
            .await
            .unwrap()
            .status(),
        403
    );
    assert_eq!(
        client
            .post(format!("http://{addr}{SEND}"))
            .bearer_auth(&key)
            .send()
            .await
            .unwrap()
            .status(),
        403
    );
    let direct=client.post(format!("http://{addr}/api/preview")).bearer_auth(&key)
        .json(&json!({"url":"https://youtu.be/TestMedia01","mode":"browser","_desktop":navigator_core::id(),"_acquisition":navigator_core::id()}))
        .send().await.unwrap();
    assert_eq!(direct.status(), 400);
    let desktop = navigator_core::id();
    let token = navigator_core::id();
    let ticket = service
        .acquisitions
        .open(&json!({"_acquisition":token,"_desktop":desktop}))
        .unwrap();
    let claim = |who: &str| {
        client
            .post(format!("http://{addr}{NEXT}"))
            .bearer_auth(&key)
            .header(DESKTOP, who)
            .header(KEY, &token)
    };
    assert_eq!(
        claim(&desktop)
            .header("cookie", "dummy")
            .send()
            .await
            .unwrap()
            .status(),
        403
    );
    assert_eq!(
        claim(&navigator_core::id()).send().await.unwrap().status(),
        404
    );
    assert_eq!(claim(&desktop).send().await.unwrap().status(), 204);
    drop(ticket);
    assert_eq!(claim(&desktop).send().await.unwrap().status(), 404);
    let get = |p: String| client.get(format!("{base}{p}"));
    let wait = |id: String| async move {
        for _ in 0..120 {
            let v = get(format!("/api/jobs/{id}"))
                .send()
                .await
                .unwrap()
                .json::<Value>()
                .await
                .unwrap();
            if !matches!(string(&v["status"]), "queued" | "running" | "cancelling") {
                return v;
            }
            sleep(Duration::from_millis(75)).await;
        }
        panic!("job failed to terminate")
    };
    let preview = request("/api/preview", "01")
        .send()
        .await
        .unwrap()
        .json::<Value>()
        .await
        .unwrap();
    assert_eq!(preview["title"], "Fixture", "{preview}");
    assert!(!preview.to_string().contains("private-fixture-only"));
    let item = string(&preview["id"]);
    let job = request("/api/extract-jobs", "01")
        .send()
        .await
        .unwrap()
        .json::<Value>()
        .await
        .unwrap();
    let done = wait(string(&job["job_id"]).to_string()).await;
    assert_eq!(done["status"], "succeeded", "{done}");
    let value = get(format!("/api/items/{item}"))
        .send()
        .await
        .unwrap()
        .json::<Value>()
        .await
        .unwrap();
    assert_eq!(value["transcript"][0]["text"], "字幕", "{value}");
    assert_eq!(value["transcript_source"], "subtitles");
    let dl = request(&format!("/api/items/{item}/download-jobs"), "01")
        .send()
        .await
        .unwrap()
        .json::<Value>()
        .await
        .unwrap();
    let done = wait(string(&dl["job_id"]).to_string()).await;
    assert_eq!(done["status"], "succeeded", "{done}");
    let file = get(format!("/api/items/{item}/video"))
        .send()
        .await
        .unwrap();
    assert_eq!(file.status(), 200);
    assert_eq!(file.bytes().await.unwrap().as_ref(), b"video");
    let reuse = request("/api/extract", "05").send().await.unwrap();
    assert_eq!(reuse.status(), 200);
    let value = reuse.json::<Value>().await.unwrap();
    assert_eq!(value["transcript"][0]["text"], "Reused caption");
    assert!(!value.to_string().contains("test-signed-link"));
    assert!(!value.to_string().contains("private-fixture-only"));
    // A title-only preview must remain intact when both browser access and
    // the public YouTube request fail. No other publisher may fill the row.
    let preview = request("/api/preview", "06")
        .send()
        .await
        .unwrap()
        .error_for_status()
        .unwrap()
        .json::<Value>()
        .await
        .unwrap();
    assert_eq!(preview["title"], "Title from preview");
    assert_eq!(preview["transcript"], json!([]));
    let job = request("/api/extract-jobs", "06")
        .send()
        .await
        .unwrap()
        .json::<Value>()
        .await
        .unwrap();
    let done = wait(string(&job["job_id"]).to_string()).await;
    assert_eq!(done["status"], "failed", "{done}");
    assert!(done.to_string().contains("429"));
    let saved = get(format!("/api/items/{}", string(&preview["id"])))
        .send()
        .await
        .unwrap()
        .json::<Value>()
        .await
        .unwrap();
    assert_eq!(saved["instance_id"], preview["instance_id"]);
    assert_eq!(saved["title"], preview["title"]);
    assert_eq!(saved["transcript"], preview["transcript"]);
    assert_eq!(saved["metadata"]["id"], "TestMedia06");
    // Import mode is served on the NAS. In this test, exercise the same
    // job-specific cookie preparation and tool interface without a live login.
    let original = data.join("cookies/manual.cookies.txt");
    fs::create_dir_all(original.parent().unwrap()).unwrap();
    fs::write(&original, "original-test-input").unwrap();
    let imported = json!({"url":"https://www.youtube.com/watch?v=TestMedia07",
        "mode":"cookies","cookies_path":original,"language":"auto","subtitle_source":"subtitles"});
    {
        let (owner, scoped) = crate::auth::youtube_cookie_input(&imported)
            .unwrap()
            .unwrap();
        let worker = Worker::start(CancellationToken::new(), &link).unwrap();
        let (metadata, track) = worker.ctx.metadata_for(&scoped, false).await.unwrap();
        let (rows, lang) = worker
            .ctx
            .subtitles(&scoped, &metadata, &data, track.as_ref())
            .await
            .unwrap();
        assert_eq!(lang, "ja");
        assert_eq!(rows[0]["text"], "Reused caption");
        assert_eq!(rows[0]["start"], 1.0);
        assert_eq!(rows[0]["end"], 3.0);
        assert!(owner.is_file());
    }
    assert_eq!(fs::read_to_string(original).unwrap(), "original-test-input");
    let catalog = fs::read(root.join("catalog.json")).unwrap();
    let failure = request("/api/extract", "02").send().await.unwrap();
    assert_eq!(failure.status(), 400);
    let text = failure.text().await.unwrap();
    assert!(
        !text.contains("private-fixture-only") && text.contains("浏览器"),
        "{text}"
    );
    let limited = request("/api/extract", "04").send().await.unwrap();
    assert_eq!(limited.status(), 400);
    let text = limited.text().await.unwrap();
    assert!(
        text.contains("429") && text.contains("浏览器") && !text.contains("private-fixture-only"),
        "{text}"
    );
    let job = request("/api/extract-jobs", "03")
        .send()
        .await
        .unwrap()
        .json::<Value>()
        .await
        .unwrap();
    let jid = string(&job["job_id"]);
    sleep(Duration::from_millis(650)).await;
    client
        .post(format!("{base}/api/jobs/{jid}/cancel"))
        .send()
        .await
        .unwrap()
        .error_for_status()
        .unwrap();
    let done = wait(jid.into()).await;
    assert_eq!(done["status"], "cancelled", "{done}");
    assert_eq!(fs::read(root.join("catalog.json")).unwrap(), catalog);
    assert!(!data.join("cookies/firefox.cookies.txt").exists());
    drop(browser);
    nas.abort();
}
