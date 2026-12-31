use super::*;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration;

fn service(dir: &tempfile::TempDir) -> Service {
    Service::open(Config {
        workspace: dir.path().join("workspace"),
        data: dir.path().join("data"),
        env: None,
        dist: None,
        web_host: "127.0.0.1".into(),
        web_port: 15173,
        probe: None,
    })
    .unwrap()
}
fn task<'s>(s: &'s Service, base: &str) -> Run<'s> {
    let item = json!({"id":"a","title":"Course","transcript_language":"en","transcript":[{"start":0.,"end":60.,"text":"One line."}],"metadata":{"uploader":"Teacher"}});
    let profile = |name: &str| json!({"id":name,"model":name,"base_url":base,"api_key":"synthetic","provider_type":"openai"});
    let model = json!({"profiles":[profile("learn"),profile("main"),profile("translate")],"learning_model_id":"learn","global_model_id":"main","translation_model_id":"translate"});
    Run {
        service: s,
        agent: None,
        req: json!({"section":"all","output_language":"zh-CN","detail_level":"faithful"}),
        model,
        ctx: None,
        token: Default::default(),
        fingerprint: study_input(&item),
        item: Arc::new(item),
    }
}

#[test]
fn legacy_evidence() {
    for title in ["Lesson", "旧名\nLesson"] {
        for translated in [V::Null, json!("课程")] {
            for output in ["en", "zh-CN"] {
                let mut placeholders = vec![format!("No transcript is available for {title} yet.")];
                for suffix in [
                    "已更新标题译文。",
                    "正在翻译字幕...",
                    "已生成字幕译文。",
                    "暂时没有可用字幕。",
                ] {
                    placeholders.push(format!("{title} {suffix}"))
                }
                for summary in placeholders.iter().map(String::as_str).chain([
                    "",
                    "为什么需要复习？",
                    "Lesson已更新标题译文。",
                ]) {
                    for guide in GUIDE.into_iter().map(Some).chain([None]) {
                        let mut s = empty_study(summary);
                        s["translated_title"] = translated.clone();
                        s["translated_transcript"] = json!([{"text":"translated"}]);
                        if let Some(k) = guide {
                            s[k] = json!(["entry"])
                        }
                        assert_eq!(
                            usable(&s, output, "new"),
                            guide.is_some()
                                || !summary.is_empty()
                                    && !placeholders.iter().any(|x| x == summary)
                        );
                        assert!(!cached(&s, output, "new"))
                    }
                }
            }
        }
    }
}
#[tokio::test]
async fn refusal_matrix() {
    let dir = tempfile::tempdir().unwrap();
    let s = service(&dir);
    for blank in [true, false] {
        for out in ["en", "zh-CN"] {
            for section in ["all", "guide", "outline", "detailed", "high"] {
                let mut r = task(&s, "");
                r.model = V::Null;
                let item = Arc::make_mut(&mut r.item);
                item["study"] = empty_study("Existing guide");
                if blank {
                    item["transcript"] = json!([])
                }
                let old = r.item.clone();
                r.req["output_language"] = json!(out);
                r.req["section"] = json!(section);
                let e = r.study().await.unwrap_err();
                assert!(string(&e.1).contains(if blank {
                    "没有字幕"
                } else {
                    "学习模型"
                }));
                assert_eq!(old, r.item)
            }
        }
    }
}
#[test]
fn complete_and_legacy_studies_keep_their_existing_wire_shape() {
    let d = tempfile::tempdir().unwrap();
    let s = service(&d);
    let lib = s.lib.lock().unwrap();
    let validate = |v: &V| lib.models.validate("StudyMaterial", v).unwrap();
    let mut study = empty_study("Stored");
    study.as_object_mut().unwrap().remove("outline_pending");
    assert_eq!(validate(&study), study);
    study["learning_complete"] = json!(true);
    study["outline_pending"] = json!(false);
    assert!(validate(&study).get("outline_pending").is_none());
    study["learning_complete"] = json!(false);
    study["outline_pending"] = json!(true);
    assert_eq!(validate(&study), study);
}

#[test]
fn context_sampling() {
    for count in [1, 9, 61] {
        for width in [3, 120] {
            for window in [2048, 64000] {
                let lines=(0..count).map(|i|json!({"start":i,"end":i+1,"text":format!("Line {i} {}","课".repeat(width))})).collect::<Vec<_>>();
                let text = translation::whole(&lines, window, "");
                let (header, data) = text.split_once('\n').unwrap();
                let step: usize = if header == "Full transcript:" {
                    1
                } else {
                    header
                        .split("every ")
                        .nth(1)
                        .unwrap()
                        .split(';')
                        .next()
                        .unwrap()
                        .parse()
                        .unwrap()
                };
                assert_eq!(
                    data,
                    translation::lines(&lines)
                        .into_iter()
                        .step_by(step)
                        .collect::<Vec<_>>()
                        .join("\n")
                );
            }
        }
    }
}
#[tokio::test]
async fn mixed_jobs_share_two_slots() {
    let jobs = Jobs::default();
    let mut ids = vec![];
    for (i, kind) in [Kind::Study, Kind::Translation, Kind::Correction]
        .into_iter()
        .enumerate()
    {
        let p = jobs
            .submit(kind, &i.to_string(), "x", |ctx| async move {
                ctx.token.cancelled().await;
                Ok(())
            })
            .unwrap();
        ids.push(p.job_id)
    }
    assert_eq!(jobs.get(&ids[1]).unwrap().status, "running");
    assert_eq!(jobs.get(&ids[2]).unwrap().status, "queued");
    jobs.cancel(&ids[0]).unwrap();
    tokio::time::timeout(Duration::from_secs(2), async {
        while jobs.get(&ids[2]).unwrap().status != "running" {
            tokio::task::yield_now().await
        }
    })
    .await
    .unwrap();
    jobs.shutdown().await
}

