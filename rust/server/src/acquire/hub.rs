//! One in-memory, single-use channel for the lifetime of the original NAS job.
//! The normal job is still the only writer and owns both the staging directory
//! and the final, revision-checked publication. No worker-supplied file names.
use super::*;
use crate::{assist::DESKTOP, header, ytdlp::Run, Service};
use axum::{
    body::{to_bytes, Body},
    extract::State,
    http::{HeaderMap, StatusCode},
    response::{IntoResponse, Response},
    routing::post,
    Router,
};
use futures_util::StreamExt;
use navigator_core::{bad, models::Models, string, subtitles, Result};
use serde_json::{json, Value};
use std::{
    collections::HashMap,
    path::{Path, PathBuf},
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};
use tokio::{io::AsyncWriteExt, sync::oneshot};

const LOST: &str = "与本机客户端的连接已中断，请启动课程导航，重新打开 NAS 课程库后重试。";
const INVALID: &str = "本机返回的数据不完整，未保存。请重试。";
const TTL: Duration = Duration::from_secs(24);

struct Incoming {
    headers: HeaderMap,
    body: Body,
    ack: oneshot::Sender<()>,
}
struct Pending {
    phase: Phase,
    claimed: bool,
    sender: Option<oneshot::Sender<Incoming>>,
}
struct Slot {
    desktop: String,
    pending: Option<Pending>,
    seen: Instant,
    progress: u8,
}
#[derive(Clone, Default)]
pub(crate) struct Hub(Arc<Mutex<HashMap<String, Slot>>>);
pub(crate) struct Ticket {
    hub: Hub,
    key: String,
}
impl Drop for Ticket {
    fn drop(&mut self) {
        self.hub.0.lock().unwrap().remove(&self.key);
    }
}

fn valid(s: &str) -> bool {
    s.len() == 32 && s.bytes().all(|b| b.is_ascii_hexdigit())
}
fn native(h: &HeaderMap) -> bool {
    header(h, "authorization").starts_with("Bearer ")
        && !h.contains_key("cookie")
        && !h.contains_key("origin")
        && valid(header(h, DESKTOP))
        && valid(header(h, KEY))
}
pub(crate) fn attach(req: &mut Value, h: &HeaderMap) -> Result<()> {
    if !native(h) {
        return Err(bad("请通过本机客户端打开 NAS 课程库，或选择公开访问。"));
    }
    req["_acquisition"] = json!(header(h, KEY));
    req["_desktop"] = json!(header(h, DESKTOP));
    Ok(())
}
impl Hub {
    pub(crate) fn open(&self, req: &Value) -> Result<Ticket> {
        let desktop = string(&req["_desktop"]);
        let key = string(&req["_acquisition"]);
        let mut slots = self.0.lock().unwrap();
        if !valid(key) || !valid(desktop) || slots.len() >= 64 || slots.contains_key(key) {
            return Err(bad("无法创建本机下载任务，请稍后再试。"));
        }
        slots.insert(
            key.into(),
            Slot {
                desktop: desktop.into(),
                pending: None,
                seen: Instant::now(),
                progress: 0,
            },
        );
        Ok(Ticket {
            hub: self.clone(),
            key: key.into(),
        })
    }
}
pub(crate) fn routes() -> Router<Service> {
    Router::new()
        .route(NEXT, post(next))
        .route(SEND, post(receive))
}
async fn next(State(s): State<Service>, h: HeaderMap) -> Response {
    if !native(&h) {
        return StatusCode::FORBIDDEN.into_response();
    }
    let mut slots = s.acquisitions.0.lock().unwrap();
    let Some(slot) = slots
        .get_mut(header(&h, KEY))
        .filter(|slot| slot.desktop == header(&h, DESKTOP))
    else {
        return StatusCode::NOT_FOUND.into_response();
    };
    if slot.seen.elapsed() >= TTL {
        return StatusCode::GONE.into_response();
    }
    slot.seen = Instant::now();
    slot.progress = header(&h, PROGRESS).parse::<u8>().unwrap_or(0).min(95);
    if let Some(p) = slot.pending.as_mut().filter(|p| !p.claimed) {
        p.claimed = true;
        return ([(PHASE, p.phase.name())], StatusCode::OK).into_response();
    }
    StatusCode::NO_CONTENT.into_response()
}
async fn receive(State(s): State<Service>, headers: HeaderMap, body: Body) -> StatusCode {
    if !native(&headers) {
        return StatusCode::FORBIDDEN;
    }
    let sender = {
        let mut slots = s.acquisitions.0.lock().unwrap();
        slots
            .get_mut(header(&headers, KEY))
            .filter(|slot| slot.desktop == header(&headers, DESKTOP) && slot.seen.elapsed() < TTL)
            .and_then(|slot| slot.pending.as_mut())
            .filter(|p| p.claimed && p.phase.name() == header(&headers, PHASE))
            .and_then(|p| p.sender.take())
    };
    let Some(sender) = sender else {
        return StatusCode::CONFLICT;
    };
    let (ack, done) = oneshot::channel();
    if sender.send(Incoming { headers, body, ack }).is_err() || done.await.is_err() {
        return StatusCode::CONFLICT;
    }
    StatusCode::NO_CONTENT
}

