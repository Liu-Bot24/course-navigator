use super::*;
use blocks::{from_ranges, notes, outline};
use translation::{metadata, whole};

// A thought prompt may cite a subtitle start. Keep the question even if the
// model supplied an invalid clock, and leave times inside the question alone.
fn validate_thought_times(guide: &mut V, lines: &[V]) {
    let Some(prompts) = guide.get_mut("thought_prompts").and_then(V::as_array_mut) else {
        return;
    };
    static SUFFIX: std::sync::LazyLock<regex::Regex> = std::sync::LazyLock::new(|| {
        regex::Regex::new(concat!(
            r"\s*[\[［【]([0-9]{1,4}[:：][0-9]{1,2}(?:[:：][0-9]{1,2})?)",
            r"(?:\s*[-–—~至]\s*[0-9:：]+)?[\]］】]([?？]?)\s*$"
        ))
        .unwrap()
    });
    let starts: std::collections::HashSet<_> = lines
        .iter()
        .map(|line| translation::time(num(&line["start"])))
        .collect();
    for item in prompts {
        let Some(question) = item.as_str() else {
            continue;
        };
        let Some(m) = SUFFIX.captures(question) else {
            continue;
        };
        let start = m[1].replace('：', ":");
        let mut text = format!("{}{}", &question[..m.get(0).unwrap().start()], &m[2]);
        if starts.contains(&start) {
            text = format!("{} [{start}]", text.trim_end());
        }
        *item = V::String(text);
    }
}