async fn local(router: Router) -> (String, tokio::task::JoinHandle<()>) {
    let l = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let base = format!("http://{}", l.local_addr().unwrap());
    let h = tokio::spawn(async move { axum::serve(l, router).await.unwrap() });
    (base, h)
}
fn reply_json(v: V) -> Json<V> {
    Json(json!({"choices":[{"message":{"content":compact(&v)}}]}))
}
#[tokio::test]
async fn full_generation_and_section_reuse() {
    let calls = Arc::new(Mutex::new(vec![]));
    let log = calls.clone();
    let handler = move |Json(v): Json<V>| async move {
        let system = string(&v["messages"][0]["content"]);
        let user = string(&v["messages"][1]["content"]);
        let result = if system.starts_with("Create") {
            assert!(user.contains("Teacher"));
            json!({"summary":"Lesson"})
        } else if system.starts_with("Translate the") {
            json!({"translated_title":"译名"})
        } else if system.starts_with("Output") {
            assert_eq!(v["max_tokens"], 3200);
            assert!(system.contains("beginner_focus") && system.contains("experienced_guidance"));
            assert!(system.contains("optional intermediate check"));
            assert!(!system.contains("comparing suppliers"));
            json!({"beginner_focus":"重点","experienced_guidance":["进阶"]})
        } else if system.starts_with("Translate video") {
            json!({"translated_transcript":[{"start":10,"end":15,"text":"译文"}]})
        } else if system.starts_with("Segment") {
            json!({"blocks":[{"start":0,"end":60}]})
        } else if system.starts_with("Extract") {
            json!({"title":"RAG","summary":"Test","key_points":[{"text":"Key"}]})
        } else if system.starts_with("Translate only") {
            json!({"title":"课程","summary":"摘要","key_points":["重点"]})
        } else if system.starts_with("Write the interpretation") {
            json!({"detailed_notes":"解读"})
        } else if system.starts_with("Write the high") {
            assert!(user.contains("课程"));
            assert!(user.contains("Retell spoken exchanges in the exact order"));
            assert!(user.contains("Never infer the instructor's gender"));
            for required in [
                "in third person",
                "Read every line",
                "\"### \"",
                "Leave brief, continuous passages unheaded",
                "Never infer gender",
                "without guessing a brand",
                "Report checks for understanding as questions",
            ] {
                assert!(system.contains(required), "{required}");
            }
            assert!(!system.contains("No editorial headings"));
            json!({"high_fidelity_text":"详解"})
        } else {
            assert!(system.starts_with("Build"));
            json!({"outline":[{"id":"block-1","start":0,"end":60,"title":"课程","summary":"摘要","children":[{"id":"block-1-key","start":0,"end":60,"title":"重点","summary":"重点内容"}]}]})
        };
        log.lock()
            .unwrap()
            .push((string(&v["model"]).to_owned(), system.to_owned()));
        reply_json(result)
    };
    let (base, h) = local(Router::new().route("/chat/completions", post(handler))).await;
    let d = tempfile::tempdir().unwrap();
    let s = service(&d);
    let mut r = task(&s, &base);
    let study = r.study().await.unwrap();
    assert_eq!(study["one_line"], "这门课程围绕「Course」展开。");
    assert_eq!(study["translated_transcript"][0]["start"], 0.);
    assert_eq!(study["beginner_focus"], json!(["重点"]));
    assert_eq!(study["experienced_guidance"], json!(["进阶"]));
    assert_eq!(study["detailed_notes"], "00:00-01:00 课程\n解读");
    assert_eq!(study["high_fidelity_text"], "[00:00-01:00] 课程\n详解");
    assert_eq!(study["outline"][0]["children"][0]["title"], "重点");
    assert_eq!(
        calls
            .lock()
            .unwrap()
            .iter()
            .map(|(x, _)| x.as_str())
            .collect::<Vec<_>>(),
        [
            "main",
            "translate",
            "main",
            "translate",
            "main",
            "learn",
            "learn",
            "learn",
            "learn",
            "main"
        ]
    );
    Arc::make_mut(&mut r.item)["study"] = study.clone();
    for section in ["guide", "outline", "high", "detailed"] {
        calls.lock().unwrap().clear();
        r.req["section"] = json!(section);
        let next = r.study().await.unwrap();
        assert_eq!(next["time_map"], study["time_map"]);
        assert_eq!(calls.lock().unwrap().len(), 1)
    }
    calls.lock().unwrap().clear();
    r.req["section"] = json!("all");
    r.study().await.unwrap();
    assert!(!calls
        .lock()
        .unwrap()
        .iter()
        .any(|(_, s)| s.starts_with("Create") || s.starts_with("Translate video")));
    Arc::make_mut(&mut r.item)["study"]["translated_transcript"][0]["text"] = json!("");
    r.study().await.unwrap();
    assert!(calls
        .lock()
        .unwrap()
        .iter()
        .any(|(_, s)| s.starts_with("Translate video")));
    h.abort()
}

