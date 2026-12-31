use super::*;
use navigator_core::id;

fn fixture(nas: bool) -> (tempfile::TempDir, Service) {
    let temp = tempfile::tempdir().unwrap();
    let share = temp.path().join("share");
    let cfg = Config {
        workspace: share.join("center"),
        data: temp.path().join("private"),
        env: None,
        dist: None,
        web_host: "127.0.0.1".into(),
        web_port: 15173,
        probe: None,
    };
    #[cfg(feature = "nas")]
    if nas {
        let media = share.join("media");
        for dir in [&cfg.data, &cfg.workspace, &media] {
            std::fs::create_dir_all(dir).unwrap()
        }
        std::fs::write(cfg.data.join("access.key"), id() + &id()).unwrap();
        std::fs::write(
            cfg.workspace.join("catalog.json"),
            r#"{"format":1,"center":"test","entries":{}}"#,
        )
        .unwrap();
        return (temp, Service::open_center(cfg, share, media).unwrap());
    }
    assert!(!nas);
    (temp, Service::open(cfg).unwrap())
}
fn insert(server: &Service, k: &str, transcript: bool) -> V {
    let mut item = json!({"id":k,"created_at":"now","source_url":"https://example.org/course","title":"Lesson","transcript_language":"en"});
    if transcript {
        item["transcript"] = json!([{"start":0,"end":60,"text":"One line."}])
    }
    server.lib.lock().unwrap().create(&item).unwrap()
}

