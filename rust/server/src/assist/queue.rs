//! A ticket lives exactly as long as its extraction future. Only the original
//! extraction can commit, with the normal course revision and cancellation checks.
use super::*;
use crate::{header, online, ytdlp::Run, Service};
use axum::{
    body::Body,
    extract::{DefaultBodyLimit, State},
    http::{HeaderMap, StatusCode},
    response::{IntoResponse, Response},
    routing::{get, post},
    Json, Router,
};
use navigator_core::{bad, id, string, subtitles, Result};
use std::{
    collections::VecDeque,
    path::{Path, PathBuf},
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};
use tokio::sync::oneshot;
use tokio_util::{io::ReaderStream, sync::CancellationToken};

const LEASE_TTL: Duration = Duration::from_secs(15);
const MAX_RUNTIME: Duration = Duration::from_secs(4 * 3600);
const EXPIRED: StatusCode = StatusCode::CONFLICT;
const DISCONNECTED: &str = "请启动课程导航客户端并选择 NAS，或改用「ASR 接口」。";
const BUSY: &str = "电脑正在转写其他课程，请稍后重试或改用「ASR 接口」。";

struct Task {
    desktop: String,
    key: String,
    cancel: CancellationToken,
    audio: PathBuf,
    bytes: u64,
    seen: Instant,
    progress: u8,
    reply: oneshot::Sender<Result<Value>>,
}
impl Task {
    fn owns(&self, key: &str, now: Instant) -> bool {
        !self.cancel.is_cancelled() && self.key == key && now.duration_since(self.seen) < LEASE_TTL
    }
}

