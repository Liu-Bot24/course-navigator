//! Embeddable local service. Each instance owns its state, scheduler and listener.
#[cfg(any(feature = "nas", feature = "picker"))]
mod acquire;
mod ai;
#[cfg(any(feature = "nas", feature = "picker"))]
mod assist;
mod auth;
#[cfg(any(desktop_panel, all(feature = "picker", test)))]
mod desktop_transcript;
pub mod extractor;
mod files;
mod local;
mod media;
#[cfg(feature = "nas")]
pub mod nas;
mod network;
mod online;
mod processes;
#[cfg(feature = "picker")]
pub mod relay;
mod whisper;
mod ytdlp;
pub use processes::{platform_tool_dir, tool};
mod sources;
pub use local::EXTENSIONS;
mod guard;
pub mod jobs;
use axum::{
    body::Bytes,
    extract::{DefaultBodyLimit, MatchedPath, Path, State},
    http::{HeaderMap, Method, StatusCode, Uri},
    middleware,
    response::{IntoResponse, Response},
    routing::{post, put},
    Json, Router,
};
use jobs::Jobs;
use navigator_core::{
    bad, cookies, courses,
    library::{private_text, Library},
    missing,
    settings::{Environment, NativeSettingsEdit, Settings},
    string, Error, Result,
};
use serde_json::{json, Value as V};
use std::{
    future::Future,
    path::PathBuf,
    sync::{Arc, Mutex},
};
use tokio::net::TcpListener;

pub type Probe = fn(&std::path::Path, &Environment) -> Option<f64>;

pub struct Config {
    pub workspace: PathBuf,
    pub data: PathBuf,
    pub env: Option<PathBuf>,
    pub dist: Option<PathBuf>,
    pub web_host: String,
    pub web_port: u16,
    pub probe: Option<Probe>,
}
#[derive(Clone)]
pub struct Service {
    lib: Arc<Mutex<Library>>,
    settings: Arc<Mutex<Settings>>,
    pub jobs: Jobs,
    learning: ai::Learning,
    sources: sources::Sources,
    imports: Arc<tokio::sync::Mutex<()>>,
    stop: tokio_util::sync::CancellationToken,
    dist: Option<PathBuf>,
    guard: guard::Guard,
    nas_media: Option<PathBuf>,
    #[cfg(feature = "nas")]
    access: Option<nas::Access>,
    #[cfg(feature = "nas")]
    transcriptions: assist::queue::Queue,
    #[cfg(feature = "nas")]
    acquisitions: acquire::hub::Hub,
}
// FastAPI does not automatically serve GET handlers for HEAD.
fn get<H, T>(handler: H) -> axum::routing::MethodRouter<Service>
where
    H: axum::handler::Handler<T, Service>,
    T: 'static,
{
    axum::routing::get(handler).head(|| async {
        let mut r = failure(Error(405, json!("Method Not Allowed")));
        r.headers_mut()
            .insert("allow", axum::http::HeaderValue::from_static("GET"));
        r
    })
}
impl Service {
    pub fn open(c: Config) -> Result<Self> {
        Self::open_storage(c, None)
    }
    #[cfg(feature = "nas")]
    pub fn open_center(c: Config, share: PathBuf, media: PathBuf) -> Result<Self> {
        Self::open_storage(c, Some((share, media)))
    }
    fn open_storage(c: Config, center: Option<(PathBuf, PathBuf)>) -> Result<Self> {
        #[cfg(feature = "nas")]
        let access = if center.is_some() {
            Some(nas::Access::load(&c.data, &c.web_host, c.web_port)?)
        } else {
            None
        };
        let settings = Settings::load(
            c.env,
            c.data.clone(),
            Some(c.workspace.clone()),
            &Default::default(),
        )?;
        let environment = settings.environment();
        let probe = |path: &std::path::Path| c.probe.and_then(|probe| probe(path, &environment));
        let mut lib = if let Some((share, media)) = center {
            Library::open_center(&c.workspace, &c.data, &share, &media)?
        } else {
            Library::open_with_probe(&c.workspace, &c.data, Some(&probe))?
        };
        lib.artifacts = settings.artifacts.clone();
        Ok(Self {
            nas_media: lib.media_root().map(std::path::Path::to_owned),
            #[cfg(feature = "nas")]
            access,
            #[cfg(feature = "nas")]
            transcriptions: Default::default(),
            #[cfg(feature = "nas")]
            acquisitions: Default::default(),
            lib: Arc::new(Mutex::new(lib)),
            settings: Arc::new(Mutex::new(settings)),
            jobs: Jobs::default(),
            learning: Default::default(),
            sources: Default::default(),
            imports: Default::default(),
            stop: Default::default(),
            dist: c
                .dist
                .and_then(|p| p.canonicalize().ok())
                .filter(|p| p.join("index.html").is_file()),
            guard: guard::Guard::new(&c.web_host, c.web_port),
        })
    }
    fn environment(&self) -> Environment {
        self.settings.lock().unwrap().environment()
    }

