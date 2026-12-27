//! No resident sync process. IPC entry points run on the launcher's blocking pool.
use crate::{config, run_blocking};
use navigator_core::{center::Center, library::private_text};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::{fs, path::PathBuf, sync::Mutex};
use tauri::Emitter;

pub static SYNC: Mutex<()> = Mutex::new(());
const BUSY: &str = "正在检查或同步课程，请稍后重试。";

#[derive(Serialize, Deserialize, Clone)]
pub struct Location {
    share: PathBuf,
    directory: String,
}

fn settings() -> PathBuf {
    config::application_support_dir().join("center.json")
}
pub(crate) fn has_saved_location(path: &std::path::Path) -> bool {
    fs::read(path)
        .ok()
        .and_then(|data| serde_json::from_slice::<Location>(&data).ok())
        .is_some_and(|loc| !loc.share.as_os_str().is_empty() && !loc.directory.trim().is_empty())
}
fn require_enabled() -> Result<(), String> {
    if crate::source::enabled() {
        Ok(())
    } else {
        Err("请先在启动器设置中启用 NAS。".into())
    }
}

fn configured() -> Result<Option<Location>, String> {
    match fs::read(settings()) {
        Ok(data) => {
            serde_json::from_slice(&data).map_err(|_| "中心库设置损坏，请重新选择目录。".into())
        }
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(_) => Err("无法读取中心库设置。".into()),
    }
}
fn open(location: Location) -> Center {
    Center {
        workspace: config::load_config().workspace_dir.into(),
        support: config::application_support_dir(),
        share: location.share,
        directory: location.directory,
    }
}

#[tauri::command]
pub async fn center_location() -> Result<Value, String> {
    run_blocking(|| {
        let _guard = SYNC.try_lock().map_err(|_| BUSY)?;
        if !crate::source::enabled() {
            return Ok(Value::Null);
        }
        let Some(location) = configured()? else {
            return Ok(Value::Null);
        };
        let disabled = open(location.clone()).disabled()?;
        Ok(json!({"location":location,"disabled":disabled}))
    })
    .await?
}

#[tauri::command]
pub async fn center_configure(location: Option<Location>) -> Result<(), String> {
    run_blocking(move || {
        let _guard = SYNC.try_lock().map_err(|_| BUSY)?;
        require_enabled()?;
        if let Some(loc) = location {
            let center = open(loc.clone());
            center.plan()?;
            private_text(&settings(), &json!(loc).to_string())
                .map_err(|_| "无法保存中心库设置。".to_string())
        } else {
            // Disconnecting does not discard saved per-course choices.
            private_text(&settings(), "null").map_err(|_| "无法断开中心库。".to_string())
        }
    })
    .await?
}

#[tauri::command]
pub async fn center_disable() -> Result<(), String> {
    run_blocking(|| {
        let _guard = SYNC.try_lock().map_err(|_| BUSY)?;
        require_enabled()?;
        open(configured()?.ok_or("未配置中心库")?).disable()
    })
    .await?
}

fn progress(app: &tauri::AppHandle, n: usize, total: usize) {
    if n == total || n == 1 || n % 10 == 0 {
        let _ = app.emit("center-progress", json!({"done":n,"total":total}));
    }
}

#[tauri::command]
pub async fn center_plan(app: tauri::AppHandle, manual: bool) -> Result<Value, String> {
    run_blocking(move || {
        let _guard = SYNC.try_lock().map_err(|_| BUSY)?;
        if !crate::source::enabled() || (!manual && crate::source::is_nas()) {
            return Ok(Value::Null);
        }
        let Some(location) = configured()? else {
            return Ok(Value::Null);
        };
        let c = open(location);
        if !manual && c.disabled()? {
            return Ok(Value::Null);
        }
        let mut plan = c.plan()?;
        if !manual {
            let mut approved = json!({});
            // Only non-conflicting deltas of previously accepted sections can run silently.
            for row in plan["rows"].as_array().unwrap() {
                if row["ask"] == true || row["skipped"] == true {
                    continue;
                }
                let mut parts = json!({});
                for (key, part) in row["parts"].as_object().unwrap() {
                    if part["known"] == true
                        && matches!(part["action"].as_str(), Some("up" | "down"))
                    {
                        parts[key] = part["action"].clone();
                    }
                }
                if parts.as_object().is_some_and(|m| !m.is_empty()) {
                    approved[row["id"].as_str().unwrap()] =
                        json!({"parts":parts,"revision":row["revision"]});
                }
            }
            if !approved.as_object().unwrap().is_empty() {
                let result = c.apply(&approved, false, |a, b| progress(&app, a, b))?;
                plan = c.plan()?;
                plan["completed"] = result;
            }
            plan["rows"]
                .as_array_mut()
                .unwrap()
                .retain(|row| row["ask"] == true);
        }
        Ok(plan)
    })
    .await?
}

#[tauri::command]
pub async fn center_apply(
    app: tauri::AppHandle,
    choices: Value,
    manual: bool,
    workspace: String,
    center: String,
) -> Result<Value, String> {
    run_blocking(move || {
        let _guard = SYNC.try_lock().map_err(|_| BUSY)?;
        require_enabled()?;
        let c = open(configured()?.ok_or("未配置中心库")?);
        if c.workspace != PathBuf::from(workspace)
            || c.share.join(&c.directory) != PathBuf::from(center)
        {
            return Err("课程库已切换，请重新检查。".into());
        }
        c.apply(&choices, manual, |n, total| progress(&app, n, total))
    })
    .await?
}
