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
    s.set_active(file.clone(), true);
    assert_eq!(s.cleanup()["cleaned_bytes"], 0);
    s.set_active(file, false);
    assert_eq!(s.cleanup()["cleaned_bytes"], 3);
    assert!(root.join("a.vtt").exists());
}
