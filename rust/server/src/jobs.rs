//! Admission counts both running jobs and jobs physically in the queue.
//! Dispatch only runnable keys, so waiting for a course never occupies a worker.
use navigator_core::{id, missing, now, Error, Result};
use serde::{Deserialize, Serialize};
use serde_json::json;
use std::{
    collections::{HashMap, VecDeque},
    future::Future,
    pin::Pin,
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};
use tokio::sync::Notify;
use tokio_util::sync::CancellationToken;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Kind {
    Study,
    Translation,
    Correction,
    Download,
    Extract,
}
#[derive(Clone, Serialize, Deserialize, Debug)]
pub struct Progress {
    pub job_id: String,
    pub item_id: String,
    pub status: String,
    pub progress: u8,
    pub phase: String,
    pub message: String,
    pub error: Option<String>,
    pub started_at: Option<String>,
    pub updated_at: Option<String>,
}
impl Kind {
    fn pool(self) -> Self {
        match self {
            Self::Translation | Self::Correction => Self::Study,
            _ => self,
        }
    }
    fn queued(self) -> String {
        match self {
            Self::Study => "已加入后台生成队列".into(),
            Self::Translation => "已加入字幕翻译队列".into(),
            Self::Correction => "已加入 ASR 校正队列".into(),
            _ => format!("已加入{}队列", self.name()),
        }
    }

    fn done(self) -> &'static str {
        match self {
            Kind::Download => "视频缓存完成",
            Kind::Extract => "字幕已提取",
            Self::Study => "学习材料已生成",
            Self::Translation => "字幕译文已生成",
            Self::Correction => "ASR 校正建议已生成",
        }
    }
    fn name(self) -> &'static str {
        match self {
            Kind::Download => "视频缓存",
            Kind::Extract => "字幕提取",
            Self::Study => "学习地图生成",
            Self::Translation => "字幕翻译",
            Self::Correction => "ASR 校正",
        }
    }
}
impl Progress {
    fn stage(&mut self, status: &str, message: &str) {
        self.status = status.into();
        self.phase = status.into();
        self.message = message.into();
        self.updated_at = Some(now());
    }
}
#[derive(Clone)]
pub struct Context {
    pub token: CancellationToken,
    id: String,
    jobs: Jobs,
}
impl Context {
    pub(crate) fn id(&self) -> &str {
        &self.id
    }
    pub(crate) fn publish_result(&self, v: serde_json::Value) -> Result<()> {
        let mut state = self.jobs.inner.lock().unwrap();
        if self.token.is_cancelled() {
            return Err(navigator_core::bad("Operation was cancelled"));
        }
        let j = state.jobs.get_mut(&self.id).unwrap();
        j.result = Some(v);
        j.progress.stage("succeeded", j.kind.done());
        j.progress.phase = "complete".into();
        j.progress.progress = 100;
        Ok(())
    }

    pub(crate) fn bind(&self, item: &serde_json::Value) -> Result<()> {
        let mut state = self.jobs.inner.lock().unwrap();
        let job = state.jobs.get_mut(&self.id).unwrap();
        let instance = navigator_core::string(&item["instance_id"]);
        if !job.instance.is_empty() && job.instance != instance {
            return Err(navigator_core::conflict(
                "Course was replaced while the extraction waited in the queue",
            ));
        }
        job.instance = instance.into();
        job.progress.item_id = navigator_core::string(&item["id"]).into();
        Ok(())
    }
    // Caller already holds the library lock. Serialize publication with cancel.
    pub(crate) fn publish<T>(&self, write: impl FnOnce() -> Result<T>) -> Result<T> {
        self.publish_with_status(write, None)
    }
    pub(crate) fn publish_with_status<T>(
        &self,
        write: impl FnOnce() -> Result<T>,
        status: Option<(&str, &str)>,
    ) -> Result<T> {
        let mut state = self.jobs.inner.lock().unwrap();
        if self.token.is_cancelled() {
            return Err(navigator_core::bad("Operation was cancelled"));
        }
        let result = write()?;
        let job = state.jobs.get_mut(&self.id).unwrap();
        let (phase, message) = status.unwrap_or(("complete", job.kind.done()));
        job.progress.stage("succeeded", message);
        job.progress.phase = phase.into();
        job.progress.progress = 100;
        Ok(result)
    }
    pub fn progress(&self, n: u8, phase: &str, message: &str) {
        let mut state = self.jobs.inner.lock().unwrap();
        if let Some(job) = state.jobs.get_mut(&self.id) {
            if job.progress.status == "running" {
                job.progress.progress = n.min(100);
                job.progress.phase = phase.into();
                job.progress.message = message.into();
                job.progress.updated_at = Some(now());
            }
        }
    }
}
type Work = Box<
    dyn FnOnce(Context) -> Pin<Box<dyn Future<Output = std::result::Result<(), String>> + Send>>
        + Send,
