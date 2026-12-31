//! Source preference is independent of the existing local workspace and
//! optional SMB sync settings. A NAS connection lives only in this launcher.
use crate::{center_sync, config, refresh_tray_menu, runtime};
use navigator_core::library::private_text;
use navigator_server::relay::{Browser, Connection, Transcriber};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::{
    fs,
    path::{Path, PathBuf},
};
use tauri::Manager;

#[derive(Default, Serialize, Deserialize)]
#[serde(default)]
struct Source {
    // Missing on versions that predate the opt-in switch.
    enabled: Option<bool>,
    nas: bool,
    address: String,
    key: String,
    certificate: String,
}
impl Source {
    fn enabled(&self) -> bool {
        self.enabled == Some(true)
    }
    fn set_enabled(&mut self, enabled: bool) {
        self.enabled = Some(enabled);
        if !enabled {
            self.nas = false
        }
    }
    fn public(&self) -> Value {
        if !self.enabled() {
            return json!({"enabled":false,"nas":false,"address":"","configured":false,"pinned":false});
        }
        json!({"enabled":true,"nas":self.nas,"address":self.address,"configured":!self.key.is_empty(),"pinned":!self.certificate.is_empty()})
    }
    fn load(path: &Path) -> Result<Self, String> {
        let mut pref: Self = match fs::read(path) {
            Ok(data) => serde_json::from_slice(&data).map_err(|_| "课程来源配置无法识别。")?,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Self::default(),
            Err(_) => return Err("无法读取课程来源配置。".into()),
        };
        // Only look at saved metadata, never mount or probe a share to decide.
        let enabled = pref.enabled.unwrap_or_else(|| {
            pref.nas
                || !pref.key.is_empty()
                || center_sync::has_saved_location(&path.with_file_name("center.json"))
        });
        pref.set_enabled(enabled);
        Ok(pref)
    }
    fn select(&mut self, enabled: Option<bool>, nas: bool, editing: bool) -> Result<(), String> {
        if let Some(value) = enabled {
            self.set_enabled(value);
        }
        if (nas || editing) && !self.enabled() {
            return Err("请先在启动器设置中启用 NAS。".into());
        }
        self.nas = nas;
        Ok(())
    }
    fn connection(&self) -> Result<Connection, String> {
        Connection::new(&self.address, &self.key, &self.certificate)
    }
    fn edit(
        &mut self,
        address: &str,
        key: &str,
        certificate: Option<String>,
    ) -> Result<(), String> {
        let address = address.trim().trim_end_matches('/');
        let changed = address != self.address;
        if changed && key.trim().is_empty() {
            return Err("服务地址已更改，请输入该 NAS 的访问密钥。".into());
        }
        if changed {
            self.certificate.clear()
        }
        if let Some(pem) = certificate {
            if !pem.is_empty()
                && (!pem.trim().starts_with("-----BEGIN CERTIFICATE-----")
                    || pem.contains("PRIVATE KEY"))
            {
                return Err("只可导入公开的 PEM 证书。".into());
            }
            self.certificate = pem;
        }
        self.address = address.to_owned();
        if !key.trim().is_empty() {
            self.key = key.trim().to_owned()
        }
        self.connection()?;
        Ok(())
    }
}
fn path() -> PathBuf {
    config::application_support_dir().join("source.json")
}
pub fn is_nas() -> bool {
    Source::load(&path()).is_ok_and(|p| p.nas)
}
pub fn enabled() -> bool {
    Source::load(&path()).is_ok_and(|p| p.enabled())
}
#[derive(Default)]
pub struct Active(tokio::sync::Mutex<Option<Session>>);

/// Select only the configured library. Never switch an unavailable NAS request
/// to the local library (or vice versa).
pub(crate) async fn agent_connection(state: &Active) -> Result<Option<Connection>, String> {
    let active = state.0.lock().await;
    if !Source::load(&path())?.nas {
        return Ok(None);
    }
    active
        .as_ref()
        .map(|s| Some(s.connection.clone()))
        .ok_or_else(|| "请先从启动器连接 NAS 中心库。".into())
}

struct Session {
    connection: Connection,
    worker: Transcriber,
    browser: Option<Browser>,
}
impl Session {
    fn new(connection: Connection) -> Self {
        let worker = connection.start_transcriber(config::application_support_dir());
        Self {
            connection,
            worker,
            browser: None,
        }
    }
    async fn browser_url(&mut self) -> Result<&str, String> {
        if self.browser.as_ref().is_none_or(|b| !b.active()) {
            let local = config::load_config().web_port;
            let preferred = if local == 15175 { 15176 } else { 15175 };
            self.browser = Some(self.connection.clone().listen(preferred).await?);
        }
        Ok(&self.browser.as_ref().unwrap().url)
    }
}

// The tray can outlive its panel. A single outbound connection follows the
// selected library, independent of opening, hiding or recreating the window.
pub fn restore(app: tauri::AppHandle, resume_browser: bool) {
    tauri::async_runtime::spawn(async move {
        let state = app.state::<Active>();
        let mut active = state.0.lock().await;
        if active.is_none() {
            if let Ok(source) = Source::load(&path()) {
                if source.nas {
                    *active = source.connection().ok().map(Session::new);
                    if let Some(session) = active.as_mut().filter(|_| resume_browser) {
                        // Restore a previously open tab after an in-place upgrade.
                        // Do not launch another browser or take desktop focus.
                        let _ = session.browser_url().await;
                    }
                }
            }
        }
    });
}
pub fn shutdown(app: &tauri::AppHandle) {
    let Some(state) = app.try_state::<Active>() else {
        return;
    };
    tauri::async_runtime::block_on(async {
        let mut active = state.0.lock().await;
        if let Some(session) = active.take() {
            drop(session.browser);
            session.worker.stop().await;
        }
    });
}

