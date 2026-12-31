//! Agent access belongs to the native launcher, not to the public Web UI.
//! A registered MCP process needs no browser, API profile or background helper.
mod cli;
mod ipc;
mod pairing;
mod protocol;
#[cfg(test)]
mod tests;
pub use cli::command;

use crate::{config, runtime, source};
use navigator_core::string;
use serde_json::{json, Value as V};
use std::{
    path::{Path, PathBuf},
    sync::{Arc, Mutex},
};
use tauri::{AppHandle, Emitter, Manager};
use tokio::sync::{RwLock, Semaphore};

fn directory() -> PathBuf {
    config::application_support_dir().join("agent-access")
}

pub(crate) struct Hub {
    dir: PathBuf,
    registry: Mutex<Result<pairing::Registry, String>>,
    listener: tokio::sync::Mutex<bool>,
    // A revocation is serialized with admitted submissions, including a start
    // that may be in flight to the NAS.
    gate: RwLock<()>,
}
impl Default for Hub {
    fn default() -> Self {
        Self::new(directory())
    }
}
impl Hub {
    fn new(dir: PathBuf) -> Self {
        Self {
            registry: Mutex::new(pairing::Registry::load(&dir)),
            dir,
            listener: Default::default(),
            gate: Default::default(),
        }
    }
    fn edit<T>(
        &self,
        change: impl FnOnce(&mut pairing::Registry) -> Result<T, String>,
    ) -> Result<T, String> {
        let mut registry = self.registry.lock().unwrap();
        change(registry.as_mut().map_err(|e| e.clone())?)
    }
    async fn start(&self, app: AppHandle) -> Result<(), String> {
        let mut active = self.listener.lock().await;
        if *active {
            return Ok(());
        }
        let (listener, ep) = ipc::bind(&self.dir).await?;
        *active = true;
        tauri::async_runtime::spawn(async move {
            let capacity = Arc::new(Semaphore::new(16));
            while let Ok((stream, _)) = listener.accept().await {
                let Ok(permit) = capacity.clone().try_acquire_owned() else {
                    continue;
                };
                let app = app.clone();
                let ep = ep.clone();
                tokio::spawn(async move {
                    let _permit = permit;
                    let _ = ipc::serve(stream, ep, |request| async move {
                        let hub = app.state::<Hub>();
                        if request["op"] == "pair" {
                            let result = hub.apply(&request)?;
                            let _ = app.emit("agent-requested", ());
                            return Ok(result);
                        }
                        hub.run(&request, || Destination::selected(&app)).await
                    })
                    .await;
                });
            }
            *app.state::<Hub>().listener.lock().await = false;
        });
        Ok(())
    }
    fn apply(&self, request: &V) -> Result<V, String> {
        self.edit(|r| r.apply(string(&request["invitation"]), string(&request["name"])))
    }
    async fn run<F, Fut>(&self, request: &V, selected: F) -> Result<V, String>
    where
        F: FnOnce() -> Fut,
        Fut: std::future::Future<Output = Result<Destination, String>>,
    {
        let _guard = self.gate.read().await;
        let profile = string(&request["profile"]);
        let key = string(&request["credential"]);
        let name = string(&request["tool"]);
        if request["op"] != "tool" {
            return Err("无效请求。".into());
        }
        protocol::validate(name, &request["args"])?;
        if name == "course_connection" {
            let mut status = self.edit(|r| r.status(profile, key))?;
            if status["status"] == "approved" {
                status["ready"] = json!(false);
                match selected().await {
                    Ok(d) => {
                        status["library"] = json!(d.name());
                        match d.invoke(profile, false, "_ready", json!({})).await {
                            Ok(v) => status["ready"] = json!(v["ready"] == true),
                            Err(e) => status["message"] = json!(e),
                        }
                    }
                    Err(e) => status["message"] = json!(e),
                }
            }
            return Ok(status);
        }
        let grant = self.edit(|r| r.access(profile, key))?;
        let target = selected().await?;
        let mut out = target
            .invoke(profile, grant.replace, name, request["args"].clone())
            .await?;
        out["library"] = json!(target.name());
        Ok(out)
    }
}

enum Destination {
    Local(navigator_server::Service),
    Nas(navigator_server::relay::Connection),
}
impl Destination {
    async fn selected(app: &AppHandle) -> Result<Self, String> {
        if let Some(connection) = source::agent_connection(&app.state::<source::Active>()).await? {
            return Ok(Self::Nas(connection));
        }
        app.state::<runtime::ServiceState>()
            .service()
            .map(Self::Local)
            .ok_or_else(|| "请先在课程导航启动器启动本机课程库。".into())
    }
    fn name(&self) -> &'static str {
        match self {
            Self::Local(_) => "local",
            Self::Nas(_) => "nas",
        }
    }
    async fn invoke(&self, owner: &str, replace: bool, name: &str, args: V) -> Result<V, String> {
        match self {
            Self::Nas(c) => c.agent_tool(owner, replace, name, args).await,
            Self::Local(s) => s
                .agent_tool(owner, replace, name, args)
                .await
                .map_err(|e| e.1.as_str().unwrap_or("无法完成课程操作。").to_string()),
        }
    }
}

pub(crate) fn restore(app: AppHandle) {
    tauri::async_runtime::spawn(async move {
        let hub = app.state::<Hub>();
        if hub.edit(|r| Ok(r.needed())).unwrap_or(false) {
            let _ = hub.start(app.clone()).await;
        }
    });
}

#[tauri::command]
pub(crate) async fn agent_panel(app: AppHandle) -> Result<V, String> {
    let hub = app.state::<Hub>();
    if hub.edit(|r| Ok(r.needed()))? {
        hub.start(app.clone()).await?
    }
    hub.edit(|r| Ok(r.panel()))
}
#[tauri::command]
pub(crate) async fn agent_invite(app: AppHandle) -> Result<String, String> {
    let hub = app.state::<Hub>();
    hub.start(app.clone()).await?;
    let exe = std::env::current_exe().map_err(|_| "无法定位课程导航。")?;
    let nonce = hub.edit(|r| r.invite())?;
    cli::prompt(&exe, &nonce)
}
#[tauri::command]
pub(crate) fn agent_decide(
    app: AppHandle,
    profile: String,
    approve: bool,
    replace: bool,
) -> Result<(), String> {
    let hub = app.state::<Hub>();
    hub.edit(|r| r.decide(&hub.dir, &profile, approve, replace))
}
#[tauri::command]
pub(crate) async fn agent_revoke(app: AppHandle, profile: String) -> Result<(), String> {
    let hub = app.state::<Hub>();
    {
        let _guard = hub.gate.write().await;
        hub.edit(|r| r.revoke(&hub.dir, &profile))?;
    }
    // Credential checks fail immediately, including for already-open stdio
    // sessions. Cancel waiting work when the selected service is reachable.
    if let Ok(target) = Destination::selected(&app).await {
        let _ = target.invoke(&profile, false, "_revoke", json!({})).await;
    }
    Ok(())
}