>;
struct Job {
    kind: Kind,
    agent: bool,
    progress: Progress,
    instance: String,
    source: Option<String>,
    token: CancellationToken,
    result: Option<serde_json::Value>,
    work: Option<Work>,
}
#[derive(Default)]
struct State {
    jobs: HashMap<String, Job>,
    pending: VecDeque<String>,
    running: Vec<String>,
    done: VecDeque<(Instant, String)>,
    closed: bool,
}
impl State {
    fn prune(&mut self) {
        let retained = 200;
        while self.done.len() > retained
            || self
                .done
                .front()
                .is_some_and(|(at, _)| at.elapsed() > Duration::from_secs(3600))
        {
            let (_, id) = self.done.pop_front().unwrap();
            self.jobs.remove(&id);
        }
    }
    fn dispatch(&mut self, jobs: Jobs) {
        while !self.closed {
            let Some(i) = self.pending.iter().position(|key| {
                let job = &self.jobs[key];
                let active = self.running.iter().map(|k| &self.jobs[k]);
                !active.clone().any(|j| {
                    job.kind.pool() == Kind::Study
                        && j.kind.pool() == Kind::Study
                        && j.progress.item_id == job.progress.item_id
                    // A conversation may wait for the user or another tool. Keep
                    // the existing API workers available for other courses.
                }) && active
                    .filter(|j| j.agent == job.agent && j.kind.pool() == job.kind.pool())
                    .count()
                    < if job.kind.pool() == Kind::Study { 2 } else { 1 }
            }) else {
                break;
            };
            let key = self.pending.remove(i).unwrap();
            if self.jobs[&key].token.is_cancelled() {
                self.done.push_back((Instant::now(), key));
                continue;
            }
            self.running.push(key.clone());
            let job = self.jobs.get_mut(&key).unwrap();
            job.progress.started_at = Some(now());
            job.progress.stage("running", "任务进行中");
            let ctx = Context {
                token: job.token.clone(),
                id: key.clone(),
                jobs: jobs.clone(),
            };
            let f = job.work.take().unwrap();
            let owner = jobs.clone();
            tokio::spawn(async move {
                let cancel = ctx.token.clone();
                let mut worker = tokio::spawn(async move { f(ctx).await });
                let result = tokio::select! {
                    finished=&mut worker=>finished,
                    _=cancel.cancelled()=>{
                        match tokio::time::timeout(Duration::from_secs(3),&mut worker).await{
                            Ok(finished)=>finished,
                            Err(_)=>{worker.abort();worker.await}
                        }
                    }
                }
                .unwrap_or_else(|_| Err("任务执行失败".into()));
                owner.finish(key, result);
            });
        }
    }
    fn cancel(&mut self, key: &str) -> Result<Progress> {
        let job = self
            .jobs
            .get_mut(key)
            .ok_or_else(|| missing("Study job not found"))?;
        match job.progress.status.as_str() {
            "queued" => {
                job.token.cancel();
                job.work.take();
                // Keep a lightweight queue entry until the executor reaches it.
                // Cancelling a queued task must not bypass global admission.
                job.progress
                    .stage("cancelled", &format!("{}已取消", job.kind.name()));
                job.progress.progress = 100;
            }
            "running" => {
                job.token.cancel();
                job.progress
                    .stage("cancelling", &format!("正在取消{}", job.kind.name()));
            }
            _ => (),
        }
        Ok(job.progress.clone())
    }
}
#[derive(Default, Clone)]
pub struct Jobs {
    inner: Arc<Mutex<State>>,
    drain: Arc<Notify>,
}
impl Jobs {
    pub(crate) fn result(&self, key: &str) -> Result<serde_json::Value> {
        let mut state = self.inner.lock().unwrap();
        state.prune();
        state
            .jobs
            .get(key)
            .and_then(|j| j.result.clone())
            .ok_or_else(|| missing("ASR correction result not found"))
    }