#[tokio::test]
async fn single_layer_keeps_other_layers_and_uses_the_same_map_on_the_next_run() {
    let calls = Arc::new(Mutex::new(Vec::new()));
    let log = calls.clone();
    let handler = move |Json(v): Json<V>| {
        let log = log.clone();
        async move {
            let system = string(&v["messages"][0]["content"]);
            let user = string(&v["messages"][1]["content"]);
            let (stage, answer) = if system.starts_with("Segment") {
                (
                    "ranges",
                    json!({"blocks":[{"start":0,"end":60,"title":"Recovered","summary":"New index"}]}),
                )
            } else if system.starts_with("Write the high") {
                assert!(user.contains("One line."));
                assert!(!user.contains("Unrelated child"));
                ("recap", json!({"high_fidelity_text":"New account"}))
            } else if system.starts_with("Write the interpretation") {
                assert!(user.contains("One line."));
                assert!(!user.contains("Unrelated child"));
                ("notes", json!({"detailed_notes":"New explanation"}))
            } else if system.starts_with("Extract") {
                (
                    "structure",
                    json!({"title":"Changed title","summary":"New summary"}),
                )
            } else {
                ("other", json!({"detailed_notes":"Unrequested text"}))
            };
            log.lock()
                .unwrap()
                .push(format!("{}:{stage}", string(&v["model"])));
            reply_json(answer)
        }
    };
    let (base, h) = local(Router::new().fallback(handler)).await;
    let dir = tempfile::tempdir().unwrap();
    let service = service(&dir);
    let mut r = task(&service, &base);
    r.req["output_language"] = json!("en");
    for (section, call) in [("high", "learn:recap"), ("detailed", "learn:notes")] {
        r.req["section"] = json!(section);
        for has_map in [true, false] {
            calls.lock().unwrap().clear();
            let mut s = empty_study("Earlier guide");
            s["context_summary"] = json!("Existing summary");
            s["experienced_guidance"] = json!(["Keep this"]);
            s["high_fidelity_text"] = json!("Old account");
            if has_map {
                s["time_map"] = json!([{"start":0,"end":60,"title":"Existing","summary":"A"}]);
                s["detailed_notes"] = json!("");
            } else {
                s["detailed_notes"] = json!("Keep the old interpretation");
                s["outline"] = json!([{"id":"block-1","children":[{"start":99,"end":110,"title":"Unrelated child"}]}]);
            }
            let mut old = r.stamp(s, true);
            Arc::make_mut(&mut r.item)["study"] = old.clone();
            let next = r.study().await.unwrap();
            let title = if has_map { "Existing" } else { "Recovered" };
            if has_map {
                assert_eq!(calls.lock().unwrap().as_slice(), [call]);
            } else {
                assert_eq!(calls.lock().unwrap().as_slice(), ["main:ranges", call]);
                assert_eq!(next["time_map"][0]["title"], title);
                old["time_map"] = next["time_map"].clone();
            }
            if section == "high" {
                old["high_fidelity_text"] = json!(format!("[00:00-01:00] {title}\nNew account"));
            } else {
                old["detailed_notes"] = json!(format!("00:00-01:00 {title}\nNew explanation"));
            }
            assert_eq!(next, old);
            calls.lock().unwrap().clear();
            Arc::make_mut(&mut r.item)["study"] = next.clone();
            assert_eq!(r.study().await.unwrap(), next);
            assert_eq!(calls.lock().unwrap().as_slice(), [call]);
        }
    }
    h.abort();
}

