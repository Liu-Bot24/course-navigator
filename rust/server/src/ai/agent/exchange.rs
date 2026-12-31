//! One unanswered model request per job. The existing pipeline may spawn
//! concurrent blocks, but a conversational client sees one stable step at a time.
use super::*;
use std::time::Duration;
use tokio::sync::{oneshot, Notify};

const PAGE: usize = 7000;
const TIMEOUT: Duration = Duration::from_secs(30 * 60);

struct Question {
    step: String,
    task: &'static str,
    system: String,
    input: String,
    budget: usize,
    seen: usize,
    reply: oneshot::Sender<V>,
}
fn label(task: &str) -> Result<&'static str> {
    Ok(match task {
        "" => "context",
        "title_translation" => "title_translation",
        "guide" => "guide",
        "verify_language" => "verify_language",
        "subtitle_translation" => "subtitle_translation",
        "semantic_segmentation" => "semantic_segmentation",
        "interpretation" => "interpretation",
        "block_structure" => "block_structure",
        "block_language" => "block_language",
        "high_fidelity" => "high_fidelity",
        "outline" => "outline",
        _ => return Err(bad("不支持的学习步骤。")),
    })
}

fn validate(task: &str, v: &V) -> Result<()> {
    let text = |key: &str| !string(&v[key]).trim().is_empty();
    let valid = v.is_object()
        && match task {
            "context" => text("summary"),
            "title_translation" => text("translated_title"),
            "guide" => {
                text("one_line")
                    && GUIDE
                        .iter()
                        .all(|k| v[*k].as_array().is_some_and(|a| a.iter().all(V::is_string)))
                    && study::protect_guide(&V::Null, v).is_ok()
            }
            "subtitle_translation" => {
                !rows(&v["translated_transcript"]).is_empty()
                    && rows(&v["translated_transcript"]).iter().all(|r| {
                        r["start"].is_number()
                            && r["end"].is_number()
                            && num(&r["end"]) >= num(&r["start"])
                            && !string(&r["text"]).trim().is_empty()
                    })
            }
            "verify_language" => {
                !rows(&v["already_target_language"]).is_empty()
                    && rows(&v["already_target_language"])
                        .iter()
                        .all(V::is_boolean)
            }
            "semantic_segmentation" => {
                !rows(&v["blocks"]).is_empty()
                    && rows(&v["blocks"]).iter().all(|r| {
                        r["start"].is_number()
                            && r["end"].is_number()
                            && num(&r["end"]) > num(&r["start"])
                    })
            }
            "block_language" | "block_structure" => {
                text("title") && text("summary") && v["key_points"].is_array()
            }
            "interpretation" => text("detailed_notes"),
            "high_fidelity" => text("high_fidelity_text"),
            "outline" => {
                !rows(&v["outline"]).is_empty()
                    && blocks::valid_tree(rows(&v["outline"]), &mut Default::default())
            }
            _ => false,
        };
    if valid {
        Ok(())
    } else {
        Err(bad(&format!("{task} 返回字段缺失、格式有误或正文为空。请按当前步骤的 JSON 要求修正后重新提交，本步未前进。")))
    }
}

#[derive(Default)]
pub(in crate::ai) struct Exchange {
    serial: tokio::sync::Mutex<()>,
    pending: Mutex<Option<Question>>,
    changed: Notify,
}

impl Exchange {
    pub(in crate::ai) async fn ask(
        &self,
        token: &CancellationToken,
        task: &str,
        system: String,
        input: String,
        budget: usize,
    ) -> Result<V> {
        let task = label(task)?;
        let _slot = tokio::select! {
            guard = self.serial.lock() => guard,
            _ = token.cancelled() => return Err(bad("任务已取消。")),
        };
        check(token)?;
        let (reply, received) = oneshot::channel();
        *self.pending.lock().unwrap() = Some(Question {
            step: navigator_core::id(),
            task,
            system,
            input,
            budget,
            reply,
            seen: 0,
        });
        self.changed.notify_waiters();
        let value = tokio::select! {
            v = received => v.map_err(|_| bad("任务已结束。")),
            _ = token.cancelled() => Err(bad("任务已取消。")),
            _ = tokio::time::sleep(TIMEOUT) => {
                // Some stages deliberately tolerate provider errors. Cancellation
                // must instead stop the whole run, never save a fallback.
                token.cancel();
                Err(bad("Agent 超时，已取消。"))
            }
        };
        self.pending.lock().unwrap().take();
        check(token)?;
        value
    }

    pub(super) fn finish(&self) {
        self.pending.lock().unwrap().take();
        self.changed.notify_waiters();
    }

    pub(super) async fn wait(&self) {
        let event = self.changed.notified();
        if self.pending.lock().unwrap().is_none() {
            let _ = tokio::time::timeout(Duration::from_millis(400), event).await;
        }
    }

    pub(super) fn question(&self, page: usize, expected: Option<&str>) -> Result<Option<V>> {
        let mut lock = self.pending.lock().unwrap();
        let Some(q) = lock.as_mut().filter(|q| !q.reply.is_closed()) else {
            return Ok(None);
        };
        if expected.is_some_and(|id| id != q.step) || (page > 0 && expected.is_none()) {
            return Err(conflict("步骤已变，请从 course_next 的第一页继续。"));
        }
        let count = q.input.chars().count().max(1).div_ceil(PAGE);
        if page >= count || page > q.seen {
            return Err(bad("请按顺序读取当前步骤的所有页，页码从 0 开始。"));
        }
        q.seen = q.seen.max(page + 1);
        let mut out = json!({
            "step_id":q.step, "task":q.task, "page":page, "pages":count,
            "input": q.input.chars().skip(page*PAGE).take(PAGE).collect::<String>(),
            "suggested_max_tokens":q.budget,
        });
        if page == 0 {
            out["instructions"] = json!(q.system)
        }
        if page + 1 < count {
            out["next_page"] = json!(page + 1)
        }
        Ok(Some(out))
    }

    pub(super) fn submit(&self, step: &str, value: V) -> Result<()> {
        let mut lock = self.pending.lock().unwrap();
        let q = lock
            .as_ref()
            .filter(|q| q.step == step && !q.reply.is_closed())
            .ok_or_else(|| conflict("本步已提交或编号不符。请调用 course_next 取得当前步骤。"))?;
        if q.seen == 0 || q.seen * PAGE < q.input.chars().count() {
            return Err(bad("本步还有未读内容，请先用 course_next 读取剩余页。"));
        }
        validate(q.task, &value)?;
        lock.take()
            .unwrap()
            .reply
            .send(value)
            .map_err(|_| conflict("任务已结束。"))
    }
}
