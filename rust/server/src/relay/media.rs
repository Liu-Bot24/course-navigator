//! A one-shot worker owned by the launcher's loopback relay. This side chooses
//! the site, URL, browser and ordered operations *before* contacting the NAS.
use super::Connection;
use crate::{
    acquire::*,
    assist::DESKTOP,
    auth,
    extractor::Pin,
    header,
    ytdlp::{Extractor, Run},
};
use axum::{
    body::{to_bytes, Body},
    http::{request::Parts, StatusCode},
};
use navigator_core::{models::Models, string, subtitles};
use reqwest::{RequestBuilder, Url};
use serde_json::{json, Value};
use std::{
    path::{Path, PathBuf},
    sync::{
        atomic::{AtomicU8, Ordering},
        Arc,
    },
    time::{Duration, Instant},
};
use tokio::time::sleep;
use tokio_util::{io::ReaderStream, sync::CancellationToken};

const INVALID: &str = "请从课程导航客户端打开 NAS 课程库，再选择本机浏览器。";
const UNSUPPORTED: &str = "本机浏览器支持 YouTube 和哔哩哔哩视频链接，其他来源请选择公开访问。";
type Outcome<T> = Result<T, &'static str>;

fn media_url(raw: &str) -> Option<String> {
    let url = Url::parse(raw).ok()?;
    if !matches!(url.scheme(), "https" | "http")
        || !url.username().is_empty()
        || url.password().is_some()
        || url.port().is_some()
    {
        return None;
    }
    let path: Vec<_> = url.path().trim_matches('/').split('/').collect();
    match url.host_str()? {
        "www.bilibili.com" | "bilibili.com" | "m.bilibili.com" => {
            let ["video", video] = path.as_slice() else {
                return None;
            };
            let bv = video
                .strip_prefix("BV")
                .is_some_and(|s| s.len() == 10 && s.bytes().all(|b| b.is_ascii_alphanumeric()));
            let av = video.strip_prefix("av").is_some_and(|s| {
                !s.is_empty() && s.len() <= 20 && s.bytes().all(|b| b.is_ascii_digit())
            });
            if !bv && !av {
                return None;
            }
            let mut clean = format!("https://www.bilibili.com/video/{video}");
            if let Some((_, n)) = url.query_pairs().find(|(k, _)| k == "p") {
                let page = n.parse::<u32>().ok().filter(|p| *p > 0)?;
                clean.push_str(&format!("?p={page}"));
            }
            Some(clean)
        }
        _ => crate::sources::youtube_id(&url)
            .map(|id| format!("https://www.youtube.com/watch?v={id}")),
    }
}

