use super::*;

fn client(parent: &Path, name: &str) -> Center {
    let workspace = parent.join(name);
    let support = parent.join(format!("{name}-settings"));
    let share = parent.join("nas");
    for path in [&workspace.join("items"), &support, &share.join("Study")] {
        fs::create_dir_all(path).unwrap()
    }
    Center {
        workspace,
        support,
        share,
        directory: "Study/Course Navigator".into(),
    }
}
fn put(c: &Center, row: &V) {
    save(&c.workspace.join("items/a.json"), row).unwrap();
}
fn get(c: &Center) -> V {
    json_file(&c.workspace.join("items/a.json")).unwrap()
}
fn row() -> V {
    json!({"id":"a","title":"第一节","source_url":"https://example.org/lesson","created_at":"2026-12-25","transcript":[{"start":0.0,"end":1.0,"text":"Hi"}],
"study":{"one_line":"Intro","time_map":[],"outline":[],"detailed_notes":"lesson","high_fidelity_text":"","translated_transcript":[{"start":0,"end":1,"text":"你好"}]}})
}
fn choose(c: &Center) -> V {
    let mut choices = json!({});
    for row in c.plan().unwrap()["rows"].as_array().unwrap() {
        let mut map = json!({});
        for (k, p) in row["parts"].as_object().unwrap() {
            map[k] = p["action"].clone()
        }
        choices[string(&row["id"])] = json!({"revision":row["revision"],"parts":map});
    }
    choices
}
fn apply(c: &Center) {
    c.apply(&choose(c), true, |_, _| {}).unwrap();
}
#[test]
fn first_upload_download_then_two_way_merge() {
    let root = tempfile::tempdir().unwrap();
    let a = client(root.path(), "a");
    let b = client(root.path(), "b");
    put(&a, &row());
    apply(&a);
    assert!(!a.plan().unwrap()["rows"][0]["changed"].as_bool().unwrap());
    apply(&b);
    assert_eq!(get(&b)["title"], "第一节");
    assert_eq!(b.plan().unwrap()["rows"][0]["changed"], false);
    let mut first = get(&a);
    first["study"]["detailed_notes"] = json!("from a");
    put(&a, &first);
    let mut second = get(&b);
    second["title"] = json!("from b");
    put(&b, &second);
    apply(&a);
    assert_eq!(choose(&b)["a"]["parts"]["study"], "down");
    assert_eq!(choose(&b)["a"]["parts"]["info"], "up");
    apply(&b);
    apply(&a);
    assert_eq!(get(&a)["title"], "from b");
    assert_eq!(get(&b)["study"]["detailed_notes"], "from a");
    assert_eq!(a.plan().unwrap()["rows"][0]["changed"], false);
}
#[test]
fn reject_parts_and_device_stick_until_manual_sync() {
    let root = tempfile::tempdir().unwrap();
    let a = client(root.path(), "a");
    put(&a, &row());
    let mut req = choose(&a);
    req["a"]["parts"]["study"] = json!("ignore");
    a.apply(&req, false, |_, _| {}).unwrap();
    let result = a.plan().unwrap();
    assert_eq!(result["rows"][0]["ask"], false);
    assert_eq!(result["rows"][0]["parts"]["study"]["muted"], true);
    let mut req = choose(&a);
    req["a"]["skip"] = json!(true);
    a.apply(&req, false, |_, _| {}).unwrap();
    assert_eq!(a.plan().unwrap()["rows"][0]["skipped"], true);
    a.disable().unwrap();
    assert!(a.disabled().unwrap());
    assert!(a.apply(&choose(&a), false, |_, _| {}).is_err());
    apply(&a);
    assert!(!a.disabled().unwrap());
    assert_eq!(a.plan().unwrap()["rows"][0]["skipped"], false);
}
#[test]
fn conflicts_are_explicit_and_stale_decisions_do_not_apply() {
    let root = tempfile::tempdir().unwrap();
    let a = client(root.path(), "a");
    let b = client(root.path(), "b");
    put(&a, &row());
    apply(&a);
    apply(&b);
    let mut av = get(&a);
    av["title"] = json!("mine");
    put(&a, &av);
    let previous = choose(&a);
    let mut bv = get(&b);
    bv["title"] = json!("other");
    put(&b, &bv);
    apply(&b);
    assert!(a.apply(&previous, true, |_, _| {}).is_err());
    let mut req = choose(&a);
    assert_eq!(req["a"]["parts"]["info"], "conflict");
    assert!(a.apply(&req, false, |_, _| {}).is_err());
    assert_eq!(get(&a)["title"], "mine");
    req["a"]["parts"]["info"] = json!("down");
    a.apply(&req, true, |_, _| {}).unwrap();
    assert_eq!(get(&a)["title"], "other");
    assert!(a
        .support
        .join("sync-history")
        .join(format!("{}.json", digest(&av)))
        .exists());
    fs::rename(
        a.workspace.join("items/a.json"),
        a.workspace.join("outside"),
    )
    .unwrap();
    assert_eq!(choose(&a)["a"]["parts"]["info"], "removed");
    assert!(a.apply(&choose(&a), false, |_, _| {}).is_err());
}
#[test]
fn media_is_content_addressed_and_shared_files_are_reused() {
    let root = tempfile::tempdir().unwrap();
    let a = client(root.path(), "a");
    let b = client(root.path(), "b");
    let mut r = row();
    r["video_source_type"] = json!("workspace");
    r["local_video_path"] = json!("downloads/demo.mp4");
    fs::create_dir(a.workspace.join("downloads")).unwrap();
    fs::write(a.workspace.join("downloads/demo.mp4"), b"example").unwrap();
    put(&a, &r);
    apply(&a);
    apply(&b);
    let file = courses::video_path(&get(&b), &b.workspace).unwrap();
    assert_eq!(fs::read(&file).unwrap(), b"example");
    assert_eq!(b.plan().unwrap()["rows"][0]["changed"], false);
    assert_eq!(
        fs::read_dir(a.root().unwrap().join("videos"))
            .unwrap()
            .count(),
        1
    );
    let shared = a.share.join("Study/external.mp4");
    fs::write(&shared, b"linked").unwrap();
    r["video_source_type"] = json!("external");
    r["local_video_path"] = json!(shared);
    put(&a, &r);
    apply(&a);
    apply(&b);
    assert_eq!(Path::new(string(&get(&b)["local_video_path"])), shared);
    assert_eq!(b.plan().unwrap()["rows"][0]["changed"], false);
    assert_eq!(fs::read(&file).unwrap(), b"example");
    assert_eq!(
        fs::read_dir(a.root().unwrap().join("videos"))
            .unwrap()
            .count(),
        1
    );
}
#[test]
fn no_share_never_creates_the_mount_and_missing_catalog_is_safe() {
    let root = tempfile::tempdir().unwrap();
    let mut a = client(root.path(), "a");
    put(&a, &row());
    apply(&a);
    let dir = a.root().unwrap();
    fs::rename(dir.join("catalog.json"), dir.join("saved")).unwrap();
    assert!(a.plan().is_err());
    a.share = root.path().join("not-mounted");
    assert!(a.plan().is_err());
    assert!(!a.share.exists());
    for bad in [
        "",
        "../movie.mp4",
        "/absolute",
        "x/../evil.mp4",
        "\\\\file",
        "A:/work",
        "a//b",
    ] {
        assert!(relative(bad).is_err())
    }
    assert!(relative("Study/课程学习/片段.mp4").is_ok());
}