#[tokio::test]
async fn recap_preserves_each_cue_once_across_overlaps_gaps_and_instantaneous_rows() {
    let seen = Arc::new(Mutex::new(Vec::new()));
    let count = seen.clone();
    let handler = move |Json(v): Json<V>| {
        let count = count.clone();
        async move {
            let req = string(&v["messages"][1]["content"]);
            let primary = req
                .split_once("\nTranscript lines:\n")
                .unwrap()
                .1
                .split_once("\n\nLearning block structure:\n")
                .unwrap()
                .0;
            count.lock().unwrap().push(primary.to_owned());
            reply_json(json!({"high_fidelity_text":"ok"}))
        }
    };
    let (base, h) = local(Router::new().fallback(handler)).await;
    let dir = tempfile::tempdir().unwrap();
    let s = service(&dir);
    let mut r = task(&s, &base);
    let lines = json!([
        {"start":0.0,"end":39.0,"text":"Opening."},
        {"start":40.1,"end":40.9,"text":"Gap."},
        {"start":41.0,"end":41.0,"text":"Instant."},
        {"start":49.001,"end":55.0,"text":"Overlap."},
        {"start":49.002,"end":50.0,"text":"Simultaneous."},
        {"start":79.0,"end":82.0,"text":"Bridge."},
        {"start":85.0,"end":120.0,"text":"Conclusion."},
        {"start":120.0,"end":120.0,"text":"End."}
    ]);
    Arc::make_mut(&mut r.item)["transcript"] = lines.clone();
    let ranges = [
        json!({"start":0.,"end":40.}),
        json!({"start":41.,"end":80.}),
        json!({"start":80.,"end":120.}),
    ];
    let provider = r.provider(&["learning"]).unwrap();
    let blocks = r
        .blocks(&provider, "context", r.lines(), &ranges, "high", false)
        .await
        .unwrap();
    assert_eq!(blocks.len(), 3);
    let mut pieces = seen.lock().unwrap().clone();
    pieces.sort();
    let joined = pieces.join("\n");
    let expected: Vec<_> = r.lines().iter().map(|l| string(&l["text"])).collect();
    let delivered: Vec<_> = joined
        .lines()
        .filter_map(|l| l.split_once("] source: ").map(|x| x.1))
        .collect();
    assert_eq!(delivered, expected);
    assert!(joined.contains("source: Overlap.\ntranslation: Overlap."));
    let stale = [
        json!({"start":0.,"end":40.}),
        json!({"start":40.,"end":120.}),
        json!({"start":190.,"end":200.}),
    ];
    assert!(r
        .blocks(&provider, "context", r.lines(), &stale, "high", false)
        .await
        .is_err());
    assert_eq!(seen.lock().unwrap().len(), 3);
    h.abort();
}

#[tokio::test]
async fn outline_failure_preserves_a_good_study_and_first_attempt_can_retry_one_layer() {
    let mode = Arc::new(AtomicUsize::new(0));
    let count = Arc::new(AtomicUsize::new(0));
    let answer = mode.clone();
    let requests = count.clone();
    let handler = move |Json(v): Json<V>| {
        let answer = answer.clone();
        let requests = requests.clone();
        async move {
            requests.fetch_add(1, Ordering::SeqCst);
            let sys = string(&v["messages"][0]["content"]);
            if sys.starts_with("Output") {
                return reply_json(
                    json!({"one_line":"New","prerequisites":[],"beginner_focus":["Begin"],"experienced_guidance":["Review"]}),
                );
            }
            if sys.starts_with("Build") {
                let node = json!({"id":"block-1","title":"Actual topic","summary":"S","start":0.0,"end":60.0});
                return reply_json(match answer.load(Ordering::SeqCst) {
                    0 => json!({"outline":[]}),
                    1 => json!({"outline":[node]}),
                    2 => json!({"outline":[node,node]}),
                    _ => json!({"outline":[node,null]}),
                });
            }
            reply_json(
                json!({"summary":"Summary","blocks":[{"start":0.0,"end":60.0}],"title":"Topic","key_points":["Alpha","Alpha","Summary","Topic"],"detailed_notes":"All points","high_fidelity_text":"The complete class"}),
            )
        }
    };
    let (base, h) = local(Router::new().fallback(handler)).await;
    let d = tempfile::tempdir().unwrap();
    let s = service(&d);
    let mut r = task(&s, &base);
    r.req["output_language"] = json!("en");
    let pending = r.study().await.unwrap();
    assert_eq!(pending["learning_complete"], false);
    assert_eq!(pending["outline_pending"], true);
    assert_eq!(rows(&pending["outline"][0]["children"]).len(), 1);
    assert_eq!(pending["outline"][0]["children"][0]["children"], json!([]));
    assert!(string(&pending["high_fidelity_text"]).contains("The complete class"));
    Arc::make_mut(&mut r.item)["study"] = pending.clone();
    let translated = r.translation().await.unwrap();
    assert_eq!(translated["context_summary"], pending["context_summary"]);
    assert_eq!(translated["outline_pending"], true);
    assert_eq!(translated["learning_complete"], false);
    Arc::make_mut(&mut r.item)["study"] = translated;
    r.req["section"] = json!("guide");
    assert_eq!(r.study().await.unwrap()["learning_complete"], false);
    r.req["section"] = json!("outline");
    assert!(r.study().await.is_err());
    mode.store(1, Ordering::SeqCst);
    count.store(0, Ordering::SeqCst);
    let complete = r.study().await.unwrap();
    assert_eq!(count.load(Ordering::SeqCst), 1);
    assert_eq!(complete["learning_complete"], true);
    assert_eq!(complete["outline_pending"], false);
    assert_eq!(complete["outline"][0]["title"], "Actual topic");
    assert_eq!(
        complete["high_fidelity_text"],
        pending["high_fidelity_text"]
    );
    Arc::make_mut(&mut r.item)["study"] = complete.clone();
    for invalid in [0, 2, 3] {
        mode.store(invalid, Ordering::SeqCst);
        for part in ["all", "outline"] {
            r.req["section"] = json!(part);
            assert!(r.study().await.is_err());
            assert_eq!(r.item["study"], complete);
        }
    }
    let mut legacy = empty_study("A genuine course introduction");
    legacy["output_language"] = json!("zh-CN");
    Arc::make_mut(&mut r.item)["study"] = legacy;
    r.req["section"] = json!("all");
    assert!(r.study().await.is_err());
    h.abort();
}