fn response(name: &str) -> V {
    match name {
        "context" => json!({"summary":"A lesson"}),
        "title_translation" => json!({"translated_title":"课程"}),
        "guide" => {
            json!({"one_line":"了解主题","prerequisites":[],"thought_prompts":["核心是什么？"],"review_suggestions":["先看例子"],"beginner_focus":["重点"],"experienced_guidance":["进阶"]})
        }
        "subtitle_translation" => {
            json!({"translated_transcript":[{"start":0,"end":60,"text":"一行字。"}]})
        }
        "semantic_segmentation" => {
            json!({"blocks":[{"start":0,"end":60,"title":"课程","summary":"摘要"}]})
        }
        "block_structure" => {
            json!({"title":"课程","summary":"摘要","priority":"focus","key_points":[{"text":"重点"}]})
        }
        "block_language" => json!({"title":"课程","summary":"摘要","key_points":["重点"]}),
        "interpretation" => json!({"detailed_notes":"课堂解读"}),
        "high_fidelity" => json!({"high_fidelity_text":"课堂回顾"}),
        "outline" => {
            json!({"outline":[{"id":"block-1","start":0,"end":60,"title":"课程","summary":"摘要","children":[{"id":"block-1-key","start":0,"end":60,"title":"重点","summary":"重点内容"}]}]})
        }
        x => panic!("unexpected step {x}"),
    }
}
async fn call(s: &Service, owner: &str, name: &str, args: V) -> V {
    s.agent_tool(owner, false, name, args).await.unwrap()
}
async fn finish(s: &Service, owner: &str, mut p: V) -> Vec<String> {
    let mut seen = vec![];
    for _ in 0..24 {
        let job = &p["job_id"];
        match string(&p["status"]) {
            "succeeded" => {
                assert_eq!(p["saved"], true);
                return seen;
            }
            "running" | "queued" => {}
            _ => panic!("failed: {p}"),
        }
        if p["step"].is_null() {
            p = call(s, owner, "course_next", json!({"job_id":job})).await;
            continue;
        }
        let step = &p["step"];
        assert!(!string(&step["instructions"]).is_empty());
        assert!(!string(&step["input"]).is_empty());
        let name = string(&step["task"]);
        seen.push(name.to_owned());
        p = call(
            s,
            owner,
            "course_submit",
            json!({"job_id":job,"step_id":step["step_id"],"answer":response(name)}),
        )
        .await;
    }
    panic!("job did not complete: {p}")
}
async fn study(nas: bool, mode: &str) {
    let (_tmp, s) = fixture(nas);
    let owner = id();
    insert(&s, "lesson", true);
    insert(&s, "empty", false);
    let list = call(&s, &owner, "course_list", json!({})).await;
    assert_eq!(list["total"], 1);
    assert!(!list.to_string().contains("example.org"));
    let reference = &list["courses"][0]["course_ref"];
    let start = json!({"course_ref":reference,"mode":mode});
    let p = call(&s, &owner, "course_start", start.clone()).await;
    let job = &p["job_id"];
    assert_eq!(p["mode"], mode);
    assert_eq!(p["step"]["task"], "context");
    assert!(s
        .agent_tool(&id(), true, "course_next", json!({"job_id":job}))
        .await
        .is_err());
    assert!(s
        .agent_tool(&id(), true, "course_cancel", json!({"job_id":job}))
        .await
        .is_err());
    assert!(s
        .agent_tool(&owner, false, "course_start", start.clone())
        .await
        .is_err());
    assert!(s
        .agent_tool(
            &owner,
            false,
            "course_submit",
            json!({"job_id":job,"step_id":p["step"]["step_id"],"answer":{}})
        )
        .await
        .is_err());
    assert_eq!(
        call(&s, &owner, "course_next", json!({"job_id":job})).await["step"],
        p["step"]
    );
    assert_eq!(
        call(&s, &owner, "course_list", json!({"state":"active"})).await["courses"][0]["job_id"],
        *job
    );
    assert!(
        call(&s, &id(), "course_list", json!({"state":"active"})).await["courses"][0]["job_id"]
            .is_null()
    );
    let seen = finish(&s, &owner, p).await;
    for name in [
        "context",
        "title_translation",
        "guide",
        "subtitle_translation",
        "block_structure",
        "interpretation",
        "high_fidelity",
        "outline",
    ] {
        assert!(seen.iter().any(|n| n == name), "{seen:?}");
    }
    let material = s.lib.lock().unwrap().get("lesson").unwrap()["study"].clone();
    assert_eq!(material["learning_complete"], true);
    assert_eq!(material["translated_transcript"][0]["text"], "一行字。");
    assert_eq!(material["beginner_focus"][0], "重点");
    assert_eq!(material["experienced_guidance"][0], "进阶");
    assert!(string(&material["detailed_notes"]).contains("课堂解读"));
    assert!(string(&material["high_fidelity_text"]).contains("课堂回顾"));
    assert_eq!(material["outline"][0]["title"], "课程");
    assert_eq!(call(&s, &owner, "course_list", json!({})).await["total"], 0);
    assert!(s
        .agent_tool(&owner, true, "course_start", start)
        .await
        .is_err());
    let full = call(&s, &owner, "course_list", json!({"state":"complete"})).await;
    let new = &full["courses"][0]["course_ref"];
    let replace = json!({"course_ref":new,"section":"all","replace_existing":true});
    assert!(s
        .agent_tool(&owner, false, "course_start", replace)
        .await
        .is_err());
    assert!(s
        .agent_tool(
            &owner,
            true,
            "course_start",
            json!({"course_ref":new,"section":"guide"})
        )
        .await
        .is_err());
    {
        let mut lib = s.lib.lock().unwrap();
        let item = lib.get("lesson").unwrap();
        let mut partial = material.clone();
        partial["outline_pending"] = json!(true);
        partial["learning_complete"] = json!(false);
        lib.update(&item, json!({"study":partial}), None).unwrap();
    }
    let partial = call(&s, &owner, "course_list", json!({})).await;
    assert_eq!(partial["courses"][0]["missing"], json!(["outline"]));
    let p = call(
        &s,
        &owner,
        "course_start",
        json!({"course_ref":partial["courses"][0]["course_ref"]}),
    )
    .await;
    assert_eq!(finish(&s, &owner, p).await, vec!["outline"]);
    assert_eq!(
        s.lib.lock().unwrap().get("lesson").unwrap()["study"],
        material
    );
    // An old introduction and manually edited advice survive a missing-only
    // repair, even if the model would have rewritten both.
    {
        let mut lib = s.lib.lock().unwrap();
        let item = lib.get("lesson").unwrap();
        let mut partial = material.clone();
        partial["one_line"] = json!("人工简介");
        partial["beginner_focus"] = json!(["已校对"]);
        partial["experienced_guidance"] = json!([]);
        lib.update(&item, json!({"study":partial}), None).unwrap();
    }
    let missing = call(&s, &owner, "course_list", json!({})).await;
    let p = call(
        &s,
        &owner,
        "course_start",
        json!({"course_ref":missing["courses"][0]["course_ref"]}),
    )
    .await;
    assert_eq!(finish(&s, &owner, p).await, vec!["guide"]);
    let item = s.lib.lock().unwrap().get("lesson").unwrap();
    assert_eq!(item["study"]["one_line"], "人工简介");
    assert_eq!(item["study"]["beginner_focus"][0], "已校对");
    assert_eq!(item["study"]["experienced_guidance"][0], "进阶");
    assert_eq!(
        item["study"]["high_fidelity_text"],
        material["high_fidelity_text"]
    );
    let all = call(&s, &owner, "course_list", json!({"state":"complete"})).await;
    let permission = json!({"course_ref":all["courses"][0]["course_ref"],"section":"high","replace_existing":true});
    let p = s
        .agent_tool(&owner, true, "course_start", permission)
        .await
        .unwrap();
    let job = p["job_id"].clone();
    call(&s, &owner, "course_cancel", json!({"job_id":job})).await;
    s.jobs.shutdown().await;
    assert_eq!(
        s.lib.lock().unwrap().get("lesson").unwrap()["study"],
        item["study"]
    );
}
#[tokio::test]
async fn local_without_key() {
    study(false, "standard").await
}
#[cfg(feature = "nas")]
#[tokio::test]
async fn center_without_key() {
    study(true, "faithful").await
}