fn direct(c: &Center) -> crate::library::Library {
    let private = c.support.join("server");
    let media = c.share.join("Study/Lessons");
    fs::create_dir_all(&private).unwrap();
    fs::create_dir_all(&media).unwrap();
    crate::library::Library::open_center(&c.root().unwrap(), &private, &c.share, &media).unwrap()
}
#[test]
fn center_server_reuses_desktop_revisions_and_writes_back() {
    let d = tempfile::tempdir().unwrap();
    let a = client(d.path(), "desktop");
    let mut v = row();
    v["video_source_type"] = json!("workspace");
    v["local_video_path"] = json!("downloads/sample.mp4");
    fs::create_dir(a.workspace.join("downloads")).unwrap();
    fs::write(a.workspace.join("downloads/sample.mp4"), b"video").unwrap();
    put(&a, &v);
    apply(&a);
    let root = a.root().unwrap();
    let start = fs::read(root.join("catalog.json")).unwrap();
    let mut nas = direct(&a);
    let first = nas.get("a").unwrap();
    assert_eq!(first["study"]["translated_transcript"][0]["text"], "你好");
    let video = courses::video_path(&first, &nas.root).unwrap();
    assert_eq!(fs::read(&video).unwrap(), b"video");
    assert_eq!(start, fs::read(root.join("catalog.json")).unwrap());
    let mut changed = get(&a);
    changed["title"] = json!("来自桌面");
    put(&a, &changed);
    apply(&a);
    assert_eq!(nas.summaries().unwrap()[0]["title"], "来自桌面");
    assert_eq!(
        nas.update(&first, json!({"title":"stale"}), None)
            .unwrap_err()
            .0,
        409
    );
    let next = nas
        .update(&first, json!({"collection_title":"归档"}), None)
        .unwrap();
    assert_eq!(next["title"], "来自桌面");
    assert_eq!(next["instance_id"], first["instance_id"]);
    let state = nas
        .models
        .validate("LibraryState", &json!({"collection_order":["归档"]}))
        .unwrap();
    nas.save_state(state.clone()).unwrap();
    drop(nas);
    let mut nas = direct(&a);
    assert_eq!(nas.state().unwrap(), state);
    assert_eq!(nas.get("a").unwrap()["collection_title"], "归档");
    apply(&a);
    assert_eq!(get(&a)["collection_title"], "归档");
    assert_eq!(choose(&a)["a"]["parts"]["video"], "same");
    assert!(!root.join("items").exists());
    assert!(!root.join(".legacy-migration-v1.json").exists());
    nas.detach(&next).unwrap();
    assert!(nas.get("a").unwrap()["local_video_path"].is_null());
    nas.delete("a").unwrap();
    assert!(direct(&a).get("a").is_err());
    assert!(video.is_file());
    assert!(root.join("history").read_dir().unwrap().count() >= 3);
}