#[tauri::command]
pub fn get_source() -> Result<Value, String> {
    Ok(Source::load(&path())?.public())
}

#[tauri::command]
pub async fn save_source(
    app: tauri::AppHandle,
    nas: bool,
    enabled: Option<bool>,
    address: Option<String>,
    key: Option<String>,
    certificate: Option<String>,
) -> Result<Value, String> {
    let state = app.state::<Active>();
    let mut active = state.0.lock().await;
    let mut pref = match Source::load(&path()) {
        Ok(s) => s,
        Err(_) if !nas && address.is_none() => Source::default(),
        Err(e) => return Err(e),
    };
    pref.select(enabled, nas, address.is_some())?;
    if let Some(address) = address {
        pref.edit(&address, &key.unwrap_or_default(), certificate)?;
        pref.connection()?.check().await?;
    }
    let service = app.state::<runtime::ServiceState>();
    let _guard = service
        .begin_operation("migrating", "正在切换课程来源")
        .ok_or("正在处理本机任务，请稍后再试。")?;
    let _sync = center_sync::SYNC
        .try_lock()
        .map_err(|_| "正在对比或同步课程，请稍后再试。")?;
    if nas && service.has_live_service() {
        return Err("请先停止本机课程服务，再切换到 NAS。".into());
    }
    let raw = serde_json::to_string(&pref).map_err(|_| "不能保存课程来源。")?;
    private_text(&path(), &raw).map_err(|_| "不能保存课程来源。")?;
    *active = if nas {
        pref.connection().ok().map(Session::new)
    } else {
        None
    };
    drop(_sync);
    drop(_guard);
    let _ = refresh_tray_menu(&app);
    Ok(pref.public())
}

#[tauri::command]
pub async fn connect_nas(app: tauri::AppHandle, open: bool) -> Result<(), String> {
    let active = app.state::<Active>();
    let mut session = active.0.lock().await;
    let pref = Source::load(&path())?;
    if !pref.nas {
        return Err("请先切换至 NAS 来源。".into());
    }
    if session.as_ref().is_none_or(|s| !s.worker.running()) {
        *session = Some(Session::new(pref.connection()?));
    }
    let session = session.as_mut().unwrap();
    session.connection.check().await?;
    if open {
        open::that(session.browser_url().await?).map_err(|_| "无法打开浏览器。")?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn existing_connections_survive_and_disable_is_authoritative() {
        let dir = tempfile::tempdir().unwrap();
        let p = dir.path().join("source.json");
        let secret = "a".repeat(64);
        let old =
            json!({"nas":true,"key":secret,"address":"https://nas.local:15173","certificate":""});
        private_text(&p, &old.to_string()).unwrap();
        let mut pref = Source::load(&p).unwrap();
        assert!(pref.enabled() && pref.nas);
        pref.select(Some(false), false, false).unwrap();
        private_text(&p, &serde_json::to_string(&pref).unwrap()).unwrap();
        let mut off = Source::load(&p).unwrap();
        assert!(!off.enabled() && !off.nas);
        assert_eq!(off.public()["address"], "");
        assert!(off.select(None, true, true).is_err());
        off.select(Some(true), false, false).unwrap();
        assert!(off.enabled() && !off.nas);
        assert_eq!(off.key, secret);
        assert!(!off.public().to_string().contains(&secret));
        assert!(off.connection().is_ok());
    }
    #[test]
    fn legacy_sync_only_settings_do_not_start_a_web_connection() {
        let dir = tempfile::tempdir().unwrap();
        let p = dir.path().join("source.json");
        let location = dir.path().join("center.json");
        private_text(&location, "null").unwrap();
        assert!(!Source::load(&p).unwrap().enabled());
        private_text(
            &location,
            &json!({"share":"/never-mounted","directory":"Study"}).to_string(),
        )
        .unwrap();
        let pref = Source::load(&p).unwrap();
        assert!(pref.enabled() && !pref.nas);
        private_text(&p, r#"{"enabled":false,"nas":true}"#).unwrap();
        let pref = Source::load(&p).unwrap();
        assert!(!pref.enabled() && !pref.nas);
    }
    #[test]
    fn missing_source_is_local_and_redacted() {
        let dir = tempfile::tempdir().unwrap();
        let p = dir.path().join("source.json");
        let mut source = Source::load(&p).unwrap();
        assert!(!source.nas);
        assert!(!source.enabled());
        assert!(source.select(None, true, false).is_err());
        source.select(Some(true), true, false).unwrap();
        let key = "b".repeat(64);
        source.edit("https://nas.local:15173/", &key, None).unwrap();
        source.nas = true;
        assert!(!source.public().to_string().contains(&key));
        assert!(source.edit("https://elsewhere.local", "", None).is_err());
        assert_eq!(source.address, "https://nas.local:15173");
        let json = serde_json::to_string(&source).unwrap();
        private_text(&p, &json).unwrap();
        assert!(Source::load(&p).unwrap().nas);
        assert_eq!(Source::load(&p).unwrap().key, key);
    }
}