#[derive(Clone, Copy, PartialEq)]
enum Purpose {
    Preview,
    Extract,
    Video,
}
impl Purpose {
    fn parse(path: &str) -> Option<Self> {
        match path.split('/').collect::<Vec<_>>().as_slice() {
            ["", "api", "preview"] => Some(Self::Preview),
            ["", "api", "extract" | "extract-jobs"] => Some(Self::Extract),
            ["", "api", "items", key, "download" | "download-jobs"]
                if !key.is_empty() && !matches!(*key, "." | "..") =>
            {
                Some(Self::Video)
            }
            _ => None,
        }
    }
}
pub(super) struct Task {
    pub(super) key: String,
    purpose: Purpose,
    request: Value,
}
impl Task {
    pub(super) async fn from_request(
        parts: &Parts,
        host: &str,
        body: Body,
    ) -> Outcome<(Self, Vec<u8>)> {
        let h = &parts.headers;
        if parts.method != "POST"
            || parts.uri.query().is_some()
            || header(h, "origin") != format!("http://{host}")
            || header(h, "x-cn-local-media") != "1"
            || header(h, "content-type").split(';').next() != Some("application/json")
        {
            return Err(INVALID);
        }
        let purpose = Purpose::parse(parts.uri.path()).ok_or(INVALID)?;
        let raw = to_bytes(body, 32768).await.map_err(|_| INVALID)?;
        let raw: Value = serde_json::from_slice(&raw).map_err(|_| INVALID)?;
        let schema = if purpose == Purpose::Video {
            "DownloadRequest"
        } else {
            "ExtractRequest"
        };
        let mut req = Models::default()
            .validate(schema, &raw)
            .map_err(|_| INVALID)?;
        if req["mode"] != "browser" || !req["cookies_path"].is_null() {
            return Err(INVALID);
        }
        let url = media_url(string(&req["url"])).ok_or(UNSUPPORTED)?;
        let browser = string(&req["browser"]);
        if !(matches!(
            browser,
            "chrome" | "edge" | "firefox" | "brave" | "chromium" | "vivaldi" | "opera"
        ) || (cfg!(target_os = "macos") && browser == "safari"))
        {
            return Err("请选择本机已安装并登录的浏览器。");
        }
        let language = string(&req["language"]);
        if !matches!(language, "" | "auto") && subtitles::language(language).is_none() {
            return Err(INVALID);
        }
        let request = json!({"url":url,"mode":"browser","browser":browser,"_on_desktop":true,
            "_read_panel":purpose != Purpose::Video,
            "language":language,"subtitle_source":req["subtitle_source"]});
        // Forward only normal course inputs. The browser choice stays on this device.
        req.as_object_mut().unwrap().remove("browser");
        req.as_object_mut().unwrap().remove("cookies_path");
        let clean = serde_json::to_vec(&req).map_err(|_| INVALID)?;
        Ok((
            Self {
                key: navigator_core::id(),
                purpose,
                request,
            },
            clean,
        ))
    }
    fn post(&self, link: &Connection, path: &str) -> RequestBuilder {
        link.client
            .post(link.origin.join(path).unwrap())
            .bearer_auth(&link.secret)
            .header(DESKTOP, &link.desktop)
            .header(KEY, &self.key)
    }
    async fn next(&self, link: &Connection, progress: u8) -> reqwest::Result<reqwest::Response> {
        self.post(link, NEXT)
            .header(PROGRESS, progress.to_string())
            .timeout(Duration::from_secs(5))
            .send()
            .await
    }
    async fn heartbeat(&self, link: &Connection, progress: &AtomicU8) {
        let mut seen = Instant::now();
        loop {
            sleep(Duration::from_secs(2)).await;
            match self.next(link, progress.load(Ordering::Relaxed)).await {
                Ok(r) if r.status() == StatusCode::NO_CONTENT => seen = Instant::now(),
                Ok(r) if r.status().is_client_error() => return,
                _ if seen.elapsed() > Duration::from_secs(14) => return,
                _ => {}
            }
        }
    }
    async fn send(&self, link: &Connection, phase: Phase, payload: Outcome<Payload>) -> bool {
        let post = self.post(link, SEND).header(PHASE, phase.name());
        let post = match payload {
            Ok(Payload::Json(bytes)) => post.header("content-type", "application/json").body(bytes),
            Ok(Payload::File(file, len, ext)) => post
                .header("content-length", len.to_string())
                .header(EXTENSION, ext)
                .body(reqwest::Body::wrap_stream(ReaderStream::new(file))),
            Err(code) => post.header(PROBLEM, code),
        };
        post.timeout(Duration::from_secs(4 * 3600))
            .send()
            .await
            .is_ok_and(|r| r.status() == StatusCode::NO_CONTENT)
    }
    pub(super) async fn run(self, link: Connection, stop: CancellationToken) {
        tokio::select! {
            biased;
            _=stop.cancelled()=>{},
            _=tokio::time::sleep(Duration::from_secs(4*3600))=>{},
            _=self.perform(&link, &stop)=>{}
        }
    }
    async fn perform(&self, link: &Connection, stop: &CancellationToken) {
        let mut session = None;
        let mut expected = if self.purpose == Purpose::Video {
            Phase::Video
        } else {
            Phase::Info
        };
        let mut joined = false;
        let mut seen = Instant::now();
        loop {
            let result = self.next(link, 0).await;
            let phase = match result {
                Ok(r) if r.status() == StatusCode::OK => {
                    let Some(p) = Phase::parse(header(r.headers(), PHASE)) else {
                        return;
                    };
                    if p != expected {
                        return;
                    }
                    p
                }
                Ok(r) if r.status() == StatusCode::NO_CONTENT => {
                    joined = true;
                    seen = Instant::now();
                    sleep(Duration::from_millis(400)).await;
                    continue;
                }
                Ok(r)
                    if r.status() == StatusCode::NOT_FOUND
                        && !joined
                        && seen.elapsed() < Duration::from_secs(10) =>
                {
                    sleep(Duration::from_millis(180)).await;
                    continue;
                }
                Err(_) if seen.elapsed() < Duration::from_secs(12) => {
                    sleep(Duration::from_millis(450)).await;
                    continue;
                }
                _ => return,
            };
            joined = true;
            if session.is_none() {
                match Worker::start(stop.child_token(), link) {
                    Ok(w) => session = Some(w),
                    Err(code) => {
                        self.send(link, phase, Err(code)).await;
                        return;
                    }
                }
            }
            let worker = session.as_mut().unwrap();
            let progress = worker.ctx.desktop_progress.as_ref().unwrap().clone();
            let payload = tokio::select! {
                biased;
                _=self.heartbeat(link,&progress)=>{worker.ctx.token.cancel();return},
                outcome=worker.fetch(phase,&self.request,self.purpose)=>outcome,
            };
            let next = match (&payload, phase) {
                (Ok(_), Phase::Info) if self.purpose == Purpose::Extract => Some(
                    if matches!(
                        string(&self.request["subtitle_source"]),
                        "asr" | "online_asr"
                    ) {
                        Phase::Online
                    } else {
                        Phase::Subs
                    },
                ),
                (Err("no_track"), Phase::Subs) if !subtitles::has_tracks(&worker.metadata) => {
                    Some(Phase::Online)
                }
                _ => None,
            };
            if !self.send(link, phase, payload).await {
                return;
            }
            let Some(p) = next else { return };
            expected = p;
            seen = Instant::now();
        }
    }
}

