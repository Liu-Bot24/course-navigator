//! Model-backed generation. Templates use positional format arguments so braces
//! in course data and model output are never interpreted as instructions.
use super::*;
use navigator_core::inputs::{compact, dumps, study_input};
use tokio_util::sync::CancellationToken;
macro_rules! prompt {
    ($name:literal $(,$arg:expr)* $(,)?) => { format!(include_str!(concat!("prompts/",$name,".txt")) $(,$arg)*) };
}
pub(super) mod transport;
use transport::Provider;

fn rows(v: &V) -> &[V] {
    v.as_array().map_or(&[], Vec::as_slice)
}
fn num(v: &V) -> f64 {
    v.as_f64().unwrap_or_default()
}
fn cut(s: &str, len: usize) -> String {
    s.chars().take(len).collect()
}
fn check(token: &CancellationToken) -> Result<()> {
    if token.is_cancelled() {
        Err(bad("AI task was cancelled"))
    } else {
        Ok(())
    }
}

mod asr;
mod blocks;
#[cfg(feature = "test-runner")]
mod fixture;
mod ranges;
mod search;
mod study;
mod translation;
use futures_util::{stream, StreamExt};
use jobs::{Context, Kind};
use navigator_core::conflict;
use std::collections::HashMap;

type Gate = tokio::sync::Mutex<()>;
#[derive(Default, Clone)]
pub(super) struct Learning {
    locks: Arc<Mutex<HashMap<String, std::sync::Weak<Gate>>>>,
    drafts: Arc<Mutex<HashMap<String, Draft>>>,
}
struct Draft {
    instance: V,
    fingerprint: String,
    old: V,
    study: V,
}
impl Learning {
    fn gate(&self, id: &str) -> Arc<Gate> {
        let mut locks = self.locks.lock().unwrap();
        locks.retain(|_, v| v.strong_count() > 0);
        if let Some(g) = locks.get(id).and_then(|v| v.upgrade()) {
            return g;
        }
        let gate = Arc::new(Gate::default());
        locks.insert(id.into(), Arc::downgrade(&gate));
        gate
    }
    pub fn overlay(&self, v: &V) -> Option<V> {
        let drafts = self.drafts.lock().unwrap();
        let d = drafts.get(string(&v["id"]))?;
        if v["instance_id"] != d.instance || v["study"] != d.old || study_input(v) != d.fingerprint
        {
            return None;
        }
        let mut value = v.clone();
        value["study"] = d.study.clone();
        Some(value)
    }
    pub fn overlays(&self, lib: &mut Library) -> HashMap<String, V> {
        let ids: Vec<_> = self.drafts.lock().unwrap().keys().cloned().collect();
        ids.into_iter()
            .filter_map(|id| {
                let v = lib.get(&id).ok()?;
                Some((id, self.overlay(&v)?))
            })
            .collect()
    }
}
struct Run<'a> {
    service: &'a Service,
    item: Arc<V>,
    req: V,
    model: V,
    ctx: Option<Context>,
    token: CancellationToken,
    fingerprint: String,
}
impl Drop for Run<'_> {
    fn drop(&mut self) {
        self.service
            .learning
            .drafts
            .lock()
            .unwrap()
            .remove(string(&self.item["id"]));
    }
}
const GUIDE: [&str; 5] = [
    "prerequisites",
    "thought_prompts",
    "review_suggestions",
    "beginner_focus",
    "experienced_guidance",
];
fn cached(study: &V, output: &str, hash: &str) -> bool {
    study["output_language"] == output
        && study["generation_version"] == 3
        && study["input_fingerprint"] == hash
}
fn usable(s: &V, output: &str, hash: &str) -> bool {
    if s.is_null() {
        return false;
    }
    if !s["generation_version"].is_null() || !s["input_fingerprint"].is_null() {
        return s["learning_complete"] == true
            && s["outline_pending"] != true
            && cached(s, output, hash);
    }
    if s["output_language"]
        .as_str()
        .is_some_and(|lang| !lang.is_empty() && lang != output)
    {
        return false;
    }
    has_learning_content(s)
}
// An old introduction can be worth preserving even when it is no longer
// eligible for reuse in the requested language.
fn has_learning_content(s: &V) -> bool {
    static PLACEHOLDER: std::sync::LazyLock<regex::Regex> = std::sync::LazyLock::new(|| {
        regex::Regex::new(r"(?s)^(?:.+ (?:已更新标题译文。|正在翻译字幕\.\.\.|已生成字幕译文。|暂时没有可用字幕。)|No transcript is available for .+ yet\.)$").unwrap()
    });
    let line = string(&s["one_line"]).trim();
    (!line.is_empty() && !PLACEHOLDER.is_match(line))
        || GUIDE
            .into_iter()
            .chain(["time_map", "outline"])
            .any(|k| !rows(&s[k]).is_empty())
        || ["detailed_notes", "high_fidelity_text"]
            .iter()
            .any(|k| !string(&s[*k]).trim().is_empty())
}
fn empty_study(line: &str) -> V {
    let mut s = json!({
        "one_line":line, "time_map":[], "outline":[], "detailed_notes":"", "high_fidelity_text":"",
        "translated_transcript":[], "translated_title":null, "context_summary":null,
        "input_fingerprint":null,"generation_version":null,"output_language":null,
        "learning_complete":false,"outline_pending":false,"translation_complete":false
    });
    for k in GUIDE {
        s[k] = json!([])
    }
    s
}
impl Run<'_> {
    fn output(&self) -> &str {
        string(&self.req["output_language"])
    }
    fn target(&self) -> &str {
        match self.output() {
            "zh-CN" => "Simplified Chinese",
            "ja" => "Japanese",
            _ => "English",
        }
    }
    fn title(&self) -> &str {
        string(&self.item["title"])
    }
    fn lines(&self) -> &[V] {
        rows(&self.item["transcript"])
    }
    fn provider(&self, roles: &[&str]) -> Option<Provider> {
        roles.iter().find_map(|r| {
            Provider::find(
                &self.model,
                string(&self.model[format!("{r}_model_id")]),
                &self.token,
                &self.service.environment(),
            )
        })
    }
    fn progress(&self, n: u8, phase: &str, msg: &str) -> Result<()> {
        check(&self.token)?;
        if let Some(c) = &self.ctx {
            c.progress(n, phase, msg)
        }
        Ok(())
    }
    fn publish(&self, study: &V) -> Result<()> {
        if self.ctx.is_none() {
            return Ok(());
        }
        check(&self.token)?;
        let id = string(&self.item["id"]);
        let mut lib = self.service.lib.lock().unwrap();
        let current = lib.get(id)?;
        if self.item["instance_id"] != current["instance_id"]
            || study_input(&current) != self.fingerprint
            || current["study"] != self.item["study"]
        {
            return Err(conflict(
                "Course changed during generation; discard the draft and try again",
            ));
        }
        self.service.learning.drafts.lock().unwrap().insert(
            id.into(),
            Draft {
                instance: self.item["instance_id"].clone(),
                fingerprint: self.fingerprint.clone(),
                old: self.item["study"].clone(),
                study: study.clone(),
            },
        );
        Ok(())
    }
    fn stamp(&self, mut s: V, learning: bool) -> V {
        s["output_language"] = self.req["output_language"].clone();
        s["generation_version"] = json!(3);
        s["input_fingerprint"] = json!(self.fingerprint);
        s["learning_complete"] = json!(learning && s["outline_pending"] != true);
        s
    }
}
pub(super) async fn handle(s: Service, id: &str, route: &str, mut req: V) -> Result<V> {
    let item = s.lib.lock().unwrap().get(id)?;
    if route != "asr-correction-jobs" && req["detail_level"].is_null() {
        req["detail_level"] =
            s.settings.lock().unwrap().public("model")["study_detail_level"].clone()
    }
    let kind = match route {
        "asr-correction-jobs" => {
            asr::prepare(&s, &item, &mut req)?;
            Kind::Correction
        }
        "translation-jobs" => {
            if rows(&item["transcript"]).is_empty() {
                return Err(bad("请先提取字幕，再翻译字幕"));
            }
            Kind::Translation
        }
        _ => Kind::Study,
    };
    if route == "study" {
        return execute(&s, item, kind, req, None).await;
    }
    let jobs = s.jobs.clone();
    let instance = item["instance_id"].clone();
    Ok(json!(jobs.submit(
        kind,
        id,
        string(&instance),
        move |ctx| async move {
            execute(&s, item, kind, req, Some(ctx))
                .await
                .map(|_| ())
                .map_err(|e| {
                    e.1.as_str()
                        .map(str::to_owned)
                        .unwrap_or_else(|| e.1.to_string())
                })
        }
    )?))
}
async fn execute(
    s: &Service,
    expected: Arc<V>,
    kind: Kind,
    req: V,
    ctx: Option<Context>,
) -> Result<V> {
    let id = string(&expected["id"]);
    let token = ctx
        .as_ref()
        .map(|c| c.token.clone())
        .unwrap_or_else(|| s.stop.child_token());
    let _lock = tokio::select! {
        g = s.learning.gate(id).lock_owned() => g,
        _ = token.cancelled() => return Err(bad("AI task was cancelled")),
    };
    let item = s.lib.lock().unwrap().get(id)?;
    if item["instance_id"] != expected["instance_id"] {
        return Err(conflict(
            "Course was deleted or replaced before this job started",
        ));
    }
    let (model, _) = s.settings.lock().unwrap().generation();
    let fingerprint = study_input(&item);
    let run = Run {
        service: s,
        item,
        req,
        model,
        ctx,
        token,
        fingerprint,
    };
    let study = match kind {
        Kind::Translation => run.translation().await?,
        Kind::Study => run.study().await?,
        Kind::Correction => return run.correction(&expected).await,
        _ => unreachable!(),
    };
    check(&run.token)?;
    let mut lib = s.lib.lock().unwrap();
    let study = lib.models.validate("StudyMaterial", &study)?;
    let mut write = || {
        let result = lib.update(
            &run.item,
            json!({"study":study}),
            Some(|v| json!(study_input(v))),
        );
        #[cfg(feature = "test-runner")]
        if result.is_ok() {
            if let Some(f) = fake::runner() {
                f.observe_write(id)
            }
        }
        result
    };
    if let Some(c) = &run.ctx {
        let status = if kind == Kind::Study && study["outline_pending"] == true {
            Some((
                "partial",
                "大纲未生成，其他学习材料已保存。可单独重新生成大纲。",
            ))
        } else if kind == Kind::Study && run.req["section"] != "all" {
            Some(("complete", "学习材料局部已更新"))
        } else {
            None
        };
        c.publish_with_status(write, status)?;
    } else {
        write()?;
    }
    Ok(study)
}

fn list(v: &V) -> &[V] {
    if v.is_null() {
        &[]
    } else {
        v.as_array()
            .map_or_else(|| std::slice::from_ref(v), Vec::as_slice)
    }
}

#[cfg(test)]
mod tests;