#[test]
fn direct_managed_movies_roundtrip_and_reject_outside_paths() {
    let d = tempfile::tempdir().unwrap();
    let c = client(d.path(), "a");
    put(&c, &row());
    apply(&c);
    let mut nas = direct(&c);
    fs::create_dir_all(nas.root.join("downloads/one")).unwrap();
    fs::write(
        nas.root.join("downloads/one/file.mp4"),
        b"new uploaded video",
    )
    .unwrap();
    let mut v = json!({"id":"b","source_url":"local-video://b","title":"上传","created_at":"today","local_video_path":"downloads/one/file.mp4","video_source_type":"workspace"});
    let original = nas.create(&v).unwrap();
    assert!(nas.create(&v).is_err());
    assert_eq!(nas.import_key("b").unwrap(), "b-imported");
    assert_eq!(
        direct(&c).get("b").unwrap()["instance_id"],
        original["instance_id"]
    );
    let b = client(d.path(), "b");
    apply(&b);
    let data = json_file(&b.workspace.join("items/b.json")).unwrap();
    assert_eq!(
        fs::read(courses::video_path(&data, &b.workspace).unwrap()).unwrap(),
        b"new uploaded video"
    );
    v["id"] = json!("c");
    v["source_url"] = json!("external-video://c");
    v["video_source_type"] = json!("external");
    v["local_video_path"] = json!(d.path().join("forbidden.mp4"));
    fs::write(d.path().join("forbidden.mp4"), b"x").unwrap();
    assert!(nas.create(&v).is_err());
    let path = nas.media_root().unwrap().join("reference.mp4");
    fs::write(&path, b"ok").unwrap();
    v["local_video_path"] = json!(path);
    nas.create(&v).unwrap();
    assert_eq!(
        courses::video_path(&nas.get("c").unwrap(), &nas.root).unwrap(),
        path
    );
    nas.delete("c").unwrap();
    assert!(path.exists());
    let saved = nas.get("b").unwrap();
    fs::create_dir(nas.root.join(".publishing")).unwrap();
    assert!(nas.update(&saved, json!({"title":"later"}), None).is_err());
    assert_eq!(nas.get("b").unwrap()["title"], "上传");
    let mut replaced = read_catalog_for_test(&c);
    replaced["center"] = json!("other");
    save(&nas.root.join("catalog.json"), &replaced).unwrap();
    assert!(nas.summaries().is_err());
}
fn read_catalog_for_test(c: &Center) -> V {
    json_file(&c.root().unwrap().join("catalog.json")).unwrap()
}
