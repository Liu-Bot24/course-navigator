//! Outbound connection owned by the desktop launcher. It shares the pinned
//! NAS client but cannot open a course library, sync, or execute remote commands.
use super::Connection;
use crate::{assist::*, whisper, ytdlp::Run};
use reqwest::{Method, RequestBuilder, StatusCode};
use std::{
    path::{Path, PathBuf},
    sync::{
        atomic::{AtomicU8, Ordering},
        Arc,
    },
    time::Duration,
};
use tokio::{
    io::AsyncWriteExt,
    task::JoinHandle,
    time::{sleep, timeout, Instant},
};
use tokio_util::sync::CancellationToken;

pub struct Transcriber {
    stop: CancellationToken,
    task: JoinHandle<()>,
}
impl Transcriber {
    pub async fn stop(mut self) {
        self.stop.cancel();
        if timeout(Duration::from_secs(4), &mut self.task)
            .await
            .is_err()
        {
            self.task.abort()
        }
    }
    pub fn running(&self) -> bool {
        !self.task.is_finished()
    }
}
impl Drop for Transcriber {
    fn drop(&mut self) {
        self.stop.cancel()
    }
}
impl Connection {
    pub fn start_transcriber(&self, support: PathBuf) -> Transcriber {
        let stop = CancellationToken::new();
        let link = self.clone();
        let cancel = stop.clone();
        let task = tokio::spawn(async move { link.serve_transcriptions(&support, cancel).await });
        Transcriber { stop, task }
    }
    fn worker_request(&self, path: &str, lease: &str, secs: u64) -> RequestBuilder {
        self.client
            .request(
                if path == AUDIO {
                    Method::GET
                } else {
                    Method::POST
                },
                self.origin.join(path).unwrap(),
            )
            .bearer_auth(&self.secret)
            .timeout(Duration::from_secs(secs))
            .header(VERSION, "1")
            .header(DESKTOP, &self.desktop)
            .header(LEASE, lease)
    }
    async fn next_assignment(&self) -> Result<Option<Assignment>, ()> {
        let response = self
            .worker_request(CLAIM, "", 35)
            .send()
            .await
            .map_err(|_| ())?;
        if response.status() == StatusCode::NO_CONTENT {
            return Ok(None);
        }
        if response.status() != StatusCode::OK || response.content_length().is_none_or(|n| n > 1024)
        {
            return Err(());
        }
        let task = response.json::<Assignment>().await.map_err(|_| ())?;
        if task.lease.len() != 32
            || !task.lease.bytes().all(|b| b.is_ascii_hexdigit())
            || !(1..=MAX_AUDIO).contains(&task.bytes)
            || task.language.len() > 64
        {
            return Err(());
        }
        Ok(Some(task))
    }
    async fn serve_transcriptions(&self, support: &Path, stop: CancellationToken) {
        let mut backoff = 1;
        loop {
            let next = tokio::select! {
                biased;
                _=stop.cancelled()=>break,
                result=self.next_assignment()=>result
            };
            match next {
                Ok(task) => {
                    backoff = 1;
                    if let Some(task) = task {
                        self.process_assignment(&task, support, &stop).await;
                    }
                }
                Err(()) => {
                    tokio::select! {_=stop.cancelled()=>break,_=sleep(Duration::from_secs(backoff))=>{}}
                    backoff = (backoff * 2).min(10);
                }
            }
        }
    }
    async fn receive_audio(
        &self,
        task: &Assignment,
        path: &Path,
        ctx: &Run,
    ) -> Result<(), Problem> {
        let mut response = self
            .worker_request(AUDIO, &task.lease, 600)
            .send()
            .await
            .map_err(|_| Problem::Transfer)?;
        if response.status() != StatusCode::OK
            || response.content_length() != Some(task.bytes)
            || response
                .headers()
                .get("content-type")
                .is_none_or(|v| v != "audio/mpeg")
        {
            return Err(Problem::Transfer);
        }
        let mut file = tokio::fs::File::create_new(path)
            .await
            .map_err(|_| Problem::Transfer)?;
        let mut received = 0;
        while let Some(data) = response.chunk().await.map_err(|_| Problem::Transfer)? {
            received += data.len() as u64;
            if received > task.bytes {
                return Err(Problem::Transfer);
            }
            file.write_all(&data).await.map_err(|_| Problem::Transfer)?;
            ctx.progress("asr", (received * 30 / task.bytes) as u8, "");
        }
        if received != task.bytes {
            return Err(Problem::Transfer);
        }
        file.flush().await.map_err(|_| Problem::Transfer)
    }
    async fn recognize(
        &self,
        task: &Assignment,
        ctx: &Run,
        progress: &AtomicU8,
    ) -> Result<serde_json::Value, Problem> {
        let dir = tempfile::Builder::new()
            .prefix("cn-audio-")
            .tempdir()
            .map_err(|_| Problem::Transfer)?;
        let path = dir.path().join("audio.mp3");
        tokio::select! {
            _=ctx.token.cancelled()=>return Err(Problem::Transfer),
            result=self.receive_audio(task,&path,ctx)=>result?
        }
        let lines = whisper::assisted(ctx, &path, &task.language, dir.path())
            .await
            .map_err(|_| {
                if (32..55).contains(&progress.load(Ordering::Relaxed)) {
                    Problem::Model
                } else {
                    Problem::Decode
                }
            })?;
        if lines.as_array().is_none_or(Vec::is_empty) {
            return Err(Problem::Empty);
        }
        Ok(lines)
    }
    async fn heartbeat(&self, task: &Assignment, progress: &AtomicU8) {
        let mut last = Instant::now();
        loop {
            sleep(Duration::from_secs(2)).await;
            let pulse = self
                .worker_request(PULSE, &task.lease, 3)
                .json(&progress.load(Ordering::Relaxed))
                .send()
                .await;
            match pulse {
                Ok(r) if r.status() == StatusCode::NO_CONTENT => last = Instant::now(),
                Ok(r) if r.status().is_client_error() => return,
                _ if last.elapsed() > Duration::from_secs(10) => return,
                _ => {}
            }
        }
    }
    async fn process_assignment(
        &self,
        task: &Assignment,
        support: &Path,
        stop: &CancellationToken,
    ) {
        let progress = Arc::new(AtomicU8::new(0));
        let ctx = Run {
            token: stop.child_token(),
            job: None,
            desktop_progress: Some(progress.clone()),
            environment: Default::default(),
            pin: None,
            data: support.to_owned(),
        };
        let work = self.recognize(task, &ctx, &progress);
        tokio::pin!(work);
        let completed = tokio::select! {
            biased;
            _=stop.cancelled()=>None,
            _=self.heartbeat(task,&progress)=>None,
            result=&mut work=>Some(result)
        };
        let outcome = match completed {
            None => {
                ctx.token.cancel();
                let _ = timeout(Duration::from_secs(2), work).await;
                Outcome::Release
            }
            Some(Err(reason)) => Outcome::Failed { reason },
            Some(Ok(lines)) => Outcome::Done { lines },
        };
        let mut body = serde_json::to_vec(&outcome).unwrap();
        if body.len() > MAX_RESULT {
            body = serde_json::to_vec(&Outcome::Failed {
                reason: Problem::TooLarge,
            })
            .unwrap();
        }
        // A retry with the same lease can never publish twice.
        for _ in 0..2 {
            let r = self
                .worker_request(RETURN, &task.lease, if stop.is_cancelled() { 1 } else { 5 })
                .header("content-type", "application/json")
                .body(body.clone())
                .send()
                .await;
            if stop.is_cancelled()
                || r.is_ok_and(|r| r.status().is_success() || r.status().is_client_error())
            {
                break;
            }
        }
    }
}
