//! The launcher authenticates the caller. This module owns job isolation and
//! adapts an interactive model to the same Run used by the Web UI.
use super::*;
mod exchange;
#[cfg(test)]
mod tests;
pub(super) use exchange::Exchange;

#[derive(Clone)]
struct Session {
    owner: String,
    exchange: Arc<Exchange>,
    request: V,
}

#[derive(Clone, Default)]
pub(crate) struct Sessions(Arc<Mutex<HashMap<String, Session>>>);

impl Sessions {
    fn get(&self, owner: &str, job: &str) -> Result<Session> {
        self.0
            .lock()
            .unwrap()
            .get(job)
            .filter(|s| s.owner == owner)
            .cloned()
            .ok_or_else(|| {
                missing("当前连接在此库中没有这个任务。请确认课程库，或重新用 course_list 查询。")
            })
    }
}

fn number(v: &V, default: usize, min: usize, max: usize) -> Result<usize> {
    if v.is_null() {
        return Ok(default);
    }
    v.as_u64()
        .and_then(|n| usize::try_from(n).ok())
        .filter(|n| (min..=max).contains(n))
        .ok_or_else(|| bad("页码或数量超出范围。"))
}

fn plan(item: &V, args: &V, allow_replace: bool) -> Result<V> {
    if rows(&item["transcript"]).is_empty() {
        return Err(bad("请先在课程导航获取字幕。"));
    }
    let old = &item["study"];
    let started = has_learning_content(old);
    let missing = courses::missing_sections(old);
    let lang = args["output_language"]
        .as_str()
        .or_else(|| old["output_language"].as_str().filter(|s| !s.is_empty()))
        .unwrap_or("zh-CN");
    let mode = args["mode"].as_str().unwrap_or("standard");
    let section = args["section"].as_str().unwrap_or("missing");
    if !matches!(mode, "faithful" | "standard")
        || !matches!(lang, "zh-CN" | "en" | "ja")
        || !matches!(
            section,
            "all" | "missing" | "guide" | "outline" | "detailed" | "high"
        )
    {
        return Err(bad("未知的生成模式、输出语言或材料栏目。"));
    }
    let section = match section {
        "missing" if !started => "all",
        "missing" if missing.is_empty() => return Err(conflict("学习地图已经完整。")),
        "all" | "missing" => section,
        _ if !started => return Err(bad("首次生成请使用 missing，从头完成学习地图。")),
        _ => section,
    };
    let replacing = match section {
        "all" => {
            started
                || ((!rows(&old["translated_transcript"]).is_empty()
                    || !string(&old["translated_title"]).is_empty())
                    && !cached(old, lang, &study_input(item)))
        }
        "missing" => false,
        _ => !missing.contains(&section),
    };
    let replace = allow_replace
        && args["replace_existing"] == true
        && args["section"] != "missing"
        && args.get("section").is_some();
    if replacing && !replace {
        return Err(conflict(
            "这会替换已有内容。必须由用户允许重做，并在指定栏目时明确传入 replace_existing=true。",
        ));
    }
    Ok(
        json!({"detail_level":mode, "output_language":lang, "section":section, "keep_existing":!replace}),
    )
}

impl Service {
    fn agent_list(&self, owner: &str, args: &V) -> Result<V> {
        let filter = args["state"].as_str().unwrap_or("pending");
        if !matches!(
            filter,
            "pending" | "active" | "all" | "partial" | "ready" | "complete" | "needs_subtitles"
        ) {
            return Err(bad("未知课程状态。"));
        }
        let query = string(&args["query"]).trim().to_lowercase();
        let limit = number(&args["limit"], 25, 1, 50)?;
        let offset = number(&args["offset"], 0, 0, usize::MAX)?;
        let (entries, unreadable) = {
            let mut library = self.lib.lock().unwrap();
            (library.study_catalog()?, library.errors.len())
        };
        let active = self.jobs.active_learning();
        let mut count = 0;
        let mut courses = vec![];
        for mut row in entries {
            if let Some((p, is_agent)) = active.iter().find(|(p, _)| row["id"] == p.item_id) {
                row["state"] = json!("active");
                row["progress"] = json!(p.progress);
                if *is_agent && self.learning.agents.get(owner, &p.job_id).is_ok() {
                    row["job_id"] = json!(p.job_id);
                }
            }
            if !match filter {
                "pending" => matches!(string(&row["state"]), "ready" | "partial"),
                "all" => true,
                _ => row["state"] == filter,
            } || (!query.is_empty()
                && !["title", "translated_title", "group", "collection"]
                    .iter()
                    .any(|k| string(&row[*k]).to_lowercase().contains(&query)))
            {
                continue;
            }
            if count >= offset && courses.len() < limit {
                row.as_object_mut().unwrap().remove("id");
                for key in ["title", "translated_title", "group", "collection"] {
                    if let Some(label) = row[key].as_str() {
                        row[key] = json!(cut(label, 240));
                    }
                }
                courses.push(row);
            }
            count += 1;
        }
        let next = (count > offset.saturating_add(limit)).then(|| offset + limit);
        Ok(
            json!({"courses":courses, "total":count, "next_offset":next, "unreadable_count":unreadable}),
        )
    }

