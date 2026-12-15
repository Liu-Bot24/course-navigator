use navigator_core::{courses::*, inputs::course_input, library::Library, models::Models};
use serde_json::{json, Value};
use std::fs;

fn course() -> Value {
    json!({"id":"a","created_at":"2020-10-20","source_url":"https://[broken","title":"Title","ignored":1})
}
#[test]
fn merged_atomic_edits_conflicts_and_reimport() {
    let dir = tempfile::tempdir().unwrap();
    let p = dir.path();
    let mut a = Library::open(p, p, None).unwrap();
    let old = a.create(&course()).unwrap();
    assert!(old.get("ignored").is_none());
    assert!(a.get("../a").is_err());
    let mut b = Library::open(p, p, None).unwrap();
    b.update(&old, json!({"title":"changed"}), None).unwrap();
    assert_eq!(
        a.update(&old, json!({"sort_order":1}), None).unwrap()["title"],
        "changed"
    );
    assert_eq!(
        a.update(&old, json!({"title":"oops"}), None).unwrap_err().0,
        409
    );
    assert_eq!(
        a.update(&old, json!({}), Some(course_input)).unwrap_err().0,
        409
    );
    a.delete("a").unwrap();
    assert_eq!(b.update(&old, json!({}), None).unwrap_err().0, 409);
    let new = a.create(&course()).unwrap();
    assert_ne!(new["instance_id"], old["instance_id"]);
    assert_eq!(b.update(&old, json!({}), None).unwrap_err().0, 409);
    assert_eq!(fs::read_dir(p.join("items")).unwrap().count(), 1);
}
#[test]
fn cache_migration_corruption_and_legacy_uuid() {
    let d = tempfile::tempdir().unwrap();
    let p = d.path();
    let w = p.join("w");
    fs::create_dir(p.join("items")).unwrap();
    fs::write(p.join("items/a.json"), course().to_string()).unwrap();
    fs::write(p.join("items/b.json"), "[]").unwrap();
    let mut a = Library::open(&w, p, None).unwrap();
    let original = a.get("a").unwrap();
    assert!(std::sync::Arc::ptr_eq(&original, &a.get("a").unwrap()));
    assert_eq!(
        original["instance_id"].as_str().unwrap().chars().nth(12),
        Some('5')
    );
    assert_eq!(a.summaries().unwrap()[0]["title"], "Title");
    assert_eq!(a.errors.len(), 1);
    assert!(!fs::read_to_string(w.join("items/a.json"))
        .unwrap()
        .contains("instance_id"));
    let mut changed = course();
    changed["title"] = json!("longer title");
    fs::write(w.join("items/a.json"), changed.to_string()).unwrap();
    assert_eq!(a.get("a").unwrap()["title"], "longer title");
    assert_eq!(a.get("a").unwrap()["instance_id"], original["instance_id"]);
    a.delete("a").unwrap();
    assert!(Library::open(&w, p, None).unwrap().get("a").is_err());
}
#[test]
fn transcript_milliseconds_and_language() {
    let mut item = course();
    item["transcript"] = json!([{"start":0.0005,"end":3.1234,"text":" hello "}]);
    let req = json!({"transcript":[{"start":0.001,"end":3.123,"text":"hello"}],"language":null});
    let changes = edit_transcript(&item, &req, &req).unwrap();
    assert_eq!(changes["transcript"], item["transcript"]);
    assert!(changes.get("transcript_language").is_none());
    assert!(transcript(&json!([{"start":1.,"end":0.,"text":"x"}])).is_err());
}
#[test]
fn validation_paths_and_nested_defaults() {
    let models = Models::default();
    let e = models
        .validate(
            "TranscriptUpdateRequest",
            &json!({"transcript":[{"start":-1,"end":"wrong"}],"language":"bad-"}),
        )
        .unwrap_err();
    assert_eq!(e.1.as_array().unwrap().len(), 4);
    assert_eq!(e.1[0]["ctx"], json!({"ge":0}));
    let m = models.validate("AsrCorrectionRequest", &json!({})).unwrap();
    assert_eq!(m["search"]["result_limit"], 5);
    assert!(models
        .validate(
            "CourseShareItem",
            &json!({"title":"","source_url":" --help"})
        )
        .is_err());
}
#[test]
fn local_startup_probe_and_stale_detach() {
    let d = tempfile::tempdir().unwrap();
    let p = d.path();
    let mut a = Library::open(p, p, None).unwrap();
    fs::create_dir(p.join("downloads")).unwrap();
    let file = p.join("downloads/a.mp4");
    fs::write(&file, "old").unwrap();
    let mut v = course();
    v["source_url"] = json!("local-video://a");
    v["local_video_path"] = json!("old/a.mp4");
    a.create(&v).unwrap();
    let mut b = Library::open(p, p, Some(|_| Some(67.5))).unwrap();
    let old = b.get("a").unwrap();
    assert_eq!(old["duration"], 67.5);
    assert_eq!(old["course_index"], 1.);
    a.delete("a").unwrap();
    fs::write(&file, "new").unwrap();
    a.create(&v).unwrap();
    assert_eq!(b.detach(&old).unwrap_err().0, 409);
    assert_eq!(fs::read_to_string(file).unwrap(), "new");
}

#[test]
fn full_list_rechecks_availability_and_translations_after_cache_hits() {
    let d = tempfile::tempdir().unwrap();
    let p = d.path();
    let mut lib = Library::open(p, p, None).unwrap();
    let mut item = course();
    item["duration"] = json!(12.);
    let old = lib.create(&item).unwrap();
    let first = lib.items_json().unwrap();
    assert_eq!(first, lib.items_json().unwrap());
    let projected = |l: &mut Library| {
        serde_json::from_slice::<Value>(&l.items_json().unwrap()).unwrap()[0].clone()
    };
    let t = json!([{"start":0.,"end":1.,"text":"Hello"}]);
    let changes = json!({"title":"Edited","transcript":t,"video_source_type":"workspace","local_video_path":"downloads/a.mp4",
 "study":{"one_line":"","time_map":[],"outline":[],"detailed_notes":"","high_fidelity_text":"","translated_transcript":t}});
    lib.update(&old, changes, None).unwrap();
    assert_eq!(projected(&mut lib)["title"], "Edited");
    assert_eq!(
        projected(&mut lib)["study"]["translated_transcript"],
        json!([])
    );
    assert!(projected(&mut lib)["local_video_path"].is_null());
    fs::create_dir(p.join("downloads")).unwrap();
    fs::write(p.join("downloads/a.mp4"), "video").unwrap();
    assert_eq!(projected(&mut lib)["local_video_path"], "downloads/a.mp4");
    assert_ne!(
        lib.get("a").unwrap()["study"]["translated_transcript"],
        json!([])
    );
}