enum Payload {
    Json(Vec<u8>),
    File(tokio::fs::File, u64, String),
}
impl Payload {
    fn json(value: Value) -> Outcome<Self> {
        let bytes = serde_json::to_vec(&value).map_err(|_| "invalid")?;
        if bytes.len() > MAX_JSON {
            return Err("size");
        }
        Ok(Self::Json(bytes))
    }
    async fn file(phase: Phase, root: &Path, path: PathBuf) -> Outcome<Self> {
        let ext = path
            .extension()
            .and_then(|s| s.to_str())
            .ok_or("format")?
            .to_ascii_lowercase();
        if path.parent() != Some(root) || path.is_symlink() || !phase.accepts(&ext) {
            return Err("format");
        }
        let file = tokio::fs::File::open(&path).await.map_err(|_| "storage")?;
        let meta = file.metadata().await.map_err(|_| "storage")?;
        if !meta.is_file() || !(1..=MAX_FILE).contains(&meta.len()) {
            return Err("size");
        }
        Ok(Self::File(file, meta.len(), ext))
    }
}

struct Worker {
    ctx: Run,
    _tmp: tempfile::TempDir,
    metadata: Value,
    caption: Option<crate::ytdlp::Caption>,
}
impl Worker {
    fn start(token: CancellationToken, _link: &Connection) -> Outcome<Self> {
        #[cfg(test)]
        let tool = Pin::fixture(
            _link
                .test_tool
                .clone()
                .expect("only an isolated extractor can be run in tests"),
        );
        #[cfg(not(test))]
        let tool = Pin::new().map_err(|_| "tools")?;
        let tmp = tempfile::Builder::new()
            .prefix("course-media-")
            .tempdir()
            .map_err(|_| "storage")?;
        let ctx = Run {
            token,
            job: None,
            desktop_progress: Some(Arc::new(AtomicU8::new(0))),
            environment: Default::default(),
            pin: Some(Extractor::Local(tool)),
            data: tmp.path().to_owned(),
        };
        Ok(Self {
            ctx,
            _tmp: tmp,
            metadata: Value::Null,
            caption: None,
        })
    }
    async fn fetch(&mut self, phase: Phase, req: &Value, purpose: Purpose) -> Outcome<Payload> {
        let mut public = req.clone();
        public["mode"] = json!("normal");
        // A public preview needs no login. For requests for actual content use
        // only the selected browser, with anonymous access if the OS blocks it.
        if phase == Phase::Info && purpose == Purpose::Preview {
            #[cfg(desktop_panel)]
            if let Some((m, _)) = self.ctx.panel_metadata(req, true).await {
                self.metadata = m.clone();
                return Payload::json(m);
            }
            match self.extract(phase, &public, true).await {
                Ok(value) => return Ok(value),
                Err("limited") => return Err("limited"),
                _ => {}
            }
        }
        let mut result = self.extract(phase, req, purpose == Purpose::Preview).await;
        if matches!(result, Err("browser")) && purpose != Purpose::Preview {
            match self.extract(phase, &public, false).await {
                Ok(value) => return Ok(value),
                Err("limited") => result = Err("browser_limited"),
                _ => {}
            }
        }
        #[cfg(desktop_panel)]
        if purpose == Purpose::Extract
            && matches!(
                result,
                Err("browser" | "browser_limited" | "limited" | "login")
            )
        {
            let limited = matches!(result, Err("limited" | "browser_limited"));
            if let Some(page) = self.ctx.wait_panel(req, phase, limited).await? {
                if phase == Phase::Subs {
                    return Payload::json(json!({"lines":page.lines,"language":page.language}));
                }
                if let Some((m, caption)) = Run::panel_result(req, page, false) {
                    self.metadata = m.clone();
                    self.caption = caption;
                    return Payload::json(m);
                }
            }
        }
        result
    }
    async fn extract(&mut self, phase: Phase, req: &Value, preview: bool) -> Outcome<Payload> {
        let ctx = &self.ctx;
        let temp = tempfile::tempdir_in(&ctx.data).map_err(|_| "storage")?;
        let dir = temp.path();
        match phase {
            Phase::Info => {
                let (mut m, caption) = ctx.metadata_for(req, preview).await.map_err(problem)?;
                self.caption = caption;
                // Neither temporary playback signatures nor cookies travel to NAS.
                m["stream_url"] = Value::Null;
                m["hls_manifest_url"] = Value::Null;
                m["webpage_url"] = req["url"].clone();
                self.metadata = m.clone();
                Payload::json(m)
            }
            Phase::Subs => {
                let (lines, language) = ctx
                    .subtitles(req, &self.metadata, dir, self.caption.take().as_ref())
                    .await
                    .map_err(problem)?;
                if lines == json!([]) {
                    return Err("no_track");
                }
                Payload::json(json!({"lines":lines,"language":language}))
            }
            Phase::Video | Phase::Online | Phase::Audio => {
                let path = if phase == Phase::Video {
                    ctx.video(req, dir, "video").await
                } else {
                    ctx.audio(req, dir, "audio", phase == Phase::Online).await
                }
                .map_err(problem)?;
                let result = Payload::file(phase, dir, path).await?;
                // Keep the directory through the streamed POST. The parent
                // TempDir is owned by this worker and removes it on every exit.
                let _ = temp.keep();
                Ok(result)
            }
        }
    }
}
fn problem(e: navigator_core::Error) -> &'static str {
    let msg = string(&e.1).to_ascii_lowercase();
    if auth::rate_limited(&msg) {
        "limited"
    } else if auth::denied(&msg)
        || [
            "could not find",
            "failed to decrypt",
            "unable to decrypt",
            "permission denied",
            "keychain",
            "cookie database",
            "could not copy",
            "unsupported browser",
        ]
        .iter()
        .any(|s| msg.contains(s))
            && (msg.contains("cookie") || msg.contains("keychain"))
    {
        "browser"
    } else if auth::login(&msg)
        || msg.contains("login required")
        || msg.contains("sign in")
        || msg.contains("http error 403")
    {
        "login"
    } else if msg.contains("did not produce a subtitle file")
        || msg.contains("there are no subtitles")
        || msg.contains("no automatic captions")
    {
        "no_track"
    } else if msg.contains("timed out")
        || msg.contains("failed to resolve")
        || msg.contains("unable to download webpage")
    {
        "network"
    } else if msg.contains("ffmpeg") || msg.contains("not found on path") {
        "tools"
    } else if msg.contains("no space") || msg.contains("disk full") {
        "storage"
    } else {
        "failed"
    }
}

#[cfg(test)]
mod tests;