fn apply_guide(s: &mut V, g: &V) {
    if !g.is_object() {
        return;
    }
    let line = string(&g["one_line"]).trim();
    if !line.is_empty() {
        s["one_line"] = json!(line)
    }
    for key in GUIDE {
        s[key] = V::Array(
            list(&g[key])
                .iter()
                .filter_map(V::as_str)
                .filter(|x| {
                    !x.trim_matches(|c: char| {
                        c.is_whitespace() || ('\u{1c}'..='\u{1f}').contains(&c)
                    })
                    .is_empty()
                })
                .map(|s| V::String(s.to_owned()))
                .collect(),
        )
    }
}
// The final save is atomic. Refuse an incomplete replacement before publishing
// a draft; a placeholder is not a successful replacement for existing advice.
pub(super) fn protect_guide(old: &V, guide: &V) -> Result<()> {
    let present = |v: &V| list(v).iter().any(|item| !string(item).trim().is_empty());
    let lost = GUIDE.iter().any(|key| {
        let required = matches!(*key, "beginner_focus" | "experienced_guidance");
        let explicitly_none =
            *key == "prerequisites" && guide[*key].as_array().is_some_and(Vec::is_empty);
        (required || present(&old[*key])) && !present(&guide[*key]) && !explicitly_none
    });
    if lost {
        return Err(bad("导览返回不完整，未替换原有学习材料。"));
    }
    Ok(())
}
pub(super) fn merge(old: &V, mut s: V) -> V {
    if old.is_object() {
        for k in GUIDE.into_iter().chain([
            "one_line",
            "detailed_notes",
            "high_fidelity_text",
            "translated_title",
            "context_summary",
            "translated_transcript",
            "time_map",
            "outline",
        ]) {
            let v = &s[k];
            if v.is_null()
                || v.as_array().is_some_and(Vec::is_empty)
                || (!matches!(k, "context_summary" | "translated_title")
                    && v.as_str().is_some_and(|s| s.trim().is_empty()))
            {
                s[k] = old[k].clone()
            }
        }
    }
    s
}
fn with_metadata(context: &str, m: &V) -> String {
    let reference = metadata(m);
    if reference.is_empty() {
        context.into()
    } else {
        format!("{}\n\n{}", context.trim(), reference.trim())
            .trim()
            .into()
    }
}
impl Run<'_> {
    fn line(&self, summary: &str, count: Option<usize>) -> String {
        let title = self.title();
        match (self.output(), count) {
            ("zh-CN", Some(_)) => format!("这门课程围绕「{title}」展开。"),
            ("ja", Some(_)) => format!("このコースは「{title}」を中心に展開されています。"),
            ("zh-CN", None) => "正在生成学习地图。".into(),
            ("ja", None) => "学習マップを生成中です。".into(),
            _ => {
                let mut s = summary.split_whitespace().collect::<Vec<_>>().join(" ");
                if count.is_none() && s.is_empty() {
                    s = title.into()
                }
                if s.chars().count() > 64 {
                    s = format!("{}...", cut(&s, 61).trim_end())
                }
                if let Some(n) = count {
                    format!("{n} learning blocks: {s}")
                } else {
                    format!("Generating study map: {s}")
                }
            }
        }
    }
    async fn guide(&self, p: &Provider, context: &str) -> Result<V> {
        let text = whole(
            self.lines(),
            p.window(),
            &format!("{}\n{context}", self.title()),
        );
        let mut guide = p
            .chat(
                prompt!("guide_system", self.target()),
                prompt!("guide_user", self.title(), context, text),
                "guide",
                json!(0.25),
                3200,
                120,
            )
            .await?;
        validate_thought_times(&mut guide, self.lines());
        Ok(guide)
    }
    pub(super) async fn study(&self) -> Result<V> {
        let old = &self.item["study"];
        let section = string(&self.req["section"]);
        if self.agent.is_some() && section == "missing" {
            // Keep every existing section. Save the whole repair in a single
            // guarded update, even when several sections were missing.
            let mut material = old.clone();
            for part in courses::missing_sections(old) {
                material = self.study_section(&material, part).await?;
            }
            return Ok(material);
        }
        self.study_section(old, section).await
    }
    async fn study_section(&self, old: &V, section: &str) -> Result<V> {
        let single = section != "all" && !old.is_null();
        let same_study = usable(old, self.output(), &self.fingerprint)
            || ((old["outline_pending"] == true || (self.agent.is_some() && single))
                && cached(old, self.output(), &self.fingerprint));
        if single && !same_study {
            return Err(bad(
                "输出语言、课程内容或缓存版本已变化，请先全部重新生成学习材料。",
            ));
        }
        let label = match section {
            "guide" => "导览",
            "outline" => "大纲",
            "detailed" => "解读",
            "high" => "回顾",
            _ => "学习地图",
        };
        if single {
            self.progress(1, "preparing", &format!("正在准备重新生成{label}"))?
        } else {
            self.progress(1, "preparing", "正在准备字幕与课程信息")?
        }
        if self.lines().is_empty() {
            return Err(bad("这门课还没有字幕，请先获取字幕再生成学习材料。"));
        }
        let global = self
            .provider(&["global", "learning", "translation"])
            .ok_or_else(|| {
                bad("未配置可用的学习模型，请先在模型设置里添加模型档案并填写 API Key。")
            })?;
        let learning = self
            .provider(&["learning"])
            .unwrap_or_else(|| global.clone());
        let cache = if single || cached(old, self.output(), &self.fingerprint) {
            old
        } else {
            &V::Null
        };
        let context = self
            .provider(&["global", "translation", "learning"])
            .unwrap();
        let summary = if !string(&cache["context_summary"]).is_empty() {
            self.progress(8, "summary", "已复用课程上下文摘要")?;
            string(&cache["context_summary"]).to_owned()
        } else {
            self.progress(
                8,
                "summary",
                if single {
                    "正在生成上下文摘要"
                } else {
                    "正在生成课程上下文摘要"
                },
            )?;
            self.context(if single { &global } else { &context })
                .await?
        };
        let prompt = with_metadata(&summary, &self.study_metadata());
        if single {
            let mut s = old.clone();
            s["context_summary"] = json!(summary);
            let ranges = rows(&old["time_map"]);
            match section {
                "guide" => {
                    self.progress(35, "guide", "正在重新生成导览")?;
                    let mut guide = self.guide(&global, &prompt).await?;
                    if self.agent.is_some() && self.req["keep_existing"] == true {
                        if courses::has_introduction(old) {
                            guide["one_line"] = old["one_line"].clone()
                        }
                        for key in GUIDE {
                            if rows(&old[key]).iter().any(|v| !string(v).trim().is_empty()) {
                                guide[key] = old[key].clone();
                            }
                        }
                    }
                    protect_guide(old, &guide)?;
                    apply_guide(&mut s, &guide);
                    if !ranges.is_empty() && string(&s["one_line"]).trim().is_empty() {
                        s["one_line"] = json!(self.line(&prompt, Some(ranges.len())))
                    }
                }
                "outline" => {
                    self.progress(45, "outline", "正在重新生成大纲")?;
                    let blocks =
                        from_ranges(ranges, if ranges.is_empty() { old } else { &V::Null });
                    s["outline"] = self.outline(&global, &prompt, &blocks).await?;
                    s["outline_pending"] = json!(false);
                }
                _ => {
                    self.progress(20, section, &format!("正在重新生成{label}"))?;
                    // Both prose layers depend on the speech and time map.
                    // Regenerating either does not require generating the other.
                    let fresh;
                    let reset = ranges.is_empty();
                    let recap = section == "high";
                    let ranges = if reset {
                        fresh = self.ranges(&global, &prompt).await?;
                        &fresh[..]
                    } else {
                        ranges
                    };
                    let blocks = self
                        .blocks(
                            &learning,
                            &prompt,
                            rows(&old["translated_transcript"]),
                            ranges,
                            section,
                            reset,
                        )
                        .await?;
                    if reset {
                        s["time_map"] = json!(ranges);
                    }
                    let key = if recap {
                        "high_fidelity_text"
                    } else {
                        "detailed_notes"
                    };
                    s[key] = json!(notes(&blocks, key));
                }
            }
            self.progress(95, "complete", &format!("{label}已重新生成"))?;
            return Ok(self.stamp(s, true));
        }
        let translation = self.provider(&["translation"]).unwrap_or(context);
        let title = if cache["translated_title"]
            .as_str()
            .is_some_and(|s| !s.is_empty())
        {
            cache["translated_title"].clone()
        } else if self.same() {
            V::Null
        } else {
            self.translated_title(&translation, &summary).await?
        };
        self.progress(12, "guide", "正在生成学习导览")?;
        let g = self.guide(&global, &prompt).await?;
        let previous = if same_study { old } else { &V::Null };
        protect_guide(previous, &g)?;
        let mut s = empty_study(&self.line(&summary, None));
        s["translated_title"] = title;
        s["context_summary"] = json!(summary);
        apply_guide(&mut s, &g);
        let keep_intro = string(&g["one_line"]).trim().is_empty()
            && same_study
            && !string(&old["one_line"]).trim().is_empty();
        if keep_intro {
            s["one_line"] = old["one_line"].clone();
        }
        let mut draft = merge(previous, s.clone());
        draft["prerequisites"] = s["prerequisites"].clone();
        self.publish(&draft)?;
        let translated = if self.agent.is_some()
            && self.req["keep_existing"] == true
            && cache["translation_complete"] == true
            && rows(&cache["translated_transcript"]).len() == self.lines().len()
            && rows(&cache["translated_transcript"])
                .iter()
                .all(|v| !string(&v["text"]).trim().is_empty())
        {
            self.progress(73, "translation", "已保留现有字幕译文")?;
            rows(&cache["translated_transcript"]).to_vec()
        } else if self.same() {
            self.partial(&mut draft, self.lines())?;
            self.progress(73, "translation", "源语言与输出语言一致，已复用原始字幕")?;
            self.lines().to_vec()
        } else {
            self.translate(
                &translation,
                &summary,
                rows(&cache["translated_transcript"]),
                &mut draft,
            )
            .await?
        };
        self.progress(74, "segmentation", "正在进行语义分块")?;
        let ranges = self.ranges(&global, &prompt).await?;
        s["translated_transcript"] = json!(translated);
        s["time_map"] = json!(ranges);
        s["outline"] = outline(&from_ranges(&ranges, &V::Null));
        if !keep_intro && string(&g["one_line"]).trim().is_empty() {
            s["one_line"] = json!(self.line(&summary, Some(ranges.len())))
        }
        draft = merge(&draft, s.clone());
        self.publish(&draft)?;
        let blocks = self
            .blocks(&learning, &prompt, &translated, &ranges, "all", true)
            .await?;
        self.progress(90, "outline", "正在生成课程大纲")?;
        s["time_map"] = V::Array(
            blocks
                .iter()
                .map(|b| {
                    json!({
                        "start":b["start"],"end":b["end"],"title":b["title"],
                        "summary":b["summary"],"priority":b["priority"]
                    })
                })
                .collect(),
        );
        for k in ["detailed_notes", "high_fidelity_text"] {
            s[k] = json!(notes(&blocks, k))
        }
        s["outline"] = outline(&blocks);
        self.publish(&merge(&draft, s.clone()))?;
        match self.outline(&global, &prompt, &blocks).await {
            Ok(nodes) => {
                s["outline"] = nodes;
                s["outline_pending"] = json!(false);
            }
            Err(e) => {
                check(&self.token)?;
                // Never publish a partial result over an existing learning
                // record, even if its transcript or output language changed.
                if same_study || old["learning_complete"] == true || has_learning_content(old) {
                    return Err(e);
                }
                s["outline_pending"] = json!(true);
            }
        }
        self.publish(&merge(&draft, s.clone()))?;
        self.progress(96, "assembly", "正在组装时间地图、解读和回顾文本")?;
        s["translation_complete"] = json!(true);
        Ok(self.stamp(s, true))
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn thought_times_keep_only_subtitle_starts_without_losing_questions() {
        let lines = [
            json!({"start":137.8,"end":139.0}),
            json!({"start":3723.0,"end":3725.0}),
        ];
        let mut guide = json!({
            "thought_prompts": [
                "先量什么？ [02:17]",
                "如何复查【01：02：03–01：02：05】？",
                "条件改变了吗？ [02:19]",
                "What changes [99:12]?",
                "为什么在 [02:19] 改变设置？",
                "有哪些取舍？"
            ],
            "beginner_focus": ["保留原文 [02:19]"]
        });
        validate_thought_times(&mut guide, &lines);
        assert_eq!(
            guide["thought_prompts"],
            json!([
                "先量什么？ [02:17]",
                "如何复查？ [01:02:03]",
                "条件改变了吗？",
                "What changes?",
                "为什么在 [02:19] 改变设置？",
                "有哪些取舍？"
            ])
        );
        assert_eq!(guide["beginner_focus"], json!(["保留原文 [02:19]"]));
    }

    #[test]
    fn thought_time_validation_leaves_missing_or_non_text_values_to_guide_checks() {
        for mut guide in [
            json!({}),
            json!([]),
            json!({"thought_prompts":null}),
            json!({"thought_prompts":[null, 7, {}]}),
        ] {
            let original = guide.clone();
            validate_thought_times(&mut guide, &[]);
            assert_eq!(guide, original);
        }
    }

    #[test]
    fn guide_arrays_never_publish_non_text_as_advice() {
        let mut target = empty_study("");
        apply_guide(
            &mut target,
            &json!({"prerequisites":[null,7,true,{}],"thought_prompts":[{}, "看看差别"]}),
        );
        assert_eq!(target["prerequisites"], json!([]));
        assert_eq!(target["thought_prompts"], json!(["看看差别"]));
    }
    #[test]
    fn both_audiences_are_required_but_no_prerequisite_is_valid() {
        let old = json!({"prerequisites":["old"]});
        let mut new = json!({"beginner_focus":"新手", "experienced_guidance":["熟手"]});
        assert!(protect_guide(&old, &new).is_err());
        assert!(protect_guide(&V::Null, &new).is_ok());
        new["prerequisites"] = json!([]);
        assert!(protect_guide(&old, &new).is_ok());
        for key in ["beginner_focus", "experienced_guidance"] {
            let mut missing = new.clone();
            missing[key] = json!(["  ", null]);
            assert!(protect_guide(&V::Null, &missing).is_err());
        }
    }
    #[test]
    fn merge_guide() {
        let mut old = empty_study("old");
        old["time_map"] = json!([{}]);
        let mut s = empty_study("");
        apply_guide(&mut s, &json!({"one_line":" new ","beginner_focus":"x"}));
        let next = merge(&old, s);
        assert_eq!(next["one_line"], "new");
        assert_eq!(next["time_map"], old["time_map"]);
        assert_eq!(next["beginner_focus"], json!(["x"]));
    }
}