#[tokio::test]
async fn failed_guide_must_not_erase_previous_learning_advice() {
    let handler = |Json(v): Json<V>| async move {
        let system = string(&v["messages"][0]["content"]);
        if system.starts_with("Output") {
            return reply_json(json!({"one_line":"Intro","beginner_focus":["Basic"]}));
        }
        if system.starts_with("Segment") {
            return reply_json(json!({"blocks":[{"start":0.0,"end":60.0}]}));
        }
        reply_json(
            json!({"summary":"Summary","title":"Intro","detailed_notes":"Notes","high_fidelity_text":"Recap","outline":[]}),
        )
    };
    let (base, h) = local(Router::new().fallback(handler)).await;
    let dir = tempfile::tempdir().unwrap();
    let s = service(&dir);
    let mut r = task(&s, &base);
    r.req["output_language"] = json!("en");
    let mut old = empty_study("Earlier");
    old["experienced_guidance"] = json!(["Check the intermediate draft."]);
    old["high_fidelity_text"] = json!("Earlier recap");
    old["detailed_notes"] = json!("Earlier notes");
    old["context_summary"] = json!("Earlier context");
    let old = r.stamp(old, true);
    Arc::make_mut(&mut r.item)["study"] = old.clone();
    for section in ["guide", "all"] {
        r.req["section"] = json!(section);
        let result = r.study().await;
        assert!(
            result.is_err(),
            "A partial guide cannot replace stored advice in {section}"
        );
        assert_eq!(r.item["study"], old);
    }
    h.abort();
}

#[tokio::test]
async fn a_truncated_recap_cannot_be_saved_as_a_successful_shorter_story() {
    let requests = Arc::new(AtomicUsize::new(0));
    let count = requests.clone();
    let handler = move |Json(v): Json<V>| {
        let count = count.clone();
        async move {
            count.fetch_add(1, Ordering::SeqCst);
            let sys = string(&v["messages"][0]["content"]);
            if sys == "long" {
                return Json(
                    json!({"choices":[{"message":{"content":"{".to_string()+&"x".repeat(24001)}}]}),
                );
            }
            if sys == "cut" {
                return Json(
                    json!({"choices":[{"message":{"content":"{\"high_fidelity_text\":\"truncated\"}"},"finish_reason":"length"}]}),
                );
            }
            reply_json(json!({"high_fidelity_text":"incorrectly shortened"}))
        }
    };
    let (base, h) = local(Router::new().fallback(handler)).await;
    let dir = tempfile::tempdir().unwrap();
    let s = service(&dir);
    let r = task(&s, &base);
    let provider = r.provider(&["learning"]).unwrap();
    for system in ["long", "cut"] {
        assert!(
            provider
                .chat(
                    system.into(),
                    "source".into(),
                    "high_fidelity",
                    json!(0),
                    8000,
                    30
                )
                .await
                .is_err(),
            "{system}"
        );
    }
    assert_eq!(requests.load(Ordering::SeqCst), 2);
    h.abort();
}

#[tokio::test]
async fn repair_preserves_technical_examples_for_both_prose_layers() {
    let example = r#"用 \d 匹配，保留 \'a\'。路径 C:\new\test 里有"例子"。"#;
    let handler = move |Json(v): Json<V>| async move {
        let sys = string(&v["messages"][0]["content"]);
        let user = string(&v["messages"][1]["content"]);
        let field = if sys.contains("detailed_notes") || user.contains("detailed_notes") {
            "detailed_notes"
        } else {
            "high_fidelity_text"
        };
        if sys.starts_with("You repair") {
            assert!(user.contains(example));
            assert_eq!(v["temperature"], 0);
            return reply_json(json!({(field):example}));
        }
        let response = format!("Result:\n```json\n{{\"{field}\":\"{example}\"}}\n``` Done.");
        Json(json!({"choices":[{"message":{"content":response}}]}))
    };
    let (base, h) = local(Router::new().fallback(handler)).await;
    let d = tempfile::tempdir().unwrap();
    let s = service(&d);
    let r = task(&s, &base);
    let p = r.provider(&["learning"]).unwrap();
    for (key, task) in [
        ("detailed_notes", "interpretation"),
        ("high_fidelity_text", "high_fidelity"),
    ] {
        let reply = p
            .chat(
                format!("Return \"{key}\""),
                "lesson".into(),
                task,
                json!(0.7),
                4000,
                30,
            )
            .await
            .unwrap();
        assert_eq!(reply[key], example);
    }
    h.abort();
}

