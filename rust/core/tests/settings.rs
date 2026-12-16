use navigator_core::{models::Models, settings::Settings};
use serde_json::json;
use std::fs;

#[test]
fn secret_scope_and_env_reload() {
    let tmp = tempfile::tempdir().unwrap();
    let p = tmp.path();
    let path = p.join(".env");
    fs::write(&path, "# keep\nOTHER=v\n").unwrap();
    let m = Models::default();
    let open = || Settings::load(Some(path.clone()), p.into(), None, &m).unwrap();
    let mut s = open();
    let mut raw = json!({"profiles":[{"id":"x","name":"模型","base_url":"https://example.invalid/v1","model":"m","api_key":"测试配置示例值🧪"}],"learning_model_id":"x","global_model_id":"x","translation_model_id":"x"});
    let mut save = |v: &serde_json::Value| {
        s.update("model", m.validate("ModelSettingsUpdate", v).unwrap(), v)
            .unwrap()
    };
    let first = save(&raw);
    assert_eq!(first, open().public("model"));
    assert!(first["profiles"][0].get("api_key").is_none());
    raw["profiles"][0]["api_key"] = json!(null);
    raw["profiles"][0]["base_url"] = json!("https://example.invalid/v1/chat/completions");
    assert_eq!(save(&raw)["profiles"][0]["has_api_key"], true);
    raw["profiles"][0]["provider_type"] = json!("anthropic");
    assert_eq!(save(&raw)["profiles"][0]["has_api_key"], false);
    assert!(fs::read_to_string(path).unwrap().contains("OTHER=v"));
}
#[test]
fn rollback_and_leases() {
    let d = tempfile::tempdir().unwrap();
    let p = d.path();
    let mut s = Settings::load(Some(p.join("bad")), p.into(), None, &Models::default()).unwrap();
    fs::create_dir(p.join("bad")).unwrap();
    let v = json!({"auto_cleanup_enabled":false});
    assert_eq!(s.update("asr-cache", v.clone(), &v).unwrap_err().0, 500);
    assert_eq!(s.public("asr-cache")["auto_cleanup_enabled"], true);
    let root = p.join("subtitles");
    fs::create_dir(&root).unwrap();
    let file = root.join("a.MP3");
    fs::write(&file, b"123").unwrap();
    fs::write(root.join("a.vtt"), b"hi").unwrap();
    let lease = s.artifacts.lease(&root).unwrap();
    assert_eq!(s.cleanup()["cleaned_bytes"], 0);
    drop(lease);
    assert_eq!(s.cleanup()["cleaned_bytes"], 3);
    assert!(root.join("a.vtt").exists());
}

#[test]
fn cache_formats_threshold_and_disabled_cleanup() {
    let d = tempfile::tempdir().unwrap();
    let p = d.path();
    let root = p.join("subtitles");
    fs::create_dir(&root).unwrap();
    let env = p.join("settings.env");
    let open = || Settings::load(Some(env.clone()), p.into(), None, &Models::default()).unwrap();
    for ext in [
        "aac", "aiff", "alac", "flac", "m4a", "mka", "mp3", "ogg", "opus", "wav", "wma", "webm",
        "vtt", "bin", "mp4", "part",
    ] {
        fs::write(root.join(format!("a.{ext}")), b"x").unwrap();
    }
    assert_eq!(open().cleanup()["cleaned_bytes"], 12);
    assert_eq!(fs::read_dir(&root).unwrap().count(), 4);
    let file = root.join("large.opus");
    let n = 500 * 1024 * 1024;
    fs::File::create(&file).unwrap().set_len(n).unwrap();
    assert_eq!(open().public("asr-cache")["size_bytes"], n);
    fs::File::create(&file).unwrap().set_len(n + 1).unwrap();
    fs::write(
        &env,
        "COURSE_NAVIGATOR_ASR_CACHE_AUTO_CLEANUP_ENABLED=false",
    )
    .unwrap();
    let mut s = open();
    assert!(file.exists());
    let req = json!({"auto_cleanup_enabled":true});
    s.update("asr-cache", req.clone(), &req).unwrap();
    assert!(!file.exists());
}
#[test]
fn model_lookup_checks_actual_endpoint() {
    let d = tempfile::tempdir().unwrap();
    let p = d.path();
    let m = Models::default();
    let mut settings = Settings::load(None, p.into(), None, &m).unwrap();
    for (provider, base, expected) in [
        (
            "anthropic",
            "https://api.anthropic.com",
            "https://api.anthropic.com/v1",
        ),
        (
            "anthropic",
            "https://fixture.test/anthropic",
            "https://fixture.test/anthropic/v1",
        ),
        (
            "anthropic",
            "https://fixture.test/anthropic/messages",
            "https://fixture.test/anthropic",
        ),
        (
            "openai",
            "https://fixture.test/v1/chat/completions",
            "https://fixture.test/v1",
        ),
    ] {
        let raw = json!({"profiles":[{"id":"x","name":"n","model":"m","base_url":base,"provider_type":provider,"api_key":"fixture"}],"translation_model_id":"x","learning_model_id":"x","global_model_id":"x"});
        settings
            .update(
                "model",
                m.validate("ModelSettingsUpdate", &raw).unwrap(),
                &raw,
            )
            .unwrap();
        let mut request = json!({"profile_id":"x","provider_type":provider,"base_url":base});
        let (_, url, key) = settings.model_request(&request).unwrap();
        assert_eq!(url, format!("{expected}/models"));
        assert_eq!(key, "fixture");
        request["base_url"] = json!("https://different.invalid");
        assert_eq!(settings.model_request(&request).unwrap_err().0, 400);
    }
}