#[derive(Default)]
struct StateData {
    // Every available computer has an HTTP request already open. Send the
    // assignment over that request, preferring the desktop that opened this tab.
    connections: VecDeque<(String, oneshot::Sender<Assignment>)>,
    tasks: VecDeque<Task>,
}
#[derive(Clone, Default)]
pub(crate) struct Queue {
    inner: Arc<Mutex<StateData>>,
    connected: Arc<tokio::sync::Notify>,
}
struct Ticket<'a> {
    queue: &'a Queue,
    key: String,
}
impl Drop for Ticket<'_> {
    fn drop(&mut self) {
        self.queue
            .inner
            .lock()
            .unwrap()
            .tasks
            .retain(|t| t.key != self.key);
    }
}
impl Queue {
    fn listen(&self, desktop: &str) -> Option<oneshot::Receiver<Assignment>> {
        let mut inner = self.inner.lock().unwrap();
        inner
            .connections
            .retain(|(id, tx)| id != desktop && !tx.is_closed());
        if inner.connections.len() >= 32 {
            return None;
        }
        let (tx, rx) = oneshot::channel();
        inner.connections.push_back((desktop.to_owned(), tx));
        self.connected.notify_waiters();
        Some(rx)
    }
    fn ready(&self, preferred: &str) -> Result<bool> {
        let inner = self.inner.lock().unwrap();
        if inner
            .connections
            .iter()
            .any(|(id, tx)| !tx.is_closed() && (preferred.is_empty() || preferred == id))
        {
            return Ok(true);
        }
        if inner.tasks.iter().any(|t| {
            (preferred.is_empty() || preferred == t.desktop) && t.owns(&t.key, Instant::now())
        }) {
            return Err(bad(BUSY));
        }
        Ok(false)
    }
    async fn require_desktop(&self, preferred: &str, cancel: &CancellationToken) -> Result<()> {
        // A tab opened by the launcher can race the renewal of its own
        // connection. Bridge that small gap only, never queue for an offline PC.
        let renewed = async {
            loop {
                let event = self.connected.notified();
                if self.ready(preferred)? {
                    return Ok(());
                }
                if preferred.is_empty() {
                    return Err(bad(DISCONNECTED));
                }
                event.await;
            }
        };
        tokio::select! {
            _=cancel.cancelled()=>Err(bad("已取消电脑转写。")),
            r=tokio::time::timeout(Duration::from_secs(2),renewed)=>r.unwrap_or_else(|_|Err(bad(DISCONNECTED))),
        }
    }
    fn submit(
        &self,
        preferred: &str,
        cancel: CancellationToken,
        audio: PathBuf,
        bytes: u64,
        language: String,
    ) -> Result<(Ticket<'_>, oneshot::Receiver<Result<Value>>)> {
        if !(1..=MAX_AUDIO).contains(&bytes) {
            return Err(bad("转写音频为空或超过 512 MB，请缩短视频。"));
        }
        let mut inner = self.inner.lock().unwrap();
        if inner.tasks.len() >= 8 {
            return Err(bad(BUSY));
        }
        if cancel.is_cancelled() {
            return Err(bad("已取消电脑转写。"));
        }
        let key = id();
        while let Some(index) = inner
            .connections
            .iter()
            .position(|(id, _)| preferred.is_empty() || preferred == id)
        {
            let (desktop, tx) = inner.connections.remove(index).unwrap();
            if tx
                .send(Assignment {
                    lease: key.clone(),
                    language: language.clone(),
                    bytes,
                })
                .is_err()
            {
                continue;
            }
            let (reply, receiver) = oneshot::channel();
            inner.tasks.push_back(Task {
                desktop,
                key: key.clone(),
                cancel,
                audio,
                bytes,
                seen: Instant::now(),
                progress: 0,
                reply,
            });
            return Ok((Ticket { queue: self, key }, receiver));
        }
        Err(bad(DISCONNECTED))
    }
    pub(crate) async fn transcribe(
        &self,
        ctx: &Run,
        r: &Value,
        dir: &Path,
        item: &str,
        source: Option<&Path>,
    ) -> Result<Value> {
        ctx.check()?;
        let desktop = string(&r["_desktop"]);
        ctx.progress("desktop_asr", 20, "正在连接电脑转写");
        self.require_desktop(desktop, &ctx.token).await?;
        let tmp = tempfile::tempdir_in(dir)?;
        let audio = tmp.path().join("audio.mp3");
        online::prepare_audio(ctx, r, item, source, &audio, "desktop_asr").await?;
        ctx.check()?;
        let bytes = audio.metadata()?.len();
        let language = subtitles::language(string(&r["language"])).unwrap_or_else(|| "auto".into());
        self.require_desktop(desktop, &ctx.token).await?;
        let (ticket, mut receiver) =
            self.submit(desktop, ctx.token.clone(), audio, bytes, language)?;
        let mut tick = tokio::time::interval(Duration::from_secs(1));
        let started = Instant::now();
        let mut last = None;
        loop {
            tokio::select! {
                biased;
                _=ctx.token.cancelled()=>return Err(bad("已取消电脑转写。")),
                result=&mut receiver=>return result.map_err(|_|bad(DISCONNECTED))?,
                _=tick.tick()=>{}
            }
            if started.elapsed() >= MAX_RUNTIME {
                return Err(bad("电脑转写已超时，请重试。"));
            }
            let status = {
                let inner = self.inner.lock().unwrap();
                let Some(t) = inner.tasks.iter().find(|t| t.key == ticket.key) else {
                    continue;
                };
                if !t.owns(&ticket.key, Instant::now()) {
                    return Err(bad(DISCONNECTED));
                }
                let p = t.progress;
                match p {
                    0..=32 => (36, "电脑正在接收音频".to_string()),
                    33..=54 => (
                        p.max(37),
                        "电脑正在准备 Whisper 模型，首次使用需下载约 148 MB".into(),
                    ),
                    55..=91 => (
                        p,
                        format!(
                            "电脑正在转写音频 {}%",
                            (p.saturating_sub(56) as u16) * 100 / 35
                        ),
                    ),
                    _ => (93, "电脑正在回传字幕".into()),
                }
            };
            if last.as_ref() != Some(&status) {
                ctx.progress("desktop_asr", status.0, &status.1);
                last = Some(status);
            }
        }
    }
    fn pulse(&self, key: &str, progress: u8, now: Instant) -> StatusCode {
        let mut state = self.inner.lock().unwrap();
        let tasks = &mut state.tasks;
        let Some(task) = tasks.iter_mut().find(|t| t.owns(key, now)) else {
            return EXPIRED;
        };
        task.seen = now;
        task.progress = progress.min(94);
        StatusCode::NO_CONTENT
    }
    fn finish(&self, key: &str, outcome: Outcome, now: Instant) -> StatusCode {
        let mut state = self.inner.lock().unwrap();
        let tasks = &mut state.tasks;
        let Some(i) = tasks.iter().position(|t| t.owns(key, now)) else {
            return EXPIRED;
        };
        let result = match outcome {
            Outcome::Release => Err(bad(DISCONNECTED)),
            Outcome::Failed { reason } => Err(bad(match reason {
                Problem::Transfer => "电脑接收音频失败，请检查连接和可用空间后重试。",
                Problem::Model => "电脑未能准备 Whisper 模型，请检查电脑的网络和磁盘空间后重试。",
                Problem::Decode => "电脑无法完成转写，请检查桌面版的转写程序和视频音频。",
                Problem::Empty => "电脑没有识别出可用的字幕，原字幕已保留。",
                Problem::TooLarge => "字幕结果超过 8 MB，请缩短视频。",
            })),
            Outcome::Done { lines } => validate(lines),
        };
        let task = tasks.remove(i).unwrap();
        if task.reply.send(result).is_ok() {
            StatusCode::NO_CONTENT
        } else {
            EXPIRED
        }
    }
}
pub(crate) fn validate(lines: Value) -> Result<Value> {
    let invalid = || bad("收到的转写字幕或时间戳无效，原字幕已保留。");
    let rows = lines.as_array().ok_or_else(invalid)?;
    if rows.is_empty() || rows.len() > 100_000 {
        return Err(invalid());
    }
    let mut last = 0.;
    for row in rows {
        let start = row["start"].as_f64().ok_or_else(invalid)?;
        let end = row["end"].as_f64().ok_or_else(invalid)?;
        let text = string(&row["text"]).trim();
        if row.as_object().is_none_or(|o| o.len() != 3)
            || start < last
            || end <= start
            || end > 86400.
            || text.is_empty()
            || text.len() > 16384
        {
            return Err(invalid());
        }
        last = start;
    }
    Ok(lines)
}
pub(crate) fn routes() -> Router<Service> {
    Router::new()
        .route(CLAIM, post(claim))
        .route(AUDIO, get(audio))
        .route(PULSE, post(pulse))
        .route(
            RETURN,
            post(complete).layer(DefaultBodyLimit::max(MAX_RESULT)),
        )
        .route_layer(axum::middleware::from_fn(native_only))
}
// NAS authorization checks the bearer token first. Neither a web session
// cookie nor the loopback browser relay supplies this protocol header.
async fn native_only(req: axum::extract::Request, next: axum::middleware::Next) -> Response {
    let h = req.headers();
    if header(h, VERSION) != "1"
        || !header(h, "authorization").starts_with("Bearer ")
        || h.contains_key("cookie")
        || h.contains_key("origin")
    {
        return StatusCode::FORBIDDEN.into_response();
    }
    next.run(req).await
}
async fn claim(State(s): State<Service>, h: HeaderMap) -> Response {
    let desktop = header(&h, DESKTOP);
    if desktop.len() != 32 || !desktop.bytes().all(|b| b.is_ascii_hexdigit()) {
        return StatusCode::BAD_REQUEST.into_response();
    }
    let Some(receiver) = s.transcriptions.listen(desktop) else {
        return StatusCode::TOO_MANY_REQUESTS.into_response();
    };
    tokio::select! {
        biased;
        _=s.stop.cancelled()=>StatusCode::SERVICE_UNAVAILABLE.into_response(),
        Ok(task)=receiver=>Json(task).into_response(),
        _=tokio::time::sleep(Duration::from_secs(25))=>StatusCode::NO_CONTENT.into_response()
    }
}
async fn audio(State(s): State<Service>, h: HeaderMap) -> Response {
    let task = {
        let state = s.transcriptions.inner.lock().unwrap();
        let now = Instant::now();
        state
            .tasks
            .iter()
            .find(|t| t.owns(header(&h, LEASE), now))
            .map(|t| (t.audio.clone(), t.bytes, t.cancel.clone()))
    };
    let Some((path, len, cancel)) = task else {
        return EXPIRED.into_response();
    };
    let Ok(file) = tokio::fs::File::open(path).await else {
        return EXPIRED.into_response();
    };
    use futures_util::StreamExt;
    let stream = ReaderStream::new(file).take_until(cancel.cancelled_owned());
    Response::builder()
        .header("content-type", "audio/mpeg")
        .header("content-length", len)
        .body(Body::from_stream(stream))
        .unwrap()
}
async fn pulse(State(s): State<Service>, h: HeaderMap, Json(progress): Json<u8>) -> StatusCode {
    s.transcriptions
        .pulse(header(&h, LEASE), progress, Instant::now())
}
async fn complete(
    State(s): State<Service>,
    h: HeaderMap,
    Json(outcome): Json<Outcome>,
) -> StatusCode {
    s.transcriptions
        .finish(header(&h, LEASE), outcome, Instant::now())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    fn lines() -> Value {
        json!([{"start":0.0,"end":1.0,"text":"Good morning"}])
    }
    #[tokio::test]
    async fn preferred_desktop_wins_and_can_only_finish_once() {
        let q = Queue::default();
        let other = q.listen("other").unwrap();
        let pc = q.listen("pc").unwrap();
        let (_ticket, result) = q
            .submit("pc", Default::default(), "temp".into(), 10, "en-US".into())
            .unwrap();
        let task = pc.await.unwrap();
        assert_eq!(task.language, "en-US");
        assert_eq!(task.bytes, 10);
        assert!(q.ready("pc").is_err());
        assert!(q.ready("").unwrap());
        assert_eq!(q.pulse("wrong", 50, Instant::now()), EXPIRED);
        assert_eq!(q.pulse(&task.lease, 68, Instant::now()), 204);
        assert_eq!(
            q.finish(
                &task.lease,
                Outcome::Done { lines: lines() },
                Instant::now()
            ),
            204
        );
        assert_eq!(
            q.finish(&task.lease, Outcome::Release, Instant::now()),
            EXPIRED
        );
        assert_eq!(result.await.unwrap().unwrap(), lines());
        let (_ticket, _) = q
            .submit("", Default::default(), "a".into(), 1, "auto".into())
            .unwrap();
        assert_ne!(task.lease, other.await.unwrap().lease);
    }
    #[tokio::test]
    async fn offline_fails_immediately_and_renewing_client_wakes_submission() {
        let q = Queue::default();
        let cancel = CancellationToken::new();
        let err = tokio::time::timeout(Duration::from_millis(100), q.require_desktop("", &cancel))
            .await
            .unwrap()
            .unwrap_err();
        assert_eq!(err.1, DISCONNECTED);
        let (result, listener) = tokio::join!(q.require_desktop("pc", &cancel), async {
            tokio::task::yield_now().await;
            q.listen("pc").unwrap()
        });
        assert!(result.is_ok());
        drop(listener);
        assert!(!q.ready("pc").unwrap());
    }
    #[tokio::test]
    async fn disconnect_cancellation_and_late_results_never_commit() {
        let q = Queue::default();
        for reason in ["exit", "cancel", "drop", "expired"] {
            let rx = q.listen("pc").unwrap();
            let cancel = CancellationToken::new();
            let (ticket, result) = q
                .submit("", cancel.clone(), "a".into(), 1, "auto".into())
                .unwrap();
            let key = rx.await.unwrap().lease;
            if reason == "exit" {
                assert_eq!(q.finish(&key, Outcome::Release, Instant::now()), 204);
                assert_eq!(result.await.unwrap().unwrap_err().1, DISCONNECTED);
            }
            if reason == "cancel" {
                cancel.cancel()
            }
            if reason == "drop" {
                drop(ticket)
            }
            let now = if reason == "expired" {
                Instant::now() + LEASE_TTL
            } else {
                Instant::now()
            };
            assert_eq!(
                q.finish(&key, Outcome::Done { lines: lines() }, now),
                EXPIRED
            );
            assert_eq!(q.pulse(&key, 99, now), EXPIRED);
        }
        assert!(q.inner.lock().unwrap().tasks.is_empty());
    }
    #[test]
    fn reject_invalid_or_empty_results() {
        for malformed in [
            json!([]),
            json!([{"text":"no times"}]),
            json!([{"start":3,"end":1,"text":"backwards"}]),
            json!([{"start":0,"end":1,"text":"  "}]),
            json!([{"start":0,"end":1,"text":"abc","id":"alien"}]),
        ] {
            assert!(validate(malformed).is_err());
        }
    }
}