#[tokio::test]
async fn learning_repair_uses_the_whole_reply_and_cannot_change_the_story() {
    let log = Arc::new(Mutex::new(vec![]));
    let sink = log.clone();
    let handler = move |Json(v): Json<V>| {
        let sink = sink.clone();
        async move {
            let sys = string(&v["messages"][0]["content"]);
            let user = string(&v["messages"][1]["content"]);
            sink.lock().unwrap().push(v.clone());
            if sys.starts_with("You repair") {
                if user.contains("缩写") {
                    return reply_json(json!({"high_fidelity_text":"缩写"}));
                }
                return reply_json(json!({"high_fidelity_text":"课堂举了“例子”。\n完整结论。"}));
            }
            let answer = match sys {
                "partial" => r#"{"high_fidelity_text":"例子"#,
                "loss" => r#"{high_fidelity_text:"缩写内容会丢。"}"#,
                "stop" => {
                    return Json(
                        json!({"stop_reason":"MAX_TOKENS","choices":[{"message":{"content":"{}"}}]}),
                    )
                }
                _ => r#"{"high_fidelity_text":"课堂举了"例子"。\n完整结论。"}"#,
            };
            Json(json!({"choices":[{"message":{"content":answer}}]}))
        }
    };
    let (base, h) = local(Router::new().fallback(handler)).await;
    let d = tempfile::tempdir().unwrap();
    let s = service(&d);
    let mut r = task(&s, &base);
    r.model["task_parameters"]["high_fidelity"] = json!({"temperature":0.7});
    let p = r.provider(&["learning"]).unwrap();
    let chat = |sys: &str, task: &'static str| {
        p.chat(sys.into(), "source".repeat(2500), task, json!(0), 7200, 30)
    };
    let value = chat("quoted", "high_fidelity").await.unwrap();
    assert_eq!(value["high_fidelity_text"], "课堂举了“例子”。\n完整结论。");
    {
        let calls = log.lock().unwrap();
        let repair = &calls[1];
        assert_eq!(calls[0]["temperature"], 0.7);
        assert_eq!(repair["temperature"], 0);
        assert_eq!(repair["max_tokens"], 7200);
        let prompt = string(&repair["messages"][1]["content"]);
        assert!(!prompt.contains("sourcesource") && prompt.contains("完整结论。"));
    }
    for t in ["outline", "guide", "interpretation", "high_fidelity"] {
        assert!(chat("stop", t).await.is_err());
    }
    assert!(chat("partial", "high_fidelity").await.is_err());
    assert!(chat("loss", "high_fidelity").await.is_err());
    assert_eq!(log.lock().unwrap().len(), 9);
    h.abort();
}