#[test]
fn explicit_env_is_independent_of_current_working_directory() {
    let d = tempfile::tempdir().unwrap();
    let p = d.path();
    let path = p.join("project/.env");
    let mut settings = Settings::load(
        Some(path.clone()),
        p.join("data"),
        Some(p.join("workspace")),
        &Models::default(),
    )
    .unwrap();
    let v = json!({"auto_cleanup_enabled":false});
    settings.update("asr-cache", v.clone(), &v).unwrap();
    assert!(path.is_file());
    assert!(!p.join(".env").exists());
    assert!(!p.join("data/.env").exists());
}

#[test]
fn migration_is_exact_atomic_and_never_overwrites_changes() {
    use navigator_core::library::{migrate_private_file, private_text};
    use std::fs;
    let dir = tempfile::tempdir().unwrap();
    let src = dir.path().join("runtime/project/.env");
    let dst = dir.path().join("settings.env");
    assert!(!migrate_private_file(&src, &dst).unwrap());
    assert!(!dst.exists());
    fs::create_dir_all(src.parent().unwrap()).unwrap();
    let raw = b"# test\r\nEXAMPLE=\"quoted\"\nOTHER=1";
    fs::write(&src, raw).unwrap();
    assert!(migrate_private_file(&src, dir.path()).is_err());
    assert_eq!(fs::read(&src).unwrap(), raw);
    assert!(migrate_private_file(&src, &dst).unwrap());
    assert_eq!(fs::read(&dst).unwrap(), raw);
    private_text(&dst, "OTHER=2").unwrap();
    assert!(!migrate_private_file(&src, &dst).unwrap());
    assert_eq!(fs::read(&dst).unwrap(), b"OTHER=2");
    assert_eq!(fs::read(&src).unwrap(), raw);
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        assert_eq!(
            fs::metadata(dst).unwrap().permissions().mode() & 0o777,
            0o600
        );
    }
}

#[test]
fn server_setting_quotes_round_trip_control_characters() {
    let dir = tempfile::tempdir().unwrap();
    let env = dir.path().join("settings.env");
    let models = Models::default();
    let open = || Settings::load(Some(env.clone()), dir.path().into(), None, &models).unwrap();
    let fixture = "begin\u{8}\u{c}\u{1}\t\r\n\"\\end";
    let payload = json!({"custom":{"api_key":fixture}});
    open()
        .update(
            "online-asr",
            models
                .validate("OnlineAsrSettingsUpdate", &payload)
                .unwrap(),
            &payload,
        )
        .unwrap();
    let text = fs::read_to_string(env).unwrap();
    let actual = navigator_shared::parse_env_text(&text);
    assert_eq!(actual["COURSE_NAVIGATOR_CUSTOM_ASR_API_KEY"], fixture);
    assert!(text.contains(
        "COURSE_NAVIGATOR_CUSTOM_ASR_API_KEY=\"begin\u{8}\u{c}\u{1}\t\r\\n\\\"\\\\end\""
    ));
}