#[tokio::test]
async fn external_edit_wins_and_duplicate_answer_cannot_advance() {
    let (_tmp, s) = fixture(false);
    let owner = id();
    let item = insert(&s, "lesson", true);
    let list = call(&s, &owner, "course_list", json!({})).await;
    let mut p = call(
        &s,
        &owner,
        "course_start",
        json!({"course_ref":list["courses"][0]["course_ref"]}),
    )
    .await;
    let key = p["job_id"].clone();
    let new = s
        .lib
        .lock()
        .unwrap()
        .update(&item, json!({"title":"Changed at the source"}), None)
        .unwrap();
    for _ in 0..24 {
        if p["status"] == "failed" {
            break;
        }
        if p["step"].is_null() {
            p = call(&s, &owner, "course_next", json!({"job_id":key})).await;
            continue;
        }
        let answer = json!({"job_id":key,"step_id":p["step"]["step_id"],"answer":response(string(&p["step"]["task"]))});
        p = call(&s, &owner, "course_submit", answer.clone()).await;
        assert!(s
            .agent_tool(&owner, false, "course_submit", answer)
            .await
            .is_err());
    }
    assert_eq!(p["status"], "failed");
    assert_eq!(p["saved"], false);
    assert_eq!(*s.lib.lock().unwrap().get("lesson").unwrap(), new);
}

#[tokio::test]
async fn page_boundaries_and_revocation() {
    let (_tmp, s) = fixture(false);
    let owner = id();
    let item = insert(&s, "lesson", true);
    s.lib
        .lock()
        .unwrap()
        .update(
            &item,
            json!({"transcript":[{"start":0,"end":60,"text":"授课".repeat(4100)}]}),
            None,
        )
        .unwrap();
    let entries = call(&s, &owner, "course_list", json!({})).await;
    let p = call(
        &s,
        &owner,
        "course_start",
        json!({"course_ref":entries["courses"][0]["course_ref"]}),
    )
    .await;
    let job = &p["job_id"];
    let step = &p["step"]["step_id"];
    assert_eq!(p["step"]["next_page"], 1);
    let answer = json!({"job_id":job,"step_id":step,"answer":response("context")});
    assert!(s
        .agent_tool(&owner, false, "course_submit", answer.clone())
        .await
        .is_err());
    call(
        &s,
        &owner,
        "course_next",
        json!({"job_id":job,"page":1,"step_id":step}),
    )
    .await;
    call(&s, &owner, "course_submit", answer.clone()).await;
    assert!(s
        .agent_tool(&owner, false, "course_submit", answer)
        .await
        .is_err());
    call(&s, &owner, "_revoke", json!({})).await;
    assert!(s
        .agent_tool(&owner, false, "course_next", json!({"job_id":job}))
        .await
        .is_err());
    s.jobs.shutdown().await;
    assert!(s.lib.lock().unwrap().get("lesson").unwrap()["study"].is_null());
}
