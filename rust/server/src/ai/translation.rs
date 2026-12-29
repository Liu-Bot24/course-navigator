use super::*;
use std::collections::HashSet;
pub(super) fn family(value: &str) -> String {
    let tag = navigator_core::subtitles::language(value)
        .unwrap_or_default()
        .to_lowercase();
    match tag.split('-').next().unwrap_or("") {
        "zho" => "zh",
        "eng" => "en",
        "jp" | "jpn" => "ja",
        base => base,
    }
    .into()
}
pub(super) fn cjk(c: char) -> bool {
    matches!(c,'\u{3040}'..='\u{30ff}'|'\u{4e00}'..='\u{9fff}')
}
pub(super) fn estimate(s: &str) -> usize {
    let (mut total, mut other, mut word) = (0, 0, false);
    for c in s.chars() {
        if cjk(c) {
            total += 1
        } else {
            other += 1
        }
        let next = c.is_ascii_alphanumeric() || c == '_';
        if next && !word {
            total += 1
        }
        word = next
    }
    (total + other / 4).max(1)
}
pub(super) fn time(t: f64) -> String {
    let t = t as usize;
    let h = t / 3600;
    let mut s = format!("{:02}:{:02}", t / 60 % 60, t % 60);
    if h > 0 {
        s = format!("{h:02}:{s}")
    }
    s
}
pub(super) fn lines(source: &[V]) -> Vec<String> {
    source
        .iter()
        .enumerate()
        .map(|(i, x)| {
            format!(
                "{}. [{}-{}] {}",
                i + 1,
                time(num(&x["start"])),
                time(num(&x["end"])),
                string(&x["text"])
            )
        })
        .collect()
}
pub(super) fn whole(source: &[V], window: usize, other: &str) -> String {
    let lines = lines(source);
    let full = lines.join("\n");
    let budget = ((window as f64 * 0.72) as usize)
        .saturating_sub(estimate(other) + 2400)
        .max(1000);
    if window == 0 || estimate(&full) <= budget {
        return format!("Full transcript:\n{full}");
    }
    let mut step = estimate(&full).div_ceil(budget);
    let mut excerpt;
    loop {
        excerpt = lines
            .iter()
            .step_by(step)
            .map(String::as_str)
            .collect::<Vec<_>>()
            .join("\n");
        let tokens = estimate(&excerpt);
        if step >= lines.len() || tokens <= budget {
            break;
        }
        step = (step + 1).max((step * tokens).div_ceil(budget))
    }
    let mut note = "";
    if estimate(&excerpt) > budget {
        let (mut low, mut high) = (0, excerpt.chars().count());
        while low < high {
            let mid = (low + high).div_ceil(2);
            if estimate(&cut(&excerpt, mid)) <= budget {
                low = mid
            } else {
                high = mid - 1
            }
        }
        excerpt = cut(&excerpt, low);
        note = "; the remaining line is cut to fit";
    }
    format!("Transcript excerpt (1 line in every {step}{note}; the full transcript is longer than the model's context window):\n{excerpt}")
}
fn general(n: f64) -> String {
    let s = format!("{n:.5e}");
    let (m, e) = s.split_once('e').unwrap();
    let exp = e.parse::<i32>().unwrap();
    if !(-4..6).contains(&exp) {
        return format!(
            "{}e{exp:+03}",
            m.trim_end_matches('0').trim_end_matches('.')
        );
    }
    let s = format!("{:.*}", (5 - exp) as usize, n);
    if s.contains('.') {
        s.trim_end_matches('0').trim_end_matches('.').into()
    } else {
        s
    }
}
pub(super) fn metadata(m: &V) -> String {
    let mut lines = vec![];
    for key in [
        "id",
        "title",
        "duration",
        "uploader",
        "channel",
        "creator",
        "description",
        "playlist_title",
        "playlist_index",
        "webpage_url",
        "extractor",
        "language",
        "subtitles",
        "automatic_captions",
    ] {
        let v = &m[key];
        if v.is_null() {
            continue;
        }
        let (name, value) = match key {
            "title" => ("metadata_title", string(v).into()),
            "duration" => ("duration_seconds", general(num(v))),
            "description" => {
                let s = string(v).split_whitespace().collect::<Vec<_>>().join(" ");
                (
                    key,
                    if s.chars().count() > 1200 {
                        format!("{}...", cut(&s, 1197).trim_end())
                    } else {
                        s
                    },
                )
            }
            "subtitles" | "automatic_captions" => (
                key,
                rows(v).iter().map(string).collect::<Vec<_>>().join(", "),
            ),
            _ if v.is_number() && num(v) != 0. => (key, dumps(v, false)),
            _ => (key, string(v).to_owned()),
        };
        if !value.is_empty() {
            lines.push(format!("- {name}: {value}"))
        }
    }
    if lines.is_empty() {
        String::new()
    } else {
        format!("Trusted video metadata:\n{}\n\n", lines.join("\n"))
    }
}
fn align(source: &[V], result: &[V]) -> Vec<V> {
    let key = |v: &V| format!("{:.2}", num(&v["start"]));
    let mut times = HashMap::new();
    if result.len() != source.len() {
        for x in result {
            times.insert(key(x), x);
        }
    }
    source
        .iter()
        .enumerate()
        .map(|(i, x)| {
            let y = if source.len() == result.len() {
                result.get(i)
            } else {
                times.get(&key(x)).copied()
            };
            let mut line = x.clone();
            line["text"] = json!(y.map_or("", |v| string(&v["text"]).trim()));
            line
        })
        .collect()
}
fn missing(x: &V, y: &V, confirmed: bool) -> bool {
    let norm = |v: &V| {
        string(&v["text"])
            .split_whitespace()
            .collect::<Vec<_>>()
            .join(" ")
            .to_lowercase()
    };
    let text = norm(y);
    text.is_empty() || (!confirmed && text == norm(x) && text.chars().any(char::is_alphabetic))
}
fn groups(indices: Vec<usize>, limit: usize) -> Vec<Vec<usize>> {
    let mut groups: Vec<Vec<usize>> = vec![];
    for i in indices {
        if let Some(g) = groups
            .last_mut()
            .filter(|g| g.len() < limit && g.last().unwrap() + 1 == i)
        {
            g.push(i)
        } else {
            groups.push(vec![i])
        }
    }
    groups
}
fn size(window: usize) -> usize {
    match window {
        1..16000 => 12,
        16000..64000 => 20,
        256000.. => 48,
        _ => 30,
    }
}
impl Run<'_> {
    pub(super) fn same(&self) -> bool {
        family(string(&self.item["transcript_language"])) == family(self.output())
    }
    pub(super) async fn context(&self, p: &Provider) -> Result<String> {
        let m = metadata(&self.item["metadata"]);
        let excerpt = whole(self.lines(), p.window(), &format!("{}\n{m}", self.title()));
        let v = p
            .chat(
                prompt!("context_system"),
                prompt!("context_user", self.title(), m, excerpt),
                "",
                json!(0.1),
                1000,
                90,
            )
            .await?;
        Ok(v["summary"].as_str().unwrap_or(self.title()).into())
    }
    pub(super) async fn translated_title(&self, p: &Provider, context: &str) -> Result<V> {
        let v = p
            .chat(
                prompt!("title_system", self.target()),
                prompt!("title_user", self.title(), context),
                "title_translation",
                json!(0.1),
                300,
                60,
            )
            .await
            .unwrap_or_default();
        check(&self.token)?;
        let title = string(&v["translated_title"]).trim();
        Ok(if title.is_empty() || title == self.title() {
            V::Null
        } else {
            json!(title)
        })
    }
    async fn chunk(&self, p: &Provider, context: &str, source: &[V]) -> Result<Vec<V>> {
        let slice = source
            .iter()
            .map(|x| {
                format!(
                    "[{:.2}-{:.2}] {}",
                    num(&x["start"]),
                    num(&x["end"]),
                    string(&x["text"])
                )
            })
            .collect::<Vec<_>>()
            .join("\n");
        let v = p
            .chat(
                prompt!("translation_system", self.target()),
                prompt!("translation_user", self.title(), context, slice),
                "subtitle_translation",
                json!(0.1),
                6000,
                180,
            )
            .await?;
        if !v.is_object() {
            return Err(bad("Translation payload must be a JSON object"));
        }
        let mut translated = vec![];
        let lib = self.service.lib.lock().unwrap();
        for row in list(&v["translated_transcript"])
            .iter()
            .filter(|v| v.is_object())
        {
            translated.push(lib.models.validate("TranscriptSegment", row)?)
        }
        Ok(translated)
    }
    async fn confirm(
        &self,
        p: &Provider,
        start: usize,
        aligned: &[V],
        confirmed: &mut HashSet<usize>,
    ) -> Result<()> {
        let indices = aligned
            .iter()
            .enumerate()
            .filter_map(|(i, y)| {
                let i = i + start;
                (!string(&y["text"]).trim().is_empty() && missing(&self.lines()[i], y, false))
                    .then_some(i)
            })
            .collect();
        for group in groups(indices, 12) {
            let texts = V::Array(
                group
                    .iter()
                    .map(|&i| self.lines()[i]["text"].clone())
                    .collect(),
            );
            let v = p
                .chat(
                    prompt!("confirm_system", self.target()),
                    dumps(&texts, false),
                    "subtitle_translation",
                    json!(0),
                    128 + group.len() * 8,
                    60,
                )
                .await
                .unwrap_or_default();
            check(&self.token)?;
            let matches = rows(&v["already_target_language"]);
            if matches.len() == group.len() {
                for (i, m) in group.into_iter().zip(matches) {
                    if m == true {
                        confirmed.insert(i);
                    }
                }
            }
        }
        Ok(())
    }
    async fn repair(
        &self,
        p: &Provider,
        context: &str,
        translated: &[V],
        draft: &mut V,
    ) -> Result<(Vec<V>, usize)> {
        let source = self.lines();
        let mut result = align(source, translated);
        let mut confirmed = HashSet::new();
        self.confirm(p, 0, &result, &mut confirmed).await?;
        for attempt in 0..=2 {
            let indices: Vec<_> = source
                .iter()
                .zip(&result)
                .enumerate()
                .filter_map(|(i, (x, y))| missing(x, y, confirmed.contains(&i)).then_some(i))
                .collect();
            if indices.is_empty() || attempt == 2 {
                return Ok((result, indices.len()));
            }
            self.progress(
                74 + attempt * 7,
                "translation_repair",
                &format!("正在补译漏翻字幕 {} 条", indices.len()),
            )?;
            for group in groups(indices, 8) {
                let start = group[0];
                let chunk = &source[start..start + group.len()];
                let Ok(retry) = self.chunk(p, context, chunk).await else {
                    check(&self.token)?;
                    continue;
                };
                let aligned = align(chunk, &retry);
                self.confirm(p, start, &aligned, &mut confirmed).await?;
                for (i, y) in group.into_iter().zip(aligned) {
                    if !missing(&source[i], &y, confirmed.contains(&i)) {
                        result[i] = y
                    }
                }
                self.partial(draft, &result)?;
            }
        }
        unreachable!()
    }
    pub(super) fn partial(&self, draft: &mut V, translated: &[V]) -> Result<()> {
        draft["translated_transcript"] = json!(translated);
        self.publish(draft)
    }
    pub(super) async fn translate(
        &self,
        p: &Provider,
        context: &str,
        existing: &[V],
        draft: &mut V,
    ) -> Result<Vec<V>> {
        if existing.len() == self.lines().len() {
            self.progress(70, "translation", "正在校验现有字幕译文")?;
            let (result, n) = self.repair(p, context, existing, draft).await?;
            if n == 0 {
                self.progress(73, "translation", "已复用现有字幕译文")?;
                return Ok(result);
            }
            self.progress(73, "translation", "现有字幕译文不完整，正在重新翻译")?;
        } else {
            self.progress(15, "translation", "正在按字幕片段翻译")?
        }
        let chunks: Vec<_> = self.lines().chunks(size(p.window())).collect();
        let total = chunks.len();
        let mut results = vec![vec![]; total];
        let mut pending = stream::iter(0..total)
            .map(|i| {
                let chunk = chunks[i];
                async move { (i, self.chunk(p, context, chunk).await) }
            })
            .buffer_unordered(3);
        let mut completed = 0;
        while let Some((i, v)) = pending.next().await {
            let slice = chunks[i];
            results[i] = match v {
                Ok(v) if v.is_empty() => vec![],
                Ok(v) => align(slice, &v),
                Err(_) => align(slice, &[]),
            };
            completed += 1;
            self.progress(
                15 + (completed as f64 / total as f64 * 58.).round_ties_even() as u8,
                "translation",
                &format!("正在翻译字幕片段 {completed}/{total}"),
            )?;
            self.partial(draft, &results.concat())?;
        }
        let (result, n) = self.repair(p, context, &results.concat(), draft).await?;
        if n > 0 {
            return Err(bad(&format!(
                "字幕翻译不完整，仍有 {n} 条漏翻，请重试或更换翻译模型。"
            )));
        }
        self.partial(draft, &result)?;
        Ok(result)
    }
    pub(super) async fn translation(&self) -> Result<V> {
        self.progress(1, "preparing", "正在启动字幕翻译")?;
        let old = &self.item["study"];
        let mut s = empty_study(&format!("{} 已生成字幕译文。", self.title()));
        if !old.is_null() {
            for k in GUIDE.into_iter().chain([
                "one_line",
                "time_map",
                "outline",
                "detailed_notes",
                "high_fidelity_text",
            ]) {
                s[k] = old[k].clone()
            }
        }
        #[cfg(feature = "test-runner")]
        if let Some(port) = fixture::port() {
            let result = self.callback(port, "translation", &mut s).await?;
            s["translated_transcript"] = result;
            return self.complete_translation(s);
        }
        if self.same() {
            // No model runs on this path. Keep a verified summary so that
            // retrying a missing outline does not regenerate course context.
            if cached(old, self.output(), &self.fingerprint) {
                s["context_summary"] = old["context_summary"].clone();
                s["translated_title"] = old["translated_title"].clone();
            }
            self.publish(&s)?;
            self.partial(&mut s, self.lines())?
        } else {
            let context = self
                .provider(&["global", "translation", "learning"])
                .ok_or_else(|| bad("未配置可用的翻译模型"))?;
            let p = self.provider(&["translation"]).unwrap_or(context.clone());
            self.progress(8, "summary", "正在生成课程上下文摘要")?;
            let summary = self.context(&context).await?;
            s["context_summary"] = json!(summary);
            self.publish(&s)?;
            s["translated_title"] = self.translated_title(&p, &summary).await?;
            if !s["translated_title"].is_null() {
                self.publish(&s)?
            }
            self.translate(&p, &summary, &[], &mut s).await?;
        }
        self.complete_translation(s)
    }
    fn complete_translation(&self, mut s: V) -> Result<V> {
        let old = &self.item["study"];
        if self.lines().is_empty()
            || rows(&s["translated_transcript"]).len() != self.lines().len()
            || rows(&s["translated_transcript"])
                .iter()
                .zip(self.lines())
                .any(|(x, y)| {
                    string(&x["text"]).trim().is_empty()
                        || ["start", "end"]
                            .iter()
                            .any(|k| (num(&x[*k]) - num(&y[*k])).abs() > 0.4)
                })
        {
            return Err(bad("字幕翻译结果不完整，请重试。"));
        }
        s["translation_complete"] = json!(true);
        s["outline_pending"] =
            json!(old["outline_pending"] == true && cached(old, self.output(), &self.fingerprint));
        Ok(self.stamp(s, usable(old, self.output(), &self.fingerprint)))
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn alignment_and_evidence() {
        let x = json!({"start":2.01,"end":3,"text":" Hi "});
        let y = json!({"start":2.011,"text":"hi"});
        let v = align(&[json!({"start":0}), x.clone()], &[y]);
        assert_eq!(v[0]["text"], "");
        assert_eq!(v[1]["start"], 2.01);
        assert!(missing(&x, &v[1], false));
        assert!(!missing(&x, &v[1], true));
        assert!(!missing(
            &json!({"text":"123"}),
            &json!({"text":"123"}),
            false
        ));
        assert_eq!(
            groups(vec![1, 2, 4, 5, 6], 2),
            [vec![1, 2], vec![4, 5], vec![6]]
        );
        assert_eq!(family("ai-zho_Hans"), "zh");
        assert_eq!(family("jpn"), "ja");
        assert_eq!(family("und"), "");
        assert_eq!(
            [0, 8192, 16000, 64000, 256000].map(size),
            [30, 12, 20, 30, 48]
        );
    }
    #[test]
    fn excerpt() {
        let source = [json!({"text":"中".repeat(4096)})];
        assert!(whole(&source, 0, "").starts_with("Full transcript"));
        let text = whole(&source, 4096, "");
        assert!(text.contains("cut to fit"));
        assert_eq!(estimate(text.lines().nth(1).unwrap()), 1000);
        assert_eq!(estimate("a_b 123 中あ"), 6);
        assert_eq!(time(3661.1), "01:01:01");
    }
}