    pub fn submit<F, Fut>(
        &self,
        kind: Kind,
        item: &str,
        instance: &str,
        work: F,
    ) -> Result<Progress>
    where
        F: FnOnce(Context) -> Fut + Send + 'static,
        Fut: Future<Output = std::result::Result<(), String>> + Send + 'static,
    {
        self.submit_with_source(kind, item, instance, None, false, work)
    }

    pub(crate) fn submit_agent<F, Fut>(
        &self,
        item: &str,
        instance: &str,
        work: F,
    ) -> Result<Progress>
    where
        F: FnOnce(Context) -> Fut + Send + 'static,
        Fut: Future<Output = std::result::Result<(), String>> + Send + 'static,
    {
        self.submit_with_source(Kind::Study, item, instance, None, true, work)
    }

    /// Lightweight observation for already-open web tabs. No model inputs,
    /// course contents, permissions or per-agent profile identifiers.
    pub(crate) fn agent_jobs(&self) -> serde_json::Value {
        let state = self.inner.lock().unwrap();
        let active: Vec<_> = state
            .running
            .iter()
            .chain(&state.pending)
            .filter_map(|k| state.jobs.get(k))
            .filter(|j| j.agent && !j.token.is_cancelled() && j.progress.status != "succeeded")
            .map(|j| &j.progress)
            .collect();
        let mut saved = std::collections::BTreeMap::new();
        for (_, key) in &state.done {
            if let Some(j) = state
                .jobs
                .get(key)
                .filter(|j| j.agent && j.progress.status == "succeeded")
            {
                saved.insert(&j.progress.item_id, key);
            }
        }
        serde_json::json!({"active":active,"saved":saved})
    }

    pub(crate) fn active_learning(&self) -> Vec<(Progress, bool)> {
        let state = self.inner.lock().unwrap();
        state
            .running
            .iter()
            .chain(&state.pending)
            .filter_map(|id| {
                let j = &state.jobs[id];
                (j.kind.pool() == Kind::Study && !j.token.is_cancelled())
                    .then(|| (j.progress.clone(), j.agent))
            })
            .collect()
    }

    pub(crate) fn submit_extract<F, Fut>(
        &self,
        item: &str,
        instance: &str,
        source: &str,
        work: F,
    ) -> Result<Progress>
    where
        F: FnOnce(Context) -> Fut + Send + 'static,
        Fut: Future<Output = std::result::Result<(), String>> + Send + 'static,
    {
        self.submit_with_source(Kind::Extract, item, instance, Some(source), false, work)
    }