#[tokio::test]
async fn recap_can_follow_a_contrast_across_blocks_without_reassigning_the_example() {
    let requests = Arc::new(Mutex::new(Vec::new()));
    let capture = requests.clone();
    let handler = move |Json(v): Json<V>| {
        let capture = capture.clone();
        async move {
            let system = string(&v["messages"][0]["content"]);
            let result = if system.starts_with("Extract") {
                json!({"title":"示例","summary":"说明","key_points":["这一项"]})
            } else if system.starts_with("Write the interpretation") {
                json!({"detailed_notes":"why"})
            } else {
                json!({"high_fidelity_text":"narrative"})
            };
            capture.lock().unwrap().push(v);
            reply_json(result)
        }
    };
    let (base, h) = local(Router::new().route("/chat/completions", post(handler))).await;
    let dir = tempfile::tempdir().unwrap();
    let s = service(&dir);
    let mut r = task(&s, &base);
    Arc::make_mut(&mut r.item)["transcript"] = json!([
        {"start":0.0,"end":30.0,"text":"Suppose you ask about the fare. An answer like that,"},
        {"start":30.0,"end":32.0,"text":"which is fine. But planning a trip takes more than a fare."},
        {"start":32.0,"end":60.0,"text":"Compare the timetables and connections."}
    ]);
    r.model["profiles"][0]["context_window"] = json!(32000);
    r.model["task_parameters"]["high_fidelity"] = json!({"max_tokens":8000,"temperature":0.0});
    let ranges = [
        json!({"start":0.0,"end":30.0,"title":"票价","summary":"示例"}),
        json!({"start":30.0,"end":60.0,"title":"安排","summary":"示例"}),
    ];
    for mode in ["all", "high", "detailed"] {
        requests.lock().unwrap().clear();
        let b = r
            .blocks(
                &r.provider(&["learning"]).unwrap(),
                "topic",
                r.lines(),
                &ranges,
                mode,
                mode == "all",
            )
            .await
            .unwrap();
        assert_eq!(b[0]["end"], 30.);
        assert_eq!(b[1]["start"], 30.);
        let log = requests.lock().unwrap();
        assert_eq!(log.len(), if mode == "all" { 6 } else { 2 });
        for entry in log.iter() {
            let system = string(&entry["messages"][0]["content"]);
            let user = string(&entry["messages"][1]["content"]);
            let first = user.contains("Block index: 1\n");
            if system.starts_with("Write the high") {
                assert!(user.starts_with(prompt!("narration_questions").trim_end()));
                let (context, assigned) = user.split_once("\nTranscript lines:\n").unwrap();
                assert!(context.contains(if first {
                    "Time range: 00:00-00:32"
                } else {
                    "Time range: 00:32-01:00"
                }));
                assert_eq!(entry["max_tokens"], 8000);
                assert_eq!(entry["temperature"], 0.0);
                assert!(context.contains(if first {
                    "Compare the timetables"
                } else {
                    "ask about the fare"
                }));
                assert_eq!(assigned.contains("which is fine."), first);
                assert_eq!(assigned.contains("Compare the timetables"), !first);
                assert_eq!(assigned.contains("But planning a trip"), first);
                assert_eq!(assigned.contains("ask about the fare"), first);
            } else if system.starts_with("Write the interpretation") {
                assert!(user.contains("No adjacent context."));
                assert_eq!(user.contains("But planning a trip"), !first);
                assert_eq!(user.contains("Compare the timetables"), !first);
                assert_eq!(user.contains("which is fine."), first);
            } else {
                assert!(system.starts_with("Extract"));
                assert_eq!(user.contains("which is fine."), !first);
            }
        }
    }
    h.abort()
}
#[tokio::test]
async fn learning_workers_keep_in_flight_successes() {
    let live = Arc::new(AtomicUsize::new(0));
    let peak = Arc::new(AtomicUsize::new(0));
    let one = Arc::new(AtomicUsize::new(0));
    let other = Arc::new(AtomicUsize::new(0));
    let (a, b, c, d) = (live.clone(), peak.clone(), one.clone(), other.clone());
    let handler = move |Json(v): Json<V>| {
        let (live, peak, one, other) = (a.clone(), b.clone(), c.clone(), d.clone());
        async move {
            let user = string(&v["messages"][1]["content"]);
            peak.fetch_max(live.fetch_add(1, Ordering::SeqCst) + 1, Ordering::SeqCst);
            let fail = if user.contains("Block index: 1\n") {
                one.fetch_add(1, Ordering::SeqCst) < 3
            } else {
                other.fetch_add(1, Ordering::SeqCst);
                false
            };
            tokio::time::sleep(Duration::from_millis(if fail { 5 } else { 150 })).await;
            live.fetch_sub(1, Ordering::SeqCst);
            if fail {
                (StatusCode::TOO_MANY_REQUESTS, [("retry-after", "0")]).into_response()
            } else {
                reply_json(json!({"detailed_notes":"ok"})).into_response()
            }
        }
    };
    let (base, h) = local(Router::new().route("/chat/completions", post(handler))).await;
    let dir = tempfile::tempdir().unwrap();
    let s = service(&dir);
    let mut r = task(&s, &base);
    let ranges: Vec<_>=(0..3).map(|i|json!({"start":i*60,"end":(i+1)*60,"title":"Block","summary":"x","priority":"skim"})).collect();
    Arc::make_mut(&mut r.item)["transcript"] = json!((0..3)
        .map(|i| json!({"start":i*60,"end":(i+1)*60,"text":"One line."}))
        .collect::<Vec<_>>());
    let blocks = r
        .blocks(
            &r.provider(&["learning"]).unwrap(),
            "context",
            r.lines(),
            &ranges,
            "detailed",
            false,
        )
        .await
        .unwrap();
    assert_eq!(peak.load(Ordering::SeqCst), 3);
    assert_eq!(one.load(Ordering::SeqCst), 4);
    assert_eq!(other.load(Ordering::SeqCst), 2);
    assert_eq!(blocks.len(), 3);
    h.abort()
}
#[tokio::test]
async fn cancel_pending_model_and_search() {
    for (search, body) in [(false, false), (false, true), (true, false), (true, true)] {
        let notify = Arc::new(tokio::sync::Notify::new());
        let arrived = notify.clone();
        let handler = move || {
            let arrived = arrived.clone();
            async move {
                if body {
                    let slow = stream::once(async move {
                        arrived.notify_one();
                        std::future::pending::<std::io::Result<Bytes>>().await
                    });
                    return axum::body::Body::from_stream(slow);
                }
                arrived.notify_one();
                std::future::pending::<axum::body::Body>().await
            }
        };
        let (base, h) = local(Router::new().fallback(handler)).await;
        let dir = tempfile::tempdir().unwrap();
        let s = service(&dir);
        let r = task(&s, &base);
        let token = r.token.clone();
        let trigger = async {
            notify.notified().await;
            token.cancel()
        };
        let work = async {
            if search {
                transport::search(&base, "", json!({}), &r.token, &r.service.environment()).await
            } else {
                r.translation().await
            }
        };
        let (_, result) = tokio::time::timeout(Duration::from_secs(3), async {
            tokio::join!(trigger, work)
        })
        .await
        .unwrap();
        assert!(result.is_err());
        h.abort();
    }
}
#[test]
fn provenance() {
    let mut s = empty_study("视频 已更新标题译文。");
    assert!(!usable(&s, "en", "a"));
    s["one_line"] = json!("A real summary");
    assert!(usable(&s, "en", "a"));
    assert!(!cached(&s, "en", "a"));
    s["generation_version"] = json!(3);
    s["input_fingerprint"] = json!("a");
    s["output_language"] = json!("en");
    assert!(!usable(&s, "en", "a"));
    s["learning_complete"] = json!(true);
    assert!(usable(&s, "en", "a"));
    assert!(!usable(&s, "en", "b"));
    assert!(!usable(&s, "ja", "a"))
}