    /// Serialize native edits with HTTP writes. Never send credentials to a
    /// process just because it answers on a previously configured port.
    pub fn edit_settings<T>(
        &self,
        section: NativeSettingsEdit,
        edit: impl FnOnce() -> std::result::Result<T, String>,
    ) -> std::result::Result<T, String> {
        let mut settings = self.settings.lock().map_err(|_| "服务设置不可用")?;
        let result = edit()?;
        settings
            .reload(section)
            .map_err(|_| "无法重新加载服务设置")?;
        Ok(result)
    }

    pub fn cleanup_cache(&self) -> std::result::Result<(), String> {
        self.settings
            .lock()
            .map_err(|_| "服务设置不可用")?
            .cleanup();
        Ok(())
    }

    pub fn router(&self) -> Router {
        let writes = Router::new()
            .route("/api/items/{id}/playback-source", post(write))
            .route("/api/items/{id}/download-jobs", post(write))
            .route("/api/items/{id}/download", post(write))
            .route("/api/extract-jobs", post(write))
            .route("/api/extract", post(write))
            .route("/api/preview", post(write))
            .route("/api/items/{id}/workspace-video-picker", post(write))
            .route("/api/items/{id}/video-source-picker", post(write))
            .route("/api/items/{id}/video-source", post(write))
            .route("/api/local-video-file-picker", post(write))
            .route("/api/local-video-paths", post(write))
            .route("/api/local-videos", post(local::upload))
            .route("/api/import", post(write))
            .route("/api/cookies/text", post(write))
            .route(
                "/api/items/{id}",
                get(item).patch(write).delete(delete_item),
            )
            .route("/api/items/{id}/transcript", put(write))
            .route("/api/library-state", get(read).put(write))
            .route("/api/settings/model", get(read).put(write))
            .route("/api/settings/asr-search", get(read).put(write))
            .route("/api/settings/online-asr", get(read).put(write))
            .route("/api/settings/asr-cache", get(read).put(write))
            .route("/api/items/{id}/asr-correction-jobs", post(write))
            .route("/api/items/{id}/study", post(write))
            .route("/api/items/{id}/study-jobs", post(write))
            .route("/api/items/{id}/translation-jobs", post(write))
            .route("/api/settings/models", post(write))
            // FastAPI has no size ceiling on these JSON requests (including full share packages).
            .layer(DefaultBodyLimit::disable());
        let routes = Router::new()
            .merge(writes)
            .route(
                "/api/runtime",
                get(|State(s): State<Service>| async move {
                    Json(json!({"source":if s.nas_media.is_some(){"nas"}else{"local"},"version":1}))
                }),
            )
            .route("/api/nas/media", get(local::browse))
            .route(
                "/api/items/{id}/upload-video",
                post(local::upload_binding).layer(DefaultBodyLimit::disable()),
            )
            .route(
                "/api/health",
                get(|| async { Json(json!({"ok":true,"name":"Course Navigator"})) }),
            )
            .route("/api/items", get(read))
            .route("/api/library-summary", get(read))
            .route(
                "/api/agent-jobs",
                get(|State(s): State<Service>| async move {
                    ([("cache-control", "no-store")], Json(s.jobs.agent_jobs()))
                }),
            )
            .route("/api/library-errors", get(read))
            .route("/api/library-errors/{id}", get(file))
            .route("/api/items/{id}/video", get(file))
            .route(
                "/api/items/{id}/local-video",
                axum::routing::delete(delete_item),
            )
            .route("/api/jobs/{id}", get(job))
            .route("/api/jobs/{id}/cancel", post(job))
            .route("/api/settings/asr-cache/cleanup", post(read))
            .route(
                "/api/asr-correction-jobs/{id}/result",
                get(correction_result),
            );
        #[cfg(feature = "nas")]
        let routes = if self.access.is_some() {
            routes
                .route("/api/nas/agent", post(nas::agent))
                .merge(assist::queue::routes())
                .merge(acquire::hub::routes())
        } else {
            routes
        };
        let api = routes
            .method_not_allowed_fallback(|| async {
                failure(Error(405, json!("Method Not Allowed")))
            })
            .fallback(web)
            .with_state(self.clone());
        // Run the guard outside method matching. Otherwise Axum appends an
        // Allow header even to CORS responses handled before routing.
        let router = Router::new()
            .fallback_service(api)
            .layer(middleware::from_fn_with_state(
                self.guard.clone(),
                guard::guard,
            ));
        #[cfg(feature = "nas")]
        if let Some(access) = self.access.clone() {
            return router.layer(middleware::from_fn_with_state(access, nas::authorize));
        }
        router
    }
    pub async fn serve(
        &self,
        listener: TcpListener,
        stop: impl Future<Output = ()> + Send + 'static,
    ) -> std::io::Result<()> {
        if self.nas_media.is_some() {
            return Err(std::io::Error::other("NAS requires HTTPS"));
        }
        self.serve_listener(listener, stop).await
    }
    #[cfg(feature = "nas")]
    pub async fn serve_https(
        &self,
        listener: nas::Https,
        stop: impl Future<Output = ()> + Send + 'static,
    ) -> std::io::Result<()> {
        if self.access.is_none() {
            return Err(std::io::Error::other("NAS authentication required"));
        }
        self.serve_listener(listener, stop).await
    }
    async fn serve_listener<L: axum::serve::Listener<Addr: std::fmt::Debug>>(
        &self,
        listener: L,
        stop: impl Future<Output = ()> + Send + 'static,
    ) -> std::io::Result<()> {
        let jobs = self.jobs.clone();
        let shutdown = self.stop.clone();
        let r = axum::serve(listener, self.router().into_make_service())
            .with_graceful_shutdown(async move {
                stop.await;
                shutdown.cancel();
                jobs.shutdown().await;
            })
            .await;
        self.jobs.shutdown().await;
        r
    }
}
fn header<'a>(h: &'a HeaderMap, key: &str) -> &'a str {
    h.get(key).and_then(|v| v.to_str().ok()).unwrap_or("")
}
fn failure(e: Error) -> Response {
    (
        StatusCode::from_u16(e.0).unwrap(),
        Json(json!({"detail":e.1})),
    )
        .into_response()
}
async fn blocking<T: Send + 'static>(f: impl FnOnce() -> Result<T> + Send + 'static) -> Result<T> {
    tokio::task::spawn_blocking(f)
        .await
        .unwrap_or_else(|_| Err(Error(500, json!("Internal Server Error"))))
}
async fn reply(f: impl FnOnce() -> Result<V> + Send + 'static) -> Response {
    blocking(move || f().map(|v| Json(v).into_response()))
        .await
        .unwrap_or_else(failure)
}
async fn correction_result(State(s): State<Service>, Path(key): Path<String>) -> Response {
    s.jobs
        .result(&key)
        .map(|v| Json(v).into_response())
        .unwrap_or_else(failure)
}
async fn job(State(s): State<Service>, Path(key): Path<String>, method: Method) -> Response {
    let result = if method == Method::GET {
        s.jobs.get(&key)
    } else {
        s.jobs.cancel(&key)
    };
    result
        .map(|p| Json(p).into_response())
        .unwrap_or_else(failure)
}
async fn read(State(s): State<Service>, path: MatchedPath) -> Response {
    if path.as_str() == "/api/items" {
        return blocking(move || {
            let mut lib = s.lib.lock().unwrap();
            let drafts = s.learning.overlays(&mut lib);
            lib.items_with(|id| drafts.get(id).cloned())
        })
        .await
        .map(|body| ([("content-type", "application/json")], body).into_response())
        .unwrap_or_else(failure);
    }
    reply(move || {
        let part = path.as_str().rsplit('/').next().unwrap();
        match part {
            "model" | "asr-search" | "online-asr" | "asr-cache" => {
                Ok(s.settings.lock().unwrap().public(part))
            }
            "cleanup" => Ok(s.settings.lock().unwrap().cleanup()),
            "library-errors" => Ok(json!(s.lib.lock().unwrap().errors)),
            "library-state" => s.lib.lock().unwrap().state(),
            _ => {
                let mut lib = s.lib.lock().unwrap();
                let mut result = lib.summaries()?;
                let drafts = s.learning.overlays(&mut lib);
                for row in result.as_array_mut().unwrap() {
                    if let Some(v) = drafts.get(string(&row["id"])) {
                        row["translated_title"] = v["study"]["translated_title"].clone();
                    }
                }
                Ok(result)
            }
        }
    })
    .await
}
async fn item(State(s): State<Service>, Path(key): Path<String>) -> Response {
    reply(move || {
        let mut lib = s.lib.lock().unwrap();
        let v = lib.get(&key)?;
        Ok(courses::response(
            &s.learning.overlay(&v).unwrap_or_else(|| (*v).clone()),
            &lib.root,
        ))
    })
    .await
}
fn expected_revision(h: &HeaderMap) -> Option<String> {
    h.get("if-match")
        .and_then(|v| v.to_str().ok())
        .map(|s| s.trim_matches('"').to_owned())
}
async fn delete_item(
    State(s): State<Service>,
    Path(key): Path<String>,
    route: MatchedPath,
    headers: HeaderMap,
) -> Response {
    let revision = expected_revision(&headers);
    if route.as_str().ends_with("/local-video") {
        let snapshot = s.lib.lock().unwrap().get(&key);
        return reply(move || {
            let v = snapshot?;
            Library::ensure_current(&v, revision.as_deref())?;
            let mut lib = s.lib.lock().unwrap();
            let next = lib.detach(&v)?;
            Ok(courses::response(&next, &lib.root))
        })
        .await;
    }
    reply(move || {
        let mut lib = s.lib.lock().unwrap();
        let old = lib.delete_if(&key, revision.as_deref())?;
        s.sources.invalidate(&old);
        s.jobs.invalidate(
            &key,
            string(&old["instance_id"]),
            string(&old["source_url"]),
        );
        Ok(json!({"deleted":true}))
    })
    .await
}
async fn file(
    State(s): State<Service>,
    Path(key): Path<String>,
    route: MatchedPath,
    h: HeaderMap,
) -> Response {
    let download = route.as_str().starts_with("/api/library-errors");
    let name = download.then(|| key.clone());
    let path = blocking(move || {
        let mut lib = s.lib.lock().unwrap();
        if download {
            if lib.media_root().is_some() {
                return Err(missing("Invalid center revision"));
            }
            let p = lib.root.join("items").join(&key);
            if !lib.errors.contains_key(&key) || p.is_symlink() {
                return Err(missing("Unreadable course record not found"));
            }
            return Ok(p);
        }
        let v = lib
            .get(&key)
            .map_err(|_| missing("Local video not found"))?;
        courses::video_path(&v, &lib.root).ok_or_else(|| {
            missing(
                if courses::external(&v) && v["local_video_path"].is_string() {
                    "Linked video file is unavailable"
                } else {
                    "Local video not found"
                },
            )
        })
    })
    .await;
    match path {
        Ok(p) => files::serve(&p, &h, name.as_deref())
            .await
            .unwrap_or_else(failure),
        Err(e) => failure(e),
    }
}
async fn web(State(s): State<Service>, method: Method, uri: Uri, h: HeaderMap) -> Response {
    let err = || failure(missing("Not Found"));
    let Some(root) = s.dist else { return err() };
    let decoded = percent_encoding::percent_decode_str(uri.path()).decode_utf8_lossy();
    if !matches!(method, Method::GET | Method::HEAD)
        || decoded.starts_with("/api/")
        || decoded == "/api"
        || decoded.contains(['\\', ':', '\0'])
        || decoded.split('/').any(|c| c == "..")
    {
        return err();
    }
    let mut p = root.join(decoded.trim_start_matches('/'));
    if p.is_dir() {
        p = p.join("index.html")
    }
    if !p.exists() && p.extension().is_none() {
        p = root.join("index.html")
    }
    if !p.is_file() || !p.canonicalize().is_ok_and(|path| path.starts_with(&root)) {
        return err();
    }
    if s.nas_media.is_some() && p == root.join("index.html") {
        let Ok(text) = tokio::fs::read_to_string(p).await else {
            return err();
        };
        return axum::response::Html(text.replacen("<html ", r#"<html data-library="nas" "#, 1))
            .into_response();
    }
    files::serve(&p, &h, None).await.unwrap_or_else(failure)
}
fn decode(bytes: &Bytes, headers: &HeaderMap) -> Result<V> {
    let content = header(headers, "content-type")
        .split(';')
        .next()
        .unwrap()
        .trim();
    if !content.is_empty() && content != "application/json" && !content.ends_with("+json") {
        return Ok(json!(String::from_utf8_lossy(bytes)));
    }
    if bytes.is_empty() {
        return Ok(V::Null);
    }
    serde_json::from_slice(bytes).map_err(|e| {
        let text = String::from_utf8_lossy(bytes);
        let (msg, pos) = navigator_core::library::json_error(&text, &e);
        let detail = json!([{
            "type":"json_invalid","loc":["body",pos],"msg":"JSON decode error",
            "input":{},"ctx":{"error":msg}
        }]);
        Error(422, detail)
    })
}
async fn write(
    State(s): State<Service>,
    route: MatchedPath,
    Path(params): Path<std::collections::HashMap<String, String>>,
    headers: HeaderMap,
    uri: Uri,
    body: Bytes,
) -> Response {
    let revision = expected_revision(&headers);
    let kind = route.as_str().rsplit('/').next().unwrap().to_owned();
    let model = match kind.as_str() {
        "asr-correction-jobs" => "AsrCorrectionRequest",
        "study" | "study-jobs" | "translation-jobs" => "StudyRequest",
        "local-video-paths" => "LocalVideoPathImportRequest",
        "local-video-file-picker" => "LocalVideoFilePickerRequest",
        "video-source" => "VideoSourceBindingRequest",
        "video-source-picker" | "workspace-video-picker" => {
            return local::bind(&s, &params["id"], &kind, V::Null, None)
                .await
                .map(|v| Json(v).into_response())
                .unwrap_or_else(failure)
        }
        "extract" | "extract-jobs" | "preview" => "ExtractRequest",
        "download" | "download-jobs" => "DownloadRequest",
        "playback-source" => {
            let force = uri
                .query()
                .unwrap_or("")
                .split('&')
                .filter_map(|p| p.strip_prefix("force="))
                .next_back()
                .unwrap_or("false");
            let value = match force.to_ascii_lowercase().as_str() {
                "true" | "1" | "on" | "t" | "y" | "yes" => true,
                "false" | "0" | "off" | "f" | "n" | "no" => false,
                _ => {
                    return failure(Error(
                        422,
                        json!([{"type":"bool_parsing","loc":["query","force"],"msg":"Input should be a valid boolean, unable to interpret input","input":force}]),
                    ))
                }
            };
            return media::playback(s, &params["id"], value)
                .await
                .map(|v| Json(v).into_response())
                .unwrap_or_else(failure);
        }
        "text" => "CookieTextRequest",
        "import" => "CourseSharePackage",
        "{id}" => "CourseItemUpdate",
        "transcript" => "TranscriptUpdateRequest",
        "library-state" => "LibraryState",
        "model" => "ModelSettingsUpdate",
        "models" => "ModelListRequest",
        "asr-search" => "AsrSearchSettingsUpdate",
        "online-asr" => "OnlineAsrSettingsUpdate",
        "asr-cache" => "AsrCacheSettingsUpdate",
        _ => unreachable!(),
    };
    #[cfg(desktop_panel)]
    let can_read_panel =
        model == "ExtractRequest" && s.nas_media.is_none() && s.guard.local_ui(&headers);
    let lib = s.lib.clone();
    let parsed = blocking(move || {
        let mut raw = decode(&body, &headers)?;
        if raw.is_null() && matches!(model, "StudyRequest" | "AsrCorrectionRequest") {
            raw = json!({})
        }
        if raw.is_null() {
            return Err(Error(
                422,
                json!([{"type":"missing","loc":["body"],"msg":"Field required","input":null}]),
            ));
        }
        let lib = lib.lock().unwrap();
        let mut req = lib.models.validate(model, &raw)?;
        #[cfg(desktop_panel)]
        if model == "ExtractRequest" {
            // Internal capability, never taken from request JSON.
            req["_read_panel"] = json!(can_read_panel);
        }
        if lib.media_root().is_some() && matches!(model, "ExtractRequest" | "DownloadRequest") {
            if req["mode"] == "browser" {
                #[cfg(feature = "nas")]
                acquire::hub::attach(&mut req, &headers)?;
                #[cfg(not(feature = "nas"))]
                return Err(bad("请通过本机客户端打开 NAS 课程库。"));
            }
            if req["mode"] == "cookies" {
                req["cookies_path"] = json!(lib.data.join("cookies/manual.cookies.txt"));
            } else {
                req["cookies_path"] = V::Null
            }
            #[cfg(feature = "nas")]
            if model == "ExtractRequest" {
                // Only a native relay can pin a job to its own connection.
                let desktop = header(&headers, assist::DESKTOP);
                req["_desktop"] = if header(&headers, "authorization").starts_with("Bearer ")
                    && desktop.len() == 32
                    && desktop.bytes().all(|b| b.is_ascii_hexdigit())
                {
                    json!(desktop)
                } else {
                    V::Null
                };
            }
        }
        Ok((raw, req))
    })
    .await;
    let (raw, req) = match parsed {
        Ok(pair) => pair,
        Err(e) => return failure(e),
    };
    if matches!(model, "StudyRequest" | "AsrCorrectionRequest") {
        return ai::handle(s, &params["id"], &kind, req)
            .await
            .map(|v| Json(v).into_response())
            .unwrap_or_else(|e| {
                if kind == "study" && matches!(e.0, 500 | 503) {
                    (StatusCode::INTERNAL_SERVER_ERROR, "Internal Server Error").into_response()
                } else {
                    failure(e)
                }
            });
    }
    if matches!(model, "ExtractRequest" | "DownloadRequest") {
        return media::handle(s, &kind, params.get("id").map_or("", String::as_str), req)
            .await
            .map(|v| Json(v).into_response())
            .unwrap_or_else(failure);
    }
    if kind.starts_with("local-video-") || kind == "video-source" {
        let result = if kind == "video-source" {
            local::bind(&s, &params["id"], &kind, req, revision.as_deref()).await
        } else {
            local::import(&s, req).await
        };
        return result
            .map(|v| Json(v).into_response())
            .unwrap_or_else(failure);
    }
    let _import = if kind == "import" {
        Some(s.imports.clone().lock_owned().await)
    } else {
        None
    };
    if kind == "models" {
        let args = s.settings.lock().unwrap().model_request(&req);
        return match args {
            Err(e) => failure(e),
            Ok((provider, url, key)) => fetch_models(provider, url, key, &s.environment())
                .await
                .unwrap_or_else(failure),
        };
    }
    reply(move || match kind.as_str() {
        "text" => {
            let normalized = cookies::normalize(string(&req["text"]))?;
            let path = s
                .lib
                .lock()
                .unwrap()
                .data
                .join("cookies/manual.cookies.txt");
            private_text(&path, &normalized).map_err(|_| bad("无法保存 Cookie 文件"))?;
            Ok(json!({"path":path}))
        }
        "import" => s.lib.lock().unwrap().import(&req),
        "library-state" => s.lib.lock().unwrap().save_state_if(req, raw.get("_base")),
        "{id}" | "transcript" => {
            let item = s.lib.lock().unwrap().get(&params["id"])?;
            Library::ensure_current(&item, revision.as_deref())?;
            let updates = if kind == "transcript" {
                courses::edit_transcript(&item, &req, &raw)?
            } else {
                courses::edit(&item, &req, &raw)?
            };
            let mut lib = s.lib.lock().unwrap();
            let next = lib.update(&item, updates, None)?;
            Ok(courses::response(&next, &lib.root))
        }
        _ => s.settings.lock().unwrap().update(&kind, req, &raw),
    })
    .await
}
async fn fetch_models(
    provider: String,
    url: String,
    key: String,
    environment: &Environment,
) -> Result<Response> {
    let v = ai::transport::models(provider, url, key, environment).await?;
    let mut names = vec![];
    for row in v["data"]
        .as_array()
        .filter(|a| !a.is_empty())
        .or_else(|| v["models"].as_array())
        .into_iter()
        .flatten()
    {
        let name = if let Some(name) = row.as_str() {
            name
        } else {
            let id = string(&row["id"]);
            let name = if id.is_empty() {
                string(&row["name"])
            } else {
                id
            }
            .trim();
            if name.is_empty() {
                continue;
            }
            name
        };
        if !names.contains(&name) {
            names.push(name)
        }
    }
    names.sort_by_cached_key(|n| n.to_lowercase());
    Ok(Json(json!({"models":names})).into_response())
}

#[cfg(test)]
mod tool_tests;

/// The host dispatches this helper before single-instance handling.
#[cfg(feature = "picker")]
pub fn video_picker(mode: &str) {
    let dialog = rfd::FileDialog::new()
        .set_title("选择要导入的课程视频")
        .add_filter("Video files", EXTENSIONS)
        .add_filter("All files", &["*"]);
    let paths = if mode == "multiple" {
        dialog.pick_files().unwrap_or_default()
    } else {
        dialog.pick_file().into_iter().collect()
    };
    println!("{}", serde_json::json!(paths));
}

pub fn probe_duration(path: &std::path::Path, environment: &Environment) -> Option<f64> {
    use std::{
        process::{Command, Stdio},
        time::{Duration, Instant},
    };
    let mut cmd = Command::new(processes::tool_in("ffprobe", environment)?);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x08000000);
    }
    let mut proc = cmd
        .envs(environment.child_vars())
        .args([
            "-v",
            "error",
            "-protocol_whitelist",
            "file",
            "-show_entries",
            "format=duration",
            "-of",
            "default=noprint_wrappers=1:nokey=1",
        ])
        .arg(path)
        .stdin(Stdio::null())
        .stderr(Stdio::null())
        .stdout(Stdio::piped())
        .spawn()
        .ok()?;
    let deadline = Instant::now() + Duration::from_secs(60);
    loop {
        match proc.try_wait() {
            Ok(Some(status)) if status.success() => break,
            Ok(Some(_)) => return None,
            Ok(None) if Instant::now() < deadline => std::thread::sleep(Duration::from_millis(10)),
            _ => {
                let _ = proc.kill();
                let _ = proc.wait();
                return None;
            }
        }
    }
    let result = proc.wait_with_output().ok()?;
    std::str::from_utf8(&result.stdout)
        .ok()?
        .trim()
        .parse::<f64>()
        .ok()
        .filter(|d| d.is_finite() && *d > 0.)
}