    fn submit_with_source<F, Fut>(
        &self,
        kind: Kind,
        item: &str,
        instance: &str,
        source: Option<&str>,
        agent: bool,
        work: F,
    ) -> Result<Progress>
    where
        F: FnOnce(Context) -> Fut + Send + 'static,
        Fut: Future<Output = std::result::Result<(), String>> + Send + 'static,
    {
        let mut state = self.inner.lock().unwrap();
        state.prune();
        if state.closed {
            return Err(Error(503, json!("服务正在退出，请稍后重试。")));
        }
        if kind.pool() == Kind::Study
            && state.running.iter().chain(&state.pending).any(|id| {
                let j = &state.jobs[id];
                (agent || j.agent)
                    && j.kind.pool() == Kind::Study
                    && j.progress.item_id == item
                    && !j.token.is_cancelled()
            })
        {
            return Err(navigator_core::conflict(
                "这门课已有任务在处理，请先查看进度。",
            ));
        }
        let limit = 64;
        if state.pending.len() + state.running.len() >= limit {
            return Err(Error(429, json!("后台任务队列已满，请等待已有任务完成。")));
        }
        let key = id();
        let progress = Progress {
            job_id: key.clone(),
            item_id: item.into(),
            status: "queued".into(),
            progress: 0,
            phase: "queued".into(),
            message: kind.queued(),
            error: None,
            started_at: Some(now()),
            updated_at: Some(now()),
        };
        state.jobs.insert(
            key.clone(),
            Job {
                kind,
                agent,
                progress: progress.clone(),
                instance: instance.into(),
                source: source.map(str::to_owned),
                token: CancellationToken::new(),
                result: None,
                work: Some(Box::new(move |ctx| Box::pin(work(ctx)))),
            },
        );
        state.pending.push_back(key);
        state.dispatch(self.clone());
        Ok(progress)
    }
    fn finish(&self, key: String, result: std::result::Result<(), String>) {
        let mut state = self.inner.lock().unwrap();
        state.running.retain(|k| k != &key);
        let job = state.jobs.get_mut(&key).unwrap();
        let p = &mut job.progress;
        p.progress = 100;
        if job.token.is_cancelled() {
            p.stage("cancelled", &format!("{}已取消", job.kind.name()));
        } else if let Err(e) = result {
            let desktop = p.phase == "desktop_asr";
            p.stage(
                "failed",
                &format!(
                    "{}失败",
                    if job.kind == Kind::Study {
                        "学习材料生成"
                    } else {
                        job.kind.name()
                    }
                ),
            );
            if desktop {
                p.phase = "desktop_asr".into();
            }
            p.error = Some(e);
        } else if p.status != "succeeded" {
            p.stage("succeeded", job.kind.done());
            p.phase = "complete".into();
        }
        let item = p.item_id.clone();
        let study_pool = job.kind.pool() == Kind::Study;
        state.done.push_back((Instant::now(), key));
        state.prune();
        if study_pool {
            let (mut others, same): (VecDeque<_>, VecDeque<_>) = std::mem::take(&mut state.pending)
                .into_iter()
                .partition(|k| {
                    let job = &state.jobs[k];
                    job.kind.pool() != Kind::Study || job.progress.item_id != item
                });
            others.extend(same);
            state.pending = others;
        }
        state.dispatch(self.clone());
        if state.running.is_empty() {
            self.drain.notify_waiters();
        }
    }
    pub fn get(&self, key: &str) -> Result<Progress> {
        let mut s = self.inner.lock().unwrap();
        s.prune();
        s.jobs
            .get(key)
            .map(|j| j.progress.clone())
            .ok_or_else(|| missing("Study job not found"))
    }
    pub fn cancel(&self, key: &str) -> Result<Progress> {
        self.inner.lock().unwrap().cancel(key)
    }
    pub fn invalidate(&self, item: &str, instance: &str, source: &str) {
        let mut s = self.inner.lock().unwrap();
        let targets: Vec<_> = s
            .jobs
            .iter()
            .filter(|(_, j)| {
                (j.progress.item_id == item && j.instance == instance)
                    || j.source.as_deref() == Some(source)
            })
            .map(|(k, _)| k.clone())
            .collect();
        for key in targets {
            let _ = s.cancel(&key);
        }
    }
    pub async fn shutdown(&self) {
        let notified = self.drain.notified();
        {
            let mut s = self.inner.lock().unwrap();
            s.closed = true;
            let keys: Vec<_> = s.pending.iter().chain(s.running.iter()).cloned().collect();
            for key in keys {
                let _ = s.cancel(&key);
            }
            while let Some(id) = s.pending.pop_front() {
                s.done.push_back((Instant::now(), id));
            }
            if s.running.is_empty() {
                return;
            }
        }
        notified.await;
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    async fn wait(c: Context) -> std::result::Result<(), String> {
        c.progress(42, "test", "模拟任务");
        c.token.cancelled().await;
        Ok(())
    }
    #[tokio::test]
    async fn concurrency_capacity_shutdown() {
        let jobs = Jobs::default();
        let submit = |kind, id: &str| jobs.submit(kind, id, "original", wait);
        let a = submit(Kind::Study, "a").unwrap();
        let b = submit(Kind::Study, "a").unwrap();
        let c = submit(Kind::Study, "b").unwrap();
        let d = submit(Kind::Study, "c").unwrap();
        for kind in [Kind::Extract, Kind::Download] {
            let x = submit(kind, &format!("{kind:?}")).unwrap();
            let y = submit(kind, "y").unwrap();
            assert_eq!(jobs.get(&x.job_id).unwrap().status, "running");
            assert_eq!(jobs.get(&y.job_id).unwrap().status, "queued");
        }
        tokio::task::yield_now().await;
        assert_eq!(jobs.get(&b.job_id).unwrap().status, "queued");
        assert_eq!(jobs.get(&c.job_id).unwrap().status, "running");
        assert_eq!(jobs.get(&d.job_id).unwrap().status, "queued");
        for _ in 8..64 {
            submit(Kind::Study, "c").unwrap();
        }
        assert_eq!(submit(Kind::Study, "a").unwrap_err().0, 429);
        assert_eq!(jobs.cancel(&b.job_id).unwrap().status, "cancelled");
        assert_eq!(submit(Kind::Study, "c").unwrap_err().0, 429);
        assert_eq!(jobs.cancel(&a.job_id).unwrap().status, "cancelling");
        jobs.shutdown().await;
        assert_eq!(jobs.get(&a.job_id).unwrap().status, "cancelled");
        assert_eq!(submit(Kind::Study, "a").unwrap_err().0, 503);
    }
    #[tokio::test]
    async fn cancelled_tail_counts_until_the_worker_reaches_it() {
        for kind in [Kind::Download, Kind::Extract] {
            let j = Jobs::default();
            let head = j.submit(kind, "a", "x", wait).unwrap();
            for _ in 1..64 {
                let tail = j.submit(kind, "a", "x", wait).unwrap();
                assert_eq!(j.cancel(&tail.job_id).unwrap().status, "cancelled");
            }
            assert_eq!(j.submit(kind, "b", "x", wait).unwrap_err().0, 429);
            j.cancel(&head.job_id).unwrap();
            while j.get(&head.job_id).unwrap().status != "cancelled" {
                tokio::task::yield_now().await;
            }
            j.submit(kind, "b", "x", wait).unwrap();
            j.shutdown().await;
        }
    }
    #[tokio::test]
    async fn failures_release_slot_and_retention_is_bounded() {
        let j = Jobs::default();
        let first = j
            .submit(Kind::Study, "a", "x", |_| async { Err("failed".into()) })
            .unwrap();
        for _ in 0..201 {
            let p = j
                .submit(Kind::Study, "a", "x", |_| async { Ok(()) })
                .unwrap();
            while j.get(&p.job_id).unwrap().status != "succeeded" {
                tokio::task::yield_now().await;
            }
        }
        assert_eq!(j.get(&first.job_id).unwrap_err().0, 404);
        j.shutdown().await;
    }
}
