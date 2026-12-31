use super::*;
use navigator_server::{Config, Service};

#[tokio::test]
async fn stdio_invitation_to_saved_course_and_live_revocation() {
    let temp = tempfile::tempdir().unwrap();
    let dir = temp.path().join("profiles");
    let workspace = temp.path().join("workspace");
    let server = Service::open(Config {
        workspace: workspace.clone(),
        data: temp.path().join("settings"),
        env: None,
        dist: None,
        web_host: "127.0.0.1".into(),
        web_port: 15173,
        probe: None,
    })
    .unwrap();
    let file = workspace.join("items/lesson.json");
    let course = json!({"id":"lesson","created_at":"now","source_url":"https://example.org/lesson",
        "metadata":{"id":"lesson","title":"光线的方向","extractor":"fixture","webpage_url":"https://example.org/private-video-url"},
        "title":"光线的方向","transcript_language":"zh-CN",
        "transcript":[{"start":0,"end":45,"text":"讲师先把台灯放在正前方，接着挪到右侧，让大家比较两个影子。"}]});
    std::fs::write(&file, course.to_string()).unwrap();
    let hub = Arc::new(Hub::new(dir.clone()));
    let (listener, ep) = ipc::bind(&dir).await.unwrap();
    let host = hub.clone();
    let task = tokio::spawn(async move {
        loop {
            let (socket, _) = listener.accept().await.unwrap();
            let (host, server) = (&host, &server);
            ipc::serve(socket, ep.clone(), |r| async move {
                if r["op"] == "pair" {
                    return host.apply(&r);
                }
                host.run(&r, || async { Ok(Destination::Local(server.clone())) })
                    .await
            })
            .await
            .unwrap();
        }
    });
    let invite = hub.edit(|r| r.invite()).unwrap();
    let exe = std::env::current_exe().unwrap();
    let invitation = cli::prompt(&exe, &invite).unwrap();
    assert!(invitation.contains(&invite) && !invitation.contains("private-video-url"));
    let response = cli::pair(&dir, &exe, &invite, "Demo Agent").await.unwrap();
    let profile = string(&response["profile"]);
    assert_eq!(
        response["mcpServers"]["course-navigator"]["args"],
        json!(["--mcp", profile])
    );
    assert!(cli::pair(&dir, &exe, &invite, "Replay").await.is_err());
    let application = hub.edit(|r| Ok(r.panel()["pending"][0].clone())).unwrap();
    assert_eq!(application["code"], response["code"]);
    assert_eq!(application["name"], "Demo Agent");
    assert_eq!(
        cli::call(&dir, profile, "course_connection", json!({}))
            .await
            .unwrap()["status"],
        "pending"
    );
    assert!(cli::call(&dir, profile, "course_list", json!({}))
        .await
        .is_err());
    hub.edit(|r| r.decide(&dir, profile, true, false)).unwrap();
    assert_eq!(
        cli::call(&dir, profile, "course_connection", json!({}))
            .await
            .unwrap()["ready"],
        true
    );
    let mut rpc = protocol::Protocol::default();
    rpc.respond(
        &dir,
        profile,
        json!({"jsonrpc":"2.0","id":1,"method":"initialize",
        "params":{"protocolVersion":"2025-11-25","capabilities":{}}}),
    )
    .await
    .unwrap();
    let request = |name: &str, args: V| {
        json!({"jsonrpc":"2.0","id":2,"method":"tools/call",
        "params":{"name":name,"arguments":args}})
    };
    let unpack = |reply: Option<V>| -> V {
        let v = reply.unwrap();
        assert_eq!(v["result"]["isError"], false, "{v}");
        let body = string(&v["result"]["content"][0]["text"]);
        assert!(!body.contains("private-video-url"));
        serde_json::from_str(body).unwrap()
    };
    let list = unpack(
        rpc.respond(&dir, profile, request("course_list", json!({})))
            .await,
    );
    assert_eq!(list["total"], 1, "{list}");
    assert_eq!(list["library"], "local");
    assert!(!list.to_string().contains("讲师"));
    let reference = &list["courses"][0]["course_ref"];
    let mut value = unpack(
        rpc.respond(
            &dir,
            profile,
            request(
                "course_start",
                json!({"course_ref":reference,"mode":"faithful"}),
            ),
        )
        .await,
    );
    let mut completed = false;
    for _ in 0..25 {
        if value["status"] == "succeeded" {
            completed = true;
            break;
        }
        let step = &value["step"];
        let next = if let Some(task) = step["task"].as_str() {
            let answer = match task {
                "context" => json!({"summary":"拍摄前观察方向"}),
                "guide" => {
                    json!({"one_line":"如何从影子判断光线方向","beginner_focus":["比较影子"],"experienced_guidance":["改变光源"],"prerequisites":[],"review_suggestions":[],"thought_prompts":[]})
                }
                "semantic_segmentation" => {
                    json!({"blocks":[{"start":0,"end":45,"title":"移动台灯","summary":"观察影子"}]})
                }
                "block_structure" => {
                    json!({"title":"移动台灯","summary":"观察影子","priority":"focus","key_points":[{"text":"影子的方向"}]})
                }
                "interpretation" => json!({"detailed_notes":"移动光源后比较影子的方向。"}),
                "high_fidelity" => {
                    json!({"high_fidelity_text":"讲师先把灯放在正前方，再挪到右侧，请学员比较影子。"})
                }
                "outline" => {
                    json!({"outline":[{"id":"block-1","title":"移动台灯","start":0,"end":45,"summary":"观察影子","children":[]}]})
                }
                _ => panic!("{task}"),
            };
            request(
                "course_submit",
                json!({"job_id":value["job_id"],"step_id":step["step_id"],"answer":answer}),
            )
        } else {
            assert!(
                matches!(string(&value["status"]), "running" | "queued"),
                "{value}"
            );
            request("course_next", json!({"job_id":value["job_id"]}))
        };
        value = unpack(rpc.respond(&dir, profile, next).await);
    }
    assert!(completed && value["saved"] == true);
    let saved: V = serde_json::from_slice(&std::fs::read(&file).unwrap()).unwrap();
    assert_eq!(saved["study"]["learning_complete"], true);
    assert!(string(&saved["study"]["high_fidelity_text"]).contains("挪到右侧"));
    assert_eq!(
        saved["transcript"][0]["text"],
        course["transcript"][0]["text"]
    );
    assert_eq!(
        saved["metadata"]["webpage_url"],
        course["metadata"]["webpage_url"]
    );
    let stale = pairing::credential(&dir, profile).unwrap();
    hub.edit(|r| r.revoke(&dir, profile)).unwrap();
    let again = rpc
        .respond(&dir, profile, request("course_list", json!({})))
        .await
        .unwrap();
    assert_eq!(again["result"]["isError"], true);
    assert!(ipc::send(
        &dir,
        json!({"op":"tool","profile":profile,"credential":stale,"tool":"course_list","args":{}})
    )
    .await
    .is_err());
    task.abort();
    let _ = task.await;
}