    fn agent_start(&self, owner: &str, allow_replace: bool, args: &V) -> Result<String> {
        let item = self
            .lib
            .lock()
            .unwrap()
            .study_course(string(&args["course_ref"]))?;
        let request = plan(&item, args, allow_replace)?;
        let mut sessions = self.learning.agents.0.lock().unwrap();
        sessions.retain(|job, _| self.jobs.get(job).is_ok());
        let session = Session {
            owner: owner.into(),
            exchange: Default::default(),
            request: request.clone(),
        };
        let exchange = session.exchange.clone();
        let server = self.clone();
        let progress =
            self.jobs
                .submit_agent(string(&item["id"]), string(&item["instance_id"]), {
                    let item = item.clone();
                    move |ctx| async move {
                        let result = execute(
                            &server,
                            item,
                            Kind::Study,
                            request,
                            Some(ctx),
                            Some(exchange.clone()),
                        )
                        .await;
                        exchange.finish();
                        result.map(|_| ()).map_err(|e| {
                            e.1.as_str().unwrap_or("生成失败，请检查材料。").to_owned()
                        })
                    }
                })?;
        sessions.insert(progress.job_id.clone(), session);
        Ok(progress.job_id)
    }

    /// Only the native launcher or a mutually paired NAS can call this.
    /// Owner and grant are supplied by the launcher, never by the MCP client.
    pub async fn agent_tool(
        &self,
        owner: &str,
        allow_replace: bool,
        name: &str,
        args: V,
    ) -> Result<V> {
        if owner.len() != 32 || !owner.bytes().all(|b| b.is_ascii_hexdigit()) || !args.is_object() {
            return Err(bad("无效连接或参数。"));
        }
        if self.stop.is_cancelled() {
            return Err(conflict("课程服务已关闭。"));
        }
        let s = self.clone();
        let caller = owner.to_owned();
        let key = match name {
            "_ready" => return Ok(json!({"ready":true})),
            "course_list" => return blocking(move || s.agent_list(&caller, &args)).await,
            "course_start" => {
                let a = args.clone();
                blocking(move || s.agent_start(&caller, allow_replace, &a)).await?
            }
            "course_next" | "course_submit" | "course_status" | "course_cancel" => {
                string(&args["job_id"]).to_owned()
            }
            // Private lifecycle operation; not in the MCP or CLI allowlist.
            "_revoke" => {
                let mut sessions = self.learning.agents.0.lock().unwrap();
                sessions.retain(|key, session| {
                    if session.owner != owner {
                        return true;
                    }
                    let _ = self.jobs.cancel(key);
                    session.exchange.finish();
                    false
                });
                return Ok(json!({"revoked":true}));
            }
            _ => return Err(bad("不支持此工具。")),
        };
        let session = self.learning.agents.get(owner, &key)?;
        if name == "course_cancel" {
            self.jobs.cancel(&key)?;
        }
        if name == "course_submit" {
            session
                .exchange
                .submit(string(&args["step_id"]), args["answer"].clone())?;
        }
        let read_step = matches!(name, "course_start" | "course_submit" | "course_next");
        if read_step && matches!(self.jobs.get(&key)?.status.as_str(), "queued" | "running") {
            session.exchange.wait().await;
        }
        let progress = self.jobs.get(&key)?;
        let mut result = json!({"job_id":key,"status":progress.status,"progress":progress.progress,
            "phase":progress.phase,"message":progress.message, "mode":session.request["detail_level"],
            "section":session.request["section"], "output_language":session.request["output_language"],
            "saved":progress.status=="succeeded"});
        if let Some(err) = progress.error {
            result["error"] = json!(err)
        }
        if read_step && progress.status == "running" {
            let (page, expected) = if name == "course_next" {
                (
                    number(&args["page"], 0, 0, usize::MAX)?,
                    args["step_id"].as_str(),
                )
            } else {
                (0, None)
            };
            if let Some(step) = session.exchange.question(page, expected)? {
                result["step"] = step;
            }
        }
        Ok(result)
    }
}
