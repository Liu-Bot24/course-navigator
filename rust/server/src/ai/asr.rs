use super::*;
use std::collections::{BTreeSet, HashSet};
use unicode_casefold::UnicodeCaseFold;
pub(super) fn prepare(s: &Service, item: &V, req: &mut V) -> Result<()> {
    let source = if req["transcript"].is_null() {
        &item["transcript"]
    } else {
        &req["transcript"]
    };
    if rows(source).is_empty() {
        return Err(bad("请先提取字幕，再校正 ASR"));
    }
    req["transcript"] = courses::transcript(source)?;
    let (models, saved) = s.settings.lock().unwrap().generation();
    let id = if string(&req["model_id"]).is_empty() {
        string(&models["asr_model_id"])
    } else {
        string(&req["model_id"])
    }
    .trim();
    if Provider::find(&models, id, &s.stop, &s.environment()).is_none() {
        return Err(bad("请先为 ASR 校正配置可用模型"));
    }
    req["model_id"] = json!(id);
    if req["min_confidence"].is_null() {
        req["min_confidence"] = saved["min_confidence"].clone()
    }
    let config = &mut req["search"];
    if config["enabled"] == true {
        let provider = string(&config["provider"]);
        let service = &saved[provider];
        let endpoint = |c: &V| navigator_core::settings::endpoint(provider, string(&c["base_url"]));
        if string(&config["api_key"]).is_empty()
            && !string(&config["base_url"]).is_empty()
            && endpoint(config) != endpoint(service)
        {
            return Err(bad("搜索服务地址已更改，请重新填写该服务的 API Key。"));
        }
        for key in ["api_key", "base_url"] {
            if string(&config[key]).is_empty() {
                config[key] = service[key].clone()
            }
        }
    }
    Ok(())
}
pub(super) fn field<'a>(v: &'a V, keys: &[&str]) -> &'a str {
    keys.iter()
        .map(|k| string(&v[*k]))
        .find(|s| !s.is_empty())
        .unwrap_or("")
        .trim()
}
pub(super) fn confidence(v: &V) -> f64 {
    let x = v
        .as_f64()
        .or_else(|| string(v).trim().parse().ok())
        .unwrap_or_default();
    if x > 1. && x <= 100. {
        x / 100.
    } else if !x.is_finite() {
        0.
    } else {
        x.clamp(0., 1.)
    }
}
fn integer(v: &V) -> Option<i64> {
    v.as_i64()
        .or_else(|| v.as_f64().map(|x| x as i64))
        .or_else(|| string(v).trim().parse().ok())
}
pub(super) fn fold(s: &str) -> String {
    s.case_fold().collect()
}
pub(super) fn truncate(s: &str, limit: usize) -> String {
    if s.chars().count() > limit {
        format!("{}\n...truncated...", cut(s, limit))
    } else {
        s.into()
    }
}
pub(super) fn context(item: &V) -> V {
    let m = &item["metadata"];
    let mut v = json!({});
    for k in [
        "title",
        "collection_group_title",
        "collection_title",
        "source_url",
        "duration",
    ] {
        v[k] = item[k].clone()
    }
    if m.is_object() {
        v["metadata_title"] = m["title"].clone();
        for k in [
            "uploader",
            "channel",
            "creator",
            "webpage_url",
            "extractor",
            "language",
            "playlist_title",
            "playlist_index",
            "subtitles",
            "automatic_captions",
        ] {
            v[k] = m[k].clone()
        }
        if num(&m["duration"]) != 0. {
            v["duration"] = m["duration"].clone()
        }
        let desc = string(&m["description"]).trim();
        if !desc.is_empty() {
            v["description"] = json!(if desc.chars().count() > 1200 {
                format!("{}\n...truncated...", cut(desc, 1200).trim_end())
            } else {
                desc.to_owned()
            })
        }
    }
    v
}
fn input(item: &V) -> V {
    json!([
        navigator_core::inputs::transcript_input(item),
        context(item)
    ])
}
fn reference(item: &V, user: &str) -> String {
    let mut v = context(item);
    v["user_context"] = json!(user.trim());
    let mut lines = vec![];
    for k in [
        "title",
        "metadata_title",
        "collection_title",
        "uploader",
        "channel",
        "creator",
        "description",
        "user_context",
        "source_url",
        "webpage_url",
        "extractor",
        "language",
        "playlist_title",
        "playlist_index",
        "duration",
        "subtitles",
        "automatic_captions",
    ] {
        let x = &v[k];
        if x.is_null() || x == "" || x.as_array().is_some_and(Vec::is_empty) {
            continue;
        }
        let text = if x.is_array() {
            let parts = rows(x)
                .iter()
                .map(|y| {
                    let s = string(y);
                    let q = if s.contains('\'') && !s.contains('"') {
                        '"'
                    } else {
                        '\''
                    };
                    format!(
                        "{q}{}{q}",
                        s.replace('\\', "\\\\")
                            .replace(q, &format!("\\{q}"))
                            .replace('\n', "\\n")
                            .replace('\t', "\\t")
                            .replace('\r', "\\r")
                    )
                })
                .collect::<Vec<_>>();
            format!("[{}]", parts.join(", "))
        } else if x.is_number() {
            dumps(x, false)
        } else {
            string(x).into()
        };
        lines.push(format!("- {k}: {text}"))
    }
    if lines.is_empty() {
        "None".into()
    } else {
        lines.join("\n")
    }
}
fn timestamp(v: &V) -> String {
    let ms = (num(v) * 1000.).round_ties_even() as usize;
    format!("{}.{:03}", translation::time((ms / 1000) as f64), ms % 1000)
}
fn indexed(lines: &[V], indices: impl IntoIterator<Item = usize>) -> String {
    indices
        .into_iter()
        .map(|i| {
            let x = &lines[i];
            format!(
                "[{i} | {}-{}] {}",
                timestamp(&x["start"]),
                timestamp(&x["end"]),
                string(&x["text"])
            )
        })
        .collect::<Vec<_>>()
        .join("\n")
}
fn scan_count(n: usize) -> usize {
    match n {
        0..=120 => 1,
        121..=240 => 2,
        241..=1000 => 5,
        _ => n.div_ceil(360).clamp(5, 12),
    }
}
fn candidates(raw: Vec<V>, len: usize) -> Vec<V> {
    let mut seen = HashSet::new();
    let mut out = vec![];
    for v in raw {
        let Some(i) = integer(v.get("segment_index").unwrap_or(&v["i"]))
            .filter(|&i| i >= 0 && (i as usize) < len)
        else {
            continue;
        };
        let f = field(&v, &["asr_text", "original_text", "f"]);
        let t = field(&v, &["suggested_correction", "corrected_text", "t"]);
        if f.is_empty() || !seen.insert((i, fold(f), fold(t))) {
            continue;
        }
        let conf = confidence(v.get("confidence").unwrap_or(&v["c"]));
        let queries = if v["search_queries"].is_array() {
            &v["search_queries"]
        } else {
            &v["q"]
        };
        let q = rows(queries)
            .iter()
            .map(|x| string(x).trim())
            .filter(|s| !s.is_empty())
            .take(4)
            .map(|s| cut(s, 80))
            .collect::<Vec<_>>();
        let p = integer(v.get("priority").unwrap_or(&v["p"]))
            .filter(|x| *x != 0)
            .unwrap_or(5);
        out.push(json!({
            "i":i, "f":f, "t":t,
            "k":field(&v,&["category","k"]), "r":field(&v,&["risk_reason","r"]),
            "c":if conf==0.{json!(0)}else{json!(conf)}, "q":q, "p":p
        }));
    }
    out.sort_by(|a, b| {
        integer(&a["p"])
            .cmp(&integer(&b["p"]))
            .then_with(|| num(&b["c"]).total_cmp(&num(&a["c"])))
            .then_with(|| integer(&a["i"]).cmp(&integer(&b["i"])))
    });
    out.truncate(240);
    out
}
fn mojibake(s: &str) -> bool {
    static BAD: std::sync::LazyLock<regex::Regex> =
        std::sync::LazyLock::new(|| regex::Regex::new("[ÃÂ][\u{80}-\u{ff}A-Za-z]").unwrap());
    s.contains('�')
        || BAD.is_match(s)
        || (s.chars().any(|c| "äåæçè".contains(c))
            && s.chars()
                .filter(|c| "äåæçèêëìíîïðñòóôõöøùúûüýþÿœ€".contains(*c))
                .count()
                >= 2)
}
fn patches(raw: &[V], lines: &[V], min: f64, search: bool) -> Vec<V> {
    let norm = |s: &str| {
        fold(
            &s.chars()
                .filter(|c| c.is_alphanumeric())
                .collect::<String>(),
        )
    };
    let mut seen = HashSet::new();
    let mut result = Vec::new();
    for v in raw {
        let Some(i) = integer(&v["segment_index"]).and_then(|i| usize::try_from(i).ok()) else {
            continue;
        };
        let Some(line) = lines.get(i) else { continue };
        let from = field(v, &["original_text", "from"]);
        let to = field(v, &["corrected_text", "to"]);
        let conf = confidence(&v["confidence"]);
        if from.is_empty()
            || to.is_empty()
            || mojibake(to)
            || !string(&line["text"]).contains(from)
            || norm(from) == norm(to)
            || conf < min
            || !seen.insert((i, from, to))
        {
            continue;
        }
        let hash = sha1_smol::Sha1::from(format!("{i}\n{from}\n{to}").as_bytes())
            .digest()
            .to_string();
        let evidence = string(&v["evidence"]).trim();
        let reason = string(&v["reason"]);
        result.push(json!({
            "id":format!("asr-{i}-{}",&hash[..10]),"segment_index":i,
            "start":line["start"],"end":line["end"],
            "original_text":from,"corrected_text":to,"confidence":conf,
            "reason":if reason.is_empty(){"模型建议校正此 ASR 片段。"}else{reason.trim()},
            "evidence":(!evidence.is_empty()).then_some(evidence),
            "status":"pending","source":if search{"search"}else{"model"}
        }));
    }
    result
}
pub(super) fn scaled(start: u8, end: u8, index: usize, total: usize) -> u8 {
    (start as f64 + (end - start) as f64 * index as f64 / total as f64).round_ties_even() as u8
}
impl Run<'_> {
    pub(super) async fn wait_chat(
        &self,
        p: &Provider,
        prompts: (String, String),
        params: (f64, usize),
        range: (u8, u8),
        msg: &str,
    ) -> Result<V> {
        self.progress(range.0, "model_wait", &format!("{msg}，等待响应"))?;
        let start = tokio::time::Instant::now();
        let future = p.chat(
            prompts.0,
            prompts.1,
            "asr_correction",
            json!(params.0),
            params.1,
            240,
        );
        tokio::pin!(future);
        loop {
            tokio::select! {
            result=&mut future=>return result,
            _=tokio::time::sleep(std::time::Duration::from_secs(6))=>{
            let elapsed=start.elapsed().as_secs();let n=(range.0 as u64+(elapsed/8).max(1)).min(range.1 as u64-1);
            self.progress(n as u8,"model_wait",&format!("{msg}，已等待 {elapsed}s"))?;
            }
            }
        }
    }
    pub(super) async fn suggestions(
        &self,
        p: &Provider,
        lines: &[V],
        search: bool,
    ) -> Result<Vec<V>> {
        let context = reference(&self.item, string(&self.req["user_context"]));
        self.progress(6, "candidate", "正在建立资料上下文并检查 ASR 候选项")?;
        let mut raw = vec![];
        let size = lines.len().div_ceil(scan_count(lines.len()));
        let total = lines.len().div_ceil(size);
        for (i, chunk) in lines.chunks(size).enumerate() {
            let n = i + 1;
            let progress = |i| scaled(8, if search { 32 } else { 45 }, i, total);
            self.progress(
                progress(i),
                "candidate",
                &format!("正在扫描第 {n}/{total} 批字幕候选错误"),
            )?;
            let instruction = if search {
                prompt!("search_instruction_yes")
            } else {
                prompt!("search_instruction_no")
            };
            let user = prompt!(
                "candidate_user",
                instruction,
                self.title(),
                context,
                indexed(lines, i * size..i * size + chunk.len())
            );
            let tokens = if search {
                2600 + chunk.len() * 18
            } else {
                2200 + chunk.len() * 14
            };
            let v = self
                .wait_chat(
                    p,
                    (prompt!("candidate_system"), user),
                    (0.12, tokens.min(8000)),
                    (progress(i), progress(n)),
                    &format!("正在等待大模型返回第 {n}/{total} 批候选错误"),
                )
                .await?;
            self.progress(
                progress(n),
                "model_parse",
                &format!("正在整理第 {n}/{total} 批候选错误"),
            )?;
            raw.extend_from_slice(rows(if v["candidates"].is_null() {
                &v["c"]
            } else {
                &v["candidates"]
            }));
        }
        let candidates = candidates(raw, lines.len());
        if candidates.is_empty() {
            return Ok(vec![]);
        }
        let (rule, background, start) = if search {
            let background = self.background(p, &context, &candidates).await?;
            self.progress(68, "review", "正在统一审核候选错误和搜索背景")?;
            (prompt!("source_rule_yes"), background, 70)
        } else {
            self.progress(48, "review", "正在统一审核候选错误并生成补丁")?;
            (prompt!("source_rule_no"), vec![], 50)
        };
        let cards = if background.is_empty() {
            "No synthesized search background.".into()
        } else {
            truncate(&compact(&json!(background)), 18000)
        };
        let mut results = vec![];
        let count = candidates.len().div_ceil(40);
        for (i, group) in candidates.chunks(40).enumerate() {
            let n = i + 1;
            let progress = |i| scaled(start, 94, i, count);
            self.progress(
                progress(i),
                "model_request",
                &format!("正在发送第 {n}/{count} 组候选错误给审核模型"),
            )?;
            let selected = group
                .iter()
                .flat_map(|v| {
                    let j = num(&v["i"]) as usize;
                    j.saturating_sub(2)..(j + 3).min(lines.len())
                })
                .collect::<BTreeSet<_>>();
            let user = prompt!(
                "review_user",
                self.target(),
                rule,
                self.title(),
                context,
                compact(&json!(group)),
                cards,
                indexed(lines, selected)
            );
            let v = self
                .wait_chat(
                    p,
                    (prompt!("review_system"), user),
                    (0.08, 9000),
                    (progress(i), progress(n)),
                    &format!("正在等待审核模型返回第 {n}/{count} 组补丁"),
                )
                .await?;
            self.progress(
                progress(n),
                "model_parse",
                &format!("正在解析第 {n}/{count} 组补丁"),
            )?;
            results.extend_from_slice(rows(&v["patches"]));
        }
        Ok(patches(
            &results,
            lines,
            num(&self.req["min_confidence"]) / 100.,
            search,
        ))
    }
    pub(super) async fn correction(&self, expected: &V) -> Result<V> {
        self.progress(1, "preparing", "正在启动 ASR 校正")?;
        if input(&self.item) != input(expected) {
            return Err(conflict(
                "Course inputs changed while ASR correction waited in the queue",
            ));
        }
        let p = Provider::find(
            &self.model,
            string(&self.req["model_id"]),
            &self.token,
            &self.service.environment(),
        )
        .ok_or_else(|| bad("请先为 ASR 校正配置可用模型"))?;
        let search = self.req["search"]["enabled"] == true;
        let generate = || self.suggestions(&p, rows(&self.req["transcript"]), search);
        #[cfg(not(feature = "test-runner"))]
        let suggestions = generate().await?;
        #[cfg(feature = "test-runner")]
        let suggestions = if let Some(port) = fixture::port() {
            let out = self.callback(port, "correction", &mut V::Null).await?;
            rows(&out).to_vec()
        } else {
            generate().await?
        };
        self.progress(96, "finalizing", "正在整理校正建议和置信度")?;
        let ctx = self.ctx.as_ref().unwrap();
        let id = string(&self.item["id"]);
        let mut lib = self.service.lib.lock().unwrap();
        let current = lib.get(id)?;
        if self.item["instance_id"] != current["instance_id"]
            || input(&current) != input(&self.item)
        {
            return Err(conflict("Course inputs changed during ASR correction"));
        }
        let v=lib.models.validate("AsrCorrectionResult",&json!({
            "job_id":ctx.id(), "item_id":id, "generated_at":navigator_core::now(),
            "search_enabled":search, "search_provider":search.then_some(&self.req["search"]["provider"]),
            "suggestions":suggestions
        }))?;
        ctx.publish_result(v)?;
        Ok(V::Null)
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn scan_and_filter() {
        assert_eq!(
            [120, 121, 241, 999, 10000].map(scan_count),
            [1, 2, 5, 5, 12]
        );
        assert_eq!(timestamp(&json!(3600.567)), "01:00:00.567");
        let source = [json!({"text":"Pyton"})];
        let data = ["py_ton", "Python", "Python", "Ãª", "�"]
            .map(|to| json!({"from":"Pyton","to":to,"segment_index":0,"confidence":"89"}));
        assert_eq!(patches(&data, &source, 0.8, false).len(), 1);
        assert!(patches(&data, &source, 0.9, true).is_empty())
    }
}