#[tokio::test]
async fn asr_review_uses_background_and_conservative_patch_filters() {
    let requests = Arc::new(Mutex::new(Vec::new()));
    let log = requests.clone();
    let handler = move |Json(v): Json<V>| async move {
        let sys = string(&v["messages"][0]["content"]);
        let user = string(&v["messages"][1]["content"]);
        log.lock().unwrap().push(user.to_owned());
        if v["query"].is_string() {
            assert_eq!(v["limit"], 2);
            return Json(json!({"data":[{"title":"local","content":"source fact","url":"site"}]}));
        }
        if sys.starts_with("You are an ASR candidate") {
            assert!(user.contains("abbreviation"));
            return Json(json!({"choices":[{"message":{"content":"{oops"}}]}));
        }
        if sys.starts_with("You repair") {
            assert!(user.contains("\"candidates\""));
            return reply_json(
                json!({"c":[{"i":0,"f":"One","t":"Won","q":["Ａ-B","a b"],"p":1},{"i":0,"f":"ONE","t":"won"}]}),
            );
        }
        if sys.starts_with("You synthesize") {
            assert!(user.contains("source fact"));
            return reply_json(
                json!({"background":[{"topic":"Spelling","summary":"verified card","confidence":88}]}),
            );
        }
        assert!(sys.starts_with("You are an ASR correction"));
        assert!(user.contains("verified card"));
        assert!(!user.contains("source fact"));
        reply_json(json!({"patches":[
        {"segment_index":0,"from":"One","to":"Won","confidence":0.88},
        {"segment_index":0,"from":"One","to":"won't","confidence":0.79},
        {"segment_index":0,"from":"One","to":"ONE.","confidence":0.99},
        {"segment_index":0,"from":"One","to":"�","confidence":0.99}
        ]}))
    };
    let (base, h) = local(Router::new().fallback(handler)).await;
    let d = tempfile::tempdir().unwrap();
    let s = service(&d);
    let mut r = task(&s, &base);
    r.req["min_confidence"] = json!(80);
    r.req["search"] = json!({"provider":"firecrawl","base_url":base,"result_limit":2});
    let p = r.provider(&["learning"]).unwrap();
    let output = r.suggestions(&p, r.lines(), true).await.unwrap();
    assert_eq!(output.len(), 1);
    assert_eq!(output[0]["corrected_text"], "Won");
    assert_eq!(output[0]["source"], "search");
    assert_eq!(requests.lock().unwrap().len(), 5);
    r.token.cancel();
    assert!(r.suggestions(&p, r.lines(), false).await.is_err());
    assert_eq!(requests.lock().unwrap().len(), 5);
    h.abort()
}

#[tokio::test]
async fn missing_and_echo_repair_require_positive_evidence() {
    for repair in [true, false] {
        let calls = Arc::new(AtomicUsize::new(0));
        let count = calls.clone();
        let handler = move |Json(v): Json<V>| async move {
            let sys = string(&v["messages"][0]["content"]);
            let response = if sys.starts_with("Create") {
                json!({"summary":"Course"})
            } else if sys.starts_with("Translate the") {
                json!({"translated_title":"小课"})
            } else if sys.starts_with("Verify") {
                json!({"already_target_language":[false]})
            } else {
                let n = count.fetch_add(1, Ordering::SeqCst);
                json!({"translated_transcript":[{"start":0,"end":60,"text":if n>0&&repair{"第一行"}else{"One line."}}]})
            };
            reply_json(response)
        };
        let (base, h) = local(Router::new().fallback(handler)).await;
        let d = tempfile::tempdir().unwrap();
        let s = service(&d);
        let r = task(&s, &base);
        let result = r.translation().await;
        if repair {
            assert_eq!(
                result.unwrap()["translated_transcript"][0]["text"],
                "第一行"
            );
            assert_eq!(calls.load(Ordering::SeqCst), 2)
        } else {
            assert!(string(&result.unwrap_err().1).contains("1 条漏翻"));
            assert_eq!(calls.load(Ordering::SeqCst), 3)
        }
        h.abort()
    }
}

#[tokio::test]
async fn legacy_section_never_replaces_empty_layers() {
    let handler = |Json(v): Json<V>| async move {
        let sys = string(&v["messages"][0]["content"]);
        if sys.starts_with("Output") {
            reply_json(
                json!({"one_line":"New guide","beginner_focus":["Begin"],"experienced_guidance":["Check"]}),
            )
        } else {
            reply_json(json!({"detailed_notes":"  ","high_fidelity_text":["not text"]}))
        }
    };
    let (base, h) = local(Router::new().fallback(handler)).await;
    let d = tempfile::tempdir().unwrap();
    let s = service(&d);
    let mut r = task(&s, &base);
    let mut old = empty_study("Old guide");
    old["context_summary"] = json!("original");
    old["detailed_notes"] = json!("Earlier notes");
    old["high_fidelity_text"] = json!("Earlier detail");
    old["time_map"] =
        json!([{"start":0.,"end":60.,"title":"old","summary":"old","priority":"focus"}]);
    Arc::make_mut(&mut r.item)["study"] = old.clone();
    r.req["section"] = json!("guide");
    assert_eq!(r.study().await.unwrap()["one_line"], "New guide");
    for section in ["detailed", "high"] {
        r.req["section"] = json!(section);
        let e = r.study().await.unwrap_err();
        assert!(string(&e.1).contains("empty or not text"));
        assert_eq!(r.item["study"], old)
    }
    h.abort()
}
