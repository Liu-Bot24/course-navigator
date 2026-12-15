//! Same state and advisory lock protocol as the P2 updater.
use super::processes::tool;
use navigator_core::{bad, id, Result};
use regex::Regex;
use serde_json::Value;
use std::{
    env,
    fs::{self, File},
    path::{Path, PathBuf},
    sync::LazyLock,
};
static KEY: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"^[0-9]{4}\.[0-9]{2}\.[0-9]{2}(?:\.[0-9]+)?-[a-f0-9]{32}$").unwrap()
});
pub struct Pin {
    pub path: PathBuf,
    lease: Option<(PathBuf, File)>,
}
fn lock(root: &Path) -> Result<File> {
    fs::create_dir_all(root)?;
    let file = File::options()
        .create(true)
        .truncate(false)
        .read(true)
        .write(true)
        .open(root.join("state.lock"))?;
    file.lock()?;
    Ok(file)
}
fn state(root: &Path) -> Result<Value> {
    let invalid = || bad("提取器版本记录无效");
    let data = match fs::read(root.join("state.json")) {
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
            return Ok(serde_json::json!({"active":"bundled"}))
        }
        x => x?,
    };
    let v: Value = serde_json::from_slice(&data).map_err(|_| invalid())?;
    for k in ["active", "previous"] {
        if k == "previous" && v[k].is_null() {
            continue;
        }
        let name = v[k].as_str().ok_or_else(invalid)?;
        if name != "bundled" && !KEY.is_match(name) {
            return Err(invalid());
        }
    }
    Ok(v)
}
impl Pin {
    pub fn new() -> Result<Self> {
        let root = env::var_os("COURSE_NAVIGATOR_EXTRACTOR_DIR")
            .filter(|s| !s.is_empty())
            .map(PathBuf::from);
        Self::at(root.as_deref())
    }
    fn at(root: Option<&Path>) -> Result<Self> {
        if let Some(root) = root {
            let _state = lock(root)?;
            let v = state(root)?;
            let key = v["active"].as_str().unwrap();
            if key != "bundled" {
                let dir = root.join(key);
                if dir.is_symlink() {
                    return Err(bad("提取器版本记录无效"));
                }
                let path = dir.join(format!("yt-dlp{}", env::consts::EXE_SUFFIX));
                let marker = dir.join(format!(".using-{}", id()));
                let f = File::create_new(&marker)?;
                f.lock()?;
                return Ok(Self {
                    path,
                    lease: Some((marker, f)),
                });
            }
        }
        Ok(Self {
            path: tool("yt-dlp").unwrap_or_else(|| "yt-dlp".into()),
            lease: None,
        })
    }
}
impl Drop for Pin {
    fn drop(&mut self) {
        let Some((marker, file)) = self.lease.take() else {
            return;
        };
        let dir = marker.parent().unwrap();
        let root = dir.parent().unwrap();
        let Ok(_guard) = lock(root) else { return };
        drop(file);
        let _ = fs::remove_file(&marker);
        let Ok(v) = state(root) else { return };
        let Some(key) = dir.file_name().and_then(|s| s.to_str()) else {
            return;
        };
        if !KEY.is_match(key) || dir.is_symlink() || v["active"] == key || v["previous"] == key {
            return;
        }
        let Ok(files) = fs::read_dir(dir) else { return };
        for entry in files {
            let Ok(entry) = entry else { return };
            if entry.file_name().to_string_lossy().starts_with(".using-") {
                let Ok(f) = File::options().read(true).write(true).open(entry.path()) else {
                    return;
                };
                if f.try_lock().is_err() {
                    return;
                }
            }
        }
        let _ = fs::remove_dir_all(dir);
    }
}
#[test]
fn leases_survive_two_switches() {
    let d = tempfile::tempdir().unwrap();
    let root = d.path();
    let key = format!("2026.12.12-{}", id());
    fs::create_dir(root.join(&key)).unwrap();
    let switch =
        |s: &str| fs::write(root.join("state.json"), format!(r#"{{"active":"{s}"}}"#)).unwrap();
    switch(&key);
    let a = Pin::at(Some(root)).unwrap();
    let b = Pin::at(Some(root)).unwrap();
    switch("bundled");
    drop(a);
    assert!(b.path.starts_with(root.join(&key)));
    assert!(root.join(&key).exists());
    drop(b);
    assert!(!root.join(&key).exists());
    switch("../bad");
    assert!(Pin::at(Some(root)).is_err());
}
