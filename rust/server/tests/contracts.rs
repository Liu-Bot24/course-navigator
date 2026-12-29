//! Check the public service with a temporary library and no installed app.
use reqwest::{Client, Method, StatusCode};
use serde_json::{json, Value};
use std::{fs, path::Path, process::Stdio, time::Duration};
use tokio::{
    io::{AsyncBufReadExt, BufReader},
    net::TcpListener,
    process::{Child, Command},
    time::timeout,
};

struct Server {
    process: Child,
    client: Client,
    url: String,
}

fn command(root: &Path) -> Command {
    let mut proc = Command::new(env!("CARGO_BIN_EXE_navigator-server"));
    proc.current_dir(root)
        .env_clear()
        .env("HOME", root)
        .env("USERPROFILE", root)
        .env("LOCALAPPDATA", root)
        .env("APPDATA", root)
        .env("XDG_CONFIG_HOME", root)
        .arg("--workspace")
        .arg(root.join("library"))
        .arg("--data")
        .arg(root.join("data"))
        .arg("--env")
        .arg(root.join("settings.env"))
        .args(["--port", "0", "--stop-on-eof"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .kill_on_drop(true);
    for key in ["SystemRoot", "WINDIR", "TEMP", "TMP", "TMPDIR", "PATH"] {
        if let Some(value) = std::env::var_os(key) {
            proc.env(key, value);
        }
    }
    #[cfg(windows)]
    proc.creation_flags(0x08000000);
    proc
}

impl Server {
    async fn start(root: &Path, env: &[(&str, &str)]) -> Self {
        let mut process = command(root).envs(env.iter().copied()).spawn().unwrap();
        let mut stdout = BufReader::new(process.stdout.take().unwrap()).lines();
        let url = timeout(Duration::from_secs(15), stdout.next_line())
            .await
            .unwrap()
            .unwrap()
            .expect("server address");
        assert!(url.starts_with("http://127.0.0.1:"));
        let client = Client::builder()
            .no_proxy()
            .timeout(Duration::from_secs(10))
            .build()
            .unwrap();
        Self {
            process,
            client,
            url,
        }
    }

    async fn request(&self, method: Method, path: &str, body: Value) -> Value {
        let mut req = self.client.request(method, format!("{}{}", self.url, path));
        if !body.is_null() {
            req = req.json(&body);
        }
        req.send()
            .await
            .unwrap()
            .error_for_status()
            .unwrap()
            .json()
            .await
            .unwrap()
    }
    async fn get(&self, path: &str) -> Value {
        self.request(Method::GET, path, Value::Null).await
    }
    async fn stop(mut self) {
        drop(self.process.stdin.take());
        assert!(timeout(Duration::from_secs(10), self.process.wait())
            .await
            .unwrap()
            .unwrap()
            .success());
    }
}

#[tokio::test]
async fn routes_keep_their_methods_without_invoking_actions() {
    let dir = tempfile::tempdir().unwrap();
    let api = Server::start(dir.path(), &[]).await;
    let routes: Vec<Value> =
        serde_json::from_str(include_str!("../../../fixtures/0.1.9/routes.json")).unwrap();
    assert_eq!(routes.len(), 43);
    let variable = regex::Regex::new(r"\{[^}]+\}").unwrap();
    for route in routes {
        let path = variable.replace_all(route["path"].as_str().unwrap(), "missing");
        // Plain OPTIONS checks the router, without invoking a picker,
        // importing files or submitting any paid requests.
        let response = api
            .client
            .request(Method::OPTIONS, format!("{}{}", api.url, path))
            .send()
            .await
            .unwrap();
        assert_eq!(response.status(), StatusCode::METHOD_NOT_ALLOWED, "{path}");
        let allow = response.headers()["allow"].to_str().unwrap();
        for method in route["methods"].as_array().unwrap() {
            let method = method.as_str().unwrap();
            // The legacy guard reports only GET on mixed-method routes.
            // Exercise writes there with invalid JSON or an absent item.
            if allow == "GET" && method != "GET" {
                let reply = api
                    .client
                    .request(method.parse().unwrap(), format!("{}{}", api.url, path))
                    .header("Content-Type", "application/json")
                    .body("{")
                    .send()
                    .await
                    .unwrap();
                let wanted = if method == "DELETE" {
                    StatusCode::NOT_FOUND
                } else {
                    StatusCode::UNPROCESSABLE_ENTITY
                };
                assert_eq!(reply.status(), wanted, "{method} {path}");
                continue;
            }
            assert!(
                allow.split(',').any(|m| m.trim() == method),
                "{path}: missing {method}, got {allow}"
            );
        }
    }
    assert_eq!(api.get("/api/health").await["ok"], true);
    assert_eq!(api.get("/api/runtime").await["source"], "local");
    assert_eq!(api.get("/api/library-summary").await, json!([]));
    api.stop().await;
}

#[tokio::test]
async fn legacy_course_keeps_every_study_layer_across_restart() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("library/items");
    fs::create_dir_all(&root).unwrap();
    let file = root.join("lesson.json");
    let study = json!({
        "one_line":"旧导览", "beginner_focus":["入门"],"experienced_guidance":["进阶"],
        "time_map":[{"start":0,"end":8,"title":"入门","summary":"开场","priority":"focus"}],
        "outline":[{"id":"block-1","start":0,"end":8,"title":"旧大纲","summary":"开场"}],
        "detailed_notes":"旧解读", "high_fidelity_text":"[00:00-00:08] 入门\n旧回顾",
        "translated_transcript":[{"start":0,"end":8,"text":"已保存的译文"}]
    });
    let item = json!({"id":"lesson","source_url":"","title":"Legacy","created_at":"2026-01-02T00:00:00Z",
        "transcript":[{"start":0,"end":8,"text":"An introduction."}],"transcript_language":"en","study":study});
    fs::write(&file, serde_json::to_vec(&item).unwrap()).unwrap();
    let first = Server::start(dir.path(), &[]).await;
    let row = first.get("/api/items/lesson").await;
    assert_eq!(row["instance_id"].as_str().unwrap().len(), 32);
    assert_eq!(row["study"]["time_map"][0]["title"], "入门");
    assert_eq!(row["study"]["outline"][0]["title"], "旧大纲");
    assert_eq!(
        row["study"]["translated_transcript"][0]["text"],
        "已保存的译文"
    );
    for key in [
        "one_line",
        "beginner_focus",
        "experienced_guidance",
        "detailed_notes",
        "high_fidelity_text",
    ] {
        assert_eq!(row["study"][key], study[key]);
    }
    assert_eq!(first.get("/api/library-summary").await[0]["id"], "lesson");
    first.stop().await;
    let bytes = fs::read(&file).unwrap();
    let second = Server::start(dir.path(), &[]).await;
    assert_eq!(second.get("/api/items/lesson").await, row);
    second.stop().await;
    assert_eq!(fs::read(file).unwrap(), bytes);
}

#[tokio::test]
async fn settings_edits_keep_unrelated_values_and_process_overrides_private() {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("settings.env");
    let original = "COURSE_NAVIGATOR_ASR_SEARCH_RESULT_LIMIT=3\nOTHER_FIXTURE=keep\n";
    fs::write(&file, original).unwrap();
    let env = [
        ("COURSE_NAVIGATOR_ASR_SEARCH_RESULT_LIMIT", "7"),
        ("FIRECRAWL_API_URL", "https://search.invalid"),
        ("COURSE_NAVIGATOR_ONLINE_ASR_PROVIDER", "openai"),
        ("OPENAI_API_KEY", "proc-fixture-key"),
    ];
    let api = Server::start(dir.path(), &env).await;
    let search = "/api/settings/asr-search";
    let online = "/api/settings/online-asr";
    assert_eq!(api.get(search).await["result_limit"], 7);
    assert_eq!(
        api.get(online).await["openai"]["api_key_preview"],
        "proc********-key"
    );
    api.request(
        Method::PUT,
        "/api/settings/asr-cache",
        json!({"auto_cleanup_enabled":false}),
    )
    .await;
    assert_eq!(
        fs::read_to_string(&file).unwrap().replace("\r\n", "\n"),
        format!("{original}COURSE_NAVIGATOR_ASR_CACHE_AUTO_CLEANUP_ENABLED=\"false\"\n")
    );
    api.request(
        Method::PUT,
        search,
        json!({"enabled":true,"firecrawl":{"base_url":null},"result_limit":4}),
    )
    .await;
    let partial = api.get(search).await;
    assert_eq!(partial["result_limit"], 4);
    assert!(partial["firecrawl"]["base_url"].is_null());
    api.request(
        Method::PUT,
        online,
        json!({"openai":{"api_key":"save-fixture-key"}}),
    )
    .await;
    assert_eq!(
        api.get(online).await["openai"]["api_key_preview"],
        "save********-key"
    );
    api.stop().await;
    let saved = fs::read_to_string(&file).unwrap();
    assert!(saved.contains("OTHER_FIXTURE=keep") && !saved.contains("proc-fixture-key"));
    let restarted = Server::start(dir.path(), &env).await;
    let search = restarted.get(search).await;
    assert_eq!(search["firecrawl"]["base_url"], "https://search.invalid");
    assert_eq!(search["result_limit"], 7);
    assert_eq!(
        restarted.get(online).await["openai"]["api_key_preview"],
        "save********-key"
    );
    restarted.stop().await;
}

#[tokio::test]
async fn model_role_edit_does_not_persist_the_host_profile() {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("settings.env");
    fs::write(&file, "OTHER_FIXTURE=keep\n").unwrap();
    let mut profile = json!({"id":"process","name":"Local test","base_url":"https://example.invalid/v1","model":"fixture","api_key":"process-only-test"});
    let profiles = json!([profile]).to_string();
    let api = Server::start(
        dir.path(),
        &[
            ("COURSE_NAVIGATOR_MODEL_PROFILES", &profiles),
            ("COURSE_NAVIGATOR_TRANSLATION_MODEL_ID", "process"),
            ("COURSE_NAVIGATOR_LEARNING_MODEL_ID", "process"),
            ("COURSE_NAVIGATOR_GLOBAL_MODEL_ID", "process"),
            ("COURSE_NAVIGATOR_ASR_MODEL_ID", "process"),
        ],
    )
    .await;
    profile.as_object_mut().unwrap().remove("api_key");
    api.request(
        Method::PUT,
        "/api/settings/model",
        json!({
            "profiles":[profile],"translation_model_id":"process","learning_model_id":"process",
            "global_model_id":"process","asr_model_id":"process","study_detail_level":"fast"
        }),
    )
    .await;
    api.stop().await;
    assert_eq!(
        fs::read_to_string(file).unwrap().replace("\r\n", "\n"),
        "OTHER_FIXTURE=keep\nCOURSE_NAVIGATOR_STUDY_DETAIL_LEVEL=\"fast\"\n"
    );
}

#[tokio::test]
async fn model_list_respects_proxy_and_local_bypass() {
    async fn route(uri: axum::http::Uri) -> axum::Json<Value> {
        let mode = if uri.scheme().is_some() {
            "proxy"
        } else {
            "direct"
        };
        axum::Json(json!({"data":[{"id":mode}]}))
    }
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = format!("http://{}", listener.local_addr().unwrap());
    let endpoint = tokio::spawn(async move {
        axum::serve(listener, axum::Router::new().fallback(route))
            .await
            .unwrap()
    });
    let dir = tempfile::tempdir().unwrap();
    fs::write(
        dir.path().join("settings.env"),
        format!("http_proxy={address}\nno_proxy=localhost\n"),
    )
    .unwrap();
    let api = Server::start(dir.path(), &[]).await;
    for (base, expected) in [
        (address.clone(), "proxy"),
        (address.replace("127.0.0.1", "localhost"), "direct"),
    ] {
        let response = api
            .request(
                Method::POST,
                "/api/settings/models",
                json!({"provider_type":"openai","base_url":base,"api_key":"fixture"}),
            )
            .await;
        assert_eq!(response["models"], json!([expected]));
    }
    api.stop().await;
    endpoint.abort();
}

#[tokio::test]
async fn retired_migration_command_cannot_start_a_live_service() {
    let dir = tempfile::tempdir().unwrap();
    let output = timeout(
        Duration::from_secs(5),
        command(dir.path()).arg("--require-test-runner").output(),
    )
    .await
    .unwrap()
    .unwrap();
    assert!(!output.status.success());
    assert!(!dir.path().join("library").exists());
}