fn problem(code: &str, phase: Phase) -> &'static str {
    if phase.panel_progress().is_some() {
        if let Some(msg) = panel_problem(code) {
            return msg;
        }
    }
    match code {
        "no_track" if phase == Phase::Subs => "yt-dlp did not produce a subtitle file",
        "login" => "网站要求登录验证。浏览器已登录时，网站仍可能要求对提取请求单独验证。",
        "browser" => "客户端无法读取浏览器的登录状态。即使已登录，浏览器也可能限制其他程序读取。",
        "browser_limited" => {
            "客户端无法读取浏览器的登录状态，公开请求也被限流（HTTP 429）。请稍后重试。"
        }
        "network" => "本机连接视频网站失败，请检查这台电脑的网络后重试。",
        "tools" => "本机缺少可用的提取或转码工具，请在启动器中检查 yt-dlp 和 FFmpeg。",
        "size" => "本机提取的内容过大，无法传到 NAS。",
        "storage" => "本机无法准备临时文件，请检查电脑上的可用空间。",
        "limited" => crate::auth::LIMITED,
        _ => "本机未能获取这段视频的资料，请检查视频是否可用，或在启动器里更新提取器。",
    }
}
impl Ticket {
    async fn wait(&self, ctx: &Run, phase: Phase) -> Result<Incoming> {
        ctx.check()?;
        let (tx, mut rx) = oneshot::channel();
        {
            let mut slots = self.hub.0.lock().unwrap();
            let slot = slots.get_mut(&self.key).ok_or_else(|| bad(LOST))?;
            if slot.seen.elapsed() >= TTL {
                return Err(bad(LOST));
            }
            slot.pending = Some(Pending {
                phase,
                claimed: false,
                sender: Some(tx),
            });
            slot.progress = 0;
        }
        let start = Instant::now();
        let mut previous = 0;
        loop {
            tokio::select! {
                biased;
                _=ctx.token.cancelled()=>return Err(bad("操作已取消。")),
                result=&mut rx=>{
                    let incoming=result.map_err(|_|bad(LOST))?;
                    let issue=header(&incoming.headers,PROBLEM);
                    if !issue.is_empty(){
                        let err=bad(problem(issue,phase));
                        let _=incoming.ack.send(());
                        return Err(err)
                    }
                    return Ok(incoming)
                },
                _=tokio::time::sleep(Duration::from_millis(700))=>{
                    let progress={
                        let slots=self.hub.0.lock().unwrap();
                        let slot=slots.get(&self.key).ok_or_else(||bad(LOST))?;
                        if slot.seen.elapsed()>=TTL || start.elapsed()>Duration::from_secs(4*3600) {
                            return Err(bad(LOST))
                        }
                        slot.progress
                    };
                    if progress>previous && phase.panel_progress()==Some(progress.saturating_add(1)) {
                        ctx.progress("browser_permission",progress,PANEL_PERMISSION);
                        previous=progress;
                    } else if progress>previous && phase.panel_progress()==Some(progress) {
                        ctx.progress("browser_transcript",progress,PANEL_HINT);
                        previous=progress;
                    } else if phase==Phase::Video && progress>previous {
                        ctx.progress("download",1+(u16::from(progress)*4/5) as u8,"本机正在下载视频");
                        previous=progress;
                    }
                }
            }
        }
    }
    async fn json(&self, ctx: &Run, phase: Phase) -> Result<Value> {
        let Incoming { body, ack, .. } = self.wait(ctx, phase).await?;
        let data = tokio::select! {
            _=ctx.token.cancelled()=>return Err(bad("操作已取消。")),
            r=tokio::time::timeout(TTL,to_bytes(body,MAX_JSON))=>r.map_err(|_|bad(LOST))?.map_err(|_|bad(INVALID))?,
        };
        let v = serde_json::from_slice(&data).map_err(|_| bad(INVALID))?;
        let _ = ack.send(());
        Ok(v)
    }
    pub(crate) async fn metadata(&self, ctx: &Run) -> Result<Value> {
        let mut m =
            Models::default().validate("VideoMetadata", &self.json(ctx, Phase::Info).await?)?;
        m["stream_url"] = Value::Null;
        m["hls_manifest_url"] = Value::Null;
        Ok(m)
    }
    pub(crate) async fn subtitles(&self, ctx: &Run) -> Result<(Value, Value)> {
        let mut v = self.json(ctx, Phase::Subs).await?;
        let tag = json!(subtitles::language(string(&v["language"])));
        let lines = v.get_mut("lines").ok_or_else(|| bad(INVALID))?.take();
        if lines == json!([]) {
            return Err(bad("yt-dlp did not produce a subtitle file"));
        }
        Ok((crate::assist::queue::validate(lines)?, tag))
    }
    pub(crate) async fn file(
        &self,
        ctx: &Run,
        phase: Phase,
        dir: &Path,
        id: &str,
    ) -> Result<PathBuf> {
        let Incoming { headers, body, ack } = self.wait(ctx, phase).await?;
        let ext = header(&headers, EXTENSION);
        let len = header(&headers, "content-length")
            .parse::<u64>()
            .map_err(|_| bad(INVALID))?;
        if !phase.accepts(ext) || !(1..=MAX_FILE).contains(&len) {
            return Err(bad(INVALID));
        }
        let prefix = if phase == Phase::Online {
            "online-source."
        } else {
            ""
        };
        let path = dir.join(format!("{id}.{prefix}{ext}"));
        let mut writer = tokio::fs::File::create_new(&path).await?;
        let mut stream = body.into_data_stream();
        let mut total = 0;
        let mut last = 0;
        loop {
            let part = tokio::select! {
                _=ctx.token.cancelled()=>return Err(bad("操作已取消。")),
                r=tokio::time::timeout(TTL,stream.next())=>r.map_err(|_|bad(LOST))?,
            };
            let Some(bytes) = part else { break };
            let bytes = bytes.map_err(|_| bad(LOST))?;
            total += bytes.len() as u64;
            if total > len {
                return Err(bad(INVALID));
            }
            writer.write_all(&bytes).await?;
            let progress = 80 + (total * 17 / len) as u8;
            if phase == Phase::Video && progress > last {
                ctx.progress("download", progress, "正在把视频保存到 NAS");
                last = progress;
            }
        }
        if total != len {
            return Err(bad(INVALID));
        }
        writer.flush().await?;
        drop(writer);
        ctx.check()?;
        let _ = ack.send(());
        Ok(path)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tokio_util::sync::CancellationToken;
    fn run(path: &Path) -> Run {
        Run {
            environment: Default::default(),
            token: CancellationToken::new(),
            job: None,
            desktop_progress: None,
            pin: None,
            data: path.to_owned(),
        }
    }
    fn request() -> Value {
        json!({"_desktop":navigator_core::id(),"_acquisition":navigator_core::id()})
    }
    #[test]
    fn panel_guidance_is_specific_to_subtitle_requests() {
        assert!(PANEL_HINT.contains("所选浏览器") && !PANEL_HINT.contains("Chrome"));
        for phase in [Phase::Info, Phase::Subs] {
            assert!(problem("panel_limited", phase).contains("429"));
            assert!(problem("panel_permission", phase).contains("系统与 App 保护覆盖"));
            assert!(problem("panel_unsupported", phase).contains("单独授权"));
            assert!(problem("panel_unavailable", phase).contains("文字稿"));
        }
        for phase in [Phase::Video, Phase::Audio, Phase::Online] {
            assert!(phase.panel_progress().is_none());
            assert!(!problem("panel_permission", phase).contains("系统与 App 保护覆盖"));
        }
    }
    #[tokio::test]
    async fn registration_is_exclusive_cancel_and_drop_retire_it() {
        let tmp = tempfile::tempdir().unwrap();
        let ctx = run(tmp.path());
        let hub = Hub::default();
        let r = request();
        let ticket = hub.open(&r).unwrap();
        assert!(hub.open(&r).is_err());
        let wait = ticket.wait(&ctx, Phase::Subs);
        let (result, ()) = tokio::join!(wait, async { ctx.token.cancel() });
        assert!(result.is_err());
        drop(ticket);
        assert!(hub.0.lock().unwrap().is_empty());
    }
    #[tokio::test]
    async fn never_publish_partial_content_or_use_a_client_path() {
        let tmp = tempfile::tempdir().unwrap();
        let ctx = run(tmp.path());
        for (length, ext) in [
            (31, "mp4"),
            (1, "mp4"),
            (4, "../mp4"),
            (4, "txt"),
            (0, "mp4"),
        ] {
            let dir = tempfile::tempdir_in(tmp.path()).unwrap();
            let hub = Hub::default();
            let ticket = hub.open(&request()).unwrap();
            let transfer = ticket.file(&ctx, Phase::Video, dir.path(), "lesson");
            let send = async {
                let tx = loop {
                    if let Some(tx) = hub
                        .0
                        .lock()
                        .unwrap()
                        .values_mut()
                        .next()
                        .unwrap()
                        .pending
                        .as_mut()
                        .and_then(|p| p.sender.take())
                    {
                        break tx;
                    }
                    tokio::task::yield_now().await;
                };
                let (ack, done) = oneshot::channel();
                let mut headers = HeaderMap::new();
                headers.insert(EXTENSION, ext.parse().unwrap());
                headers.insert("content-length", length.to_string().parse().unwrap());
                assert!(tx
                    .send(Incoming {
                        headers,
                        body: Body::from("test"),
                        ack
                    })
                    .is_ok());
                assert!(done.await.is_err());
            };
            let (result, ()) = tokio::join!(transfer, send);
            assert!(result.is_err());
        }
        assert_eq!(std::fs::read_dir(tmp.path()).unwrap().count(), 0);
    }
}
