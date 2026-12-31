use super::*;
use futures_util::stream::FuturesUnordered;
use ranges::{first, overlaps};
use translation::{cjk, time};
mod anchors;
mod assignment;
mod continuity;
mod sentences;
use sentences::{pairs, Cue};
#[cfg(test)]
pub(super) fn verify_coverage(src: &[V], ranges: &[V]) {
    for mode in ["all", "high", "detailed"] {
        let groups = assignment::partition(src, ranges, src, mode).unwrap();
        assert!(groups.iter().all(|x| !x.is_empty()));
        let assigned = groups
            .into_iter()
            .flatten()
            .map(|x| x.source)
            .collect::<Vec<_>>();
        assert_eq!(
            assigned,
            src.iter().map(|x| string(&x["text"])).collect::<Vec<_>>(),
            "{mode}"
        );
    }
}
fn span(x: &V) -> String {
    format!("{}-{}", time(num(&x["start"])), time(num(&x["end"])))
}
fn describe(x: &V) -> String {
    format!(
        "[{}] {}: {}",
        span(x),
        string(&x["title"]),
        string(&x["summary"])
    )
}
fn nearby(ranges: &[V], i: usize) -> String {
    let mut v = vec![];
    if i > 0 {
        v.push(format!("Previous: {}", describe(&ranges[i - 1])))
    }
    if let Some(x) = ranges.get(i + 1) {
        v.push(format!("Next: {}", describe(x)))
    }
    v.join("\n")
}
fn key_points(v: &V) -> Vec<String> {
    list(v)
        .iter()
        .filter_map(|p| {
            let x = if p.is_object() {
                ["text", "claim", "summary"]
                    .iter()
                    .map(|k| string(&p[*k]))
                    .find(|s| !s.is_empty())
                    .unwrap_or_default()
            } else {
                string(p)
            }
            .trim();
            (!x.is_empty()).then(|| x.to_owned())
        })
        .collect()
}
fn structure(v: &V) -> String {
    let strings = |k: &str| {
        list(&v[k])
            .iter()
            .map(|x| string(x).trim())
            .filter(|s| !s.is_empty())
            .collect::<Vec<_>>()
    };
    dumps(
        &json!({
            "title":string(&v["title"]).trim(), "summary":string(&v["summary"]).trim(),
            "priority":string(&v["priority"]).trim(), "key_points":list(&v["key_points"]),
            "terms":strings("terms"), "open_questions":strings("open_questions")
        }),
        false,
    )
}
// Questions inferred by the indexing pass are not classroom events. Preserve
// the index for other uses. The narration still receives every spoken question
// in the source and translation, including any the teacher left open.
fn narration_user(prose: &str, index: &str) -> String {
    // Both initial generation and "regenerate recap" may have no open_questions.
    // The rules for retelling real exchanges apply on both paths.
    let passage = format!("{}\n{}", prompt!("narration_questions").trim_end(), prose);
    if let Ok(mut value) = serde_json::from_str::<V>(index) {
        if !list(&value["open_questions"]).is_empty() {
            value["open_questions"] = json!([]);
            return prompt!("fidelity_user", passage, dumps(&value, false));
        }
    }
    prompt!("fidelity_user", passage, index)
}
fn repair_field(s: &str, lang: &str) -> bool {
    let has = s.chars().any(cjk);
    if matches!(lang, "zh-CN" | "ja") {
        !has && s.bytes().any(|b| b.is_ascii_alphabetic())
    } else {
        has
    }
}
static BLOCK_ID: std::sync::LazyLock<regex::Regex> =
    std::sync::LazyLock::new(|| regex::Regex::new(r"block-\d+").unwrap());

fn index_matches(node: &V, id: &str, range: &V) -> bool {
    let key = string(&node["id"]);
    if BLOCK_ID.is_match(key) {
        BLOCK_ID.find_iter(key).any(|m| m.as_str() == id)
    } else {
        ["start", "end"]
            .iter()
            .all(|k| (num(&node[*k]) - num(&range[*k])).abs() < 1.)
    }
}
pub(super) fn from_ranges(ranges: &[V], old: &V) -> Vec<V> {
    let from_outline = ranges.is_empty();
    let source = if from_outline {
        rows(&old["outline"])
    } else {
        ranges
    };
    source
        .iter()
        .enumerate()
        .map(|(i, r)| {
            let mut b = r.clone();
            let id = format!(
                "{}-{}",
                if from_outline { "outline" } else { "block" },
                i + 1
            );
            b["id"] = json!(id);
            b["detailed_notes"] = r["summary"].clone();
            b["high_fidelity_text"] = r["summary"].clone();
            let mut points = vec![];
            for node in rows(&old["outline"]) {
                if index_matches(node, &id, r) {
                    points = rows(&node["children"])
                        .iter()
                        .filter(|child| {
                            if child["start"].is_number() && child["end"].is_number() {
                                overlaps(child, r)
                            } else {
                                !BLOCK_ID.is_match(string(&child["id"]))
                                    || index_matches(child, &id, r)
                            }
                        })
                        .map(|x| string(&x["title"]))
                        .filter(|s| !s.trim().is_empty())
                        .collect();
                    if points.is_empty()
                        && BLOCK_ID.find_iter(string(&node["id"])).count() <= 1
                        && !string(&node["summary"]).trim().is_empty()
                    {
                        points.push(string(&node["summary"]))
                    }
                    break;
                }
            }
            if points.is_empty() {
                points.push(if r["summary"] == "" {
                    string(&r["title"])
                } else {
                    string(&r["summary"])
                })
            }
            b["key_points"] = json!(points);
            b
        })
        .collect()
}
pub(super) fn notes(blocks: &[V], key: &str) -> String {
    blocks
        .iter()
        .map(|b| {
            let mut t = span(b);
            if key == "high_fidelity_text" {
                t = format!("[{t}]")
            }
            format!("{t} {}\n{}", string(&b["title"]), string(&b[key]))
        })
        .collect::<Vec<_>>()
        .join("\n\n")
}
pub(super) fn outline(blocks: &[V]) -> V {
    // Temporary navigation has one real seek time per block. It must never
    // repeat the interpretation under each point as fabricated detail.
    V::Array(blocks.iter().map(|b| {
        let id=string(&b["id"]);
        let title=string(&b["title"]);
        let summary=string(&b["summary"]);
        let mut seen=std::collections::HashSet::from([title.trim().to_string(),summary.trim().to_string()]);
        let children:Vec<_>=key_points(&b["key_points"]).into_iter()
            .filter(|p|seen.insert(p.clone()))
            .enumerate().map(|(i,p)| json!({
                "id":format!("{id}-point-{}",i+1),"start":b["start"],"end":b["end"],
                "title":p,"summary":"","children":[]
            })).collect();
        json!({"id":id,"start":b["start"],"end":b["end"],"title":title,"summary":summary,"children":children})
    }).collect())
}
pub(super) fn valid_tree(nodes: &[V], ids: &mut std::collections::HashSet<String>) -> bool {
    nodes.iter().all(|node| {
        let id = string(&node["id"]).trim();
        !id.is_empty()
            && ids.insert(id.to_owned())
            && !string(&node["title"]).trim().is_empty()
            && node.get("children").is_none_or(|children| {
                children
                    .as_array()
                    .is_some_and(|items| valid_tree(items, ids))
            })
    })
}
fn normalize_outline(n: &V) -> V {
    let mut node = n.clone();
    // Location evidence is for validation only, never part of the public model.
    if let Some(fields) = node.as_object_mut() {
        fields.remove("cue");
        fields.remove("quote");
    }
    // Pydantic accepts single underscores inside float strings.
    for key in ["start", "end"] {
        let value = string(&n[key]).trim();
        if value.contains('_')
            && !value.contains("__")
            && !value.starts_with('_')
            && !value.ends_with('_')
        {
            if let Ok(number) = value.replace('_', "").parse::<f64>() {
                if let Some(number) = serde_json::Number::from_f64(number) {
                    node[key] = V::Number(number);
                }
            }
        }
    }
    node["children"] = V::Array(
        list(&n["children"])
            .iter()
            .filter(|child| child.is_object())
            .map(normalize_outline)
            .collect(),
    );
    node
}
fn calibrate(n: &V, blocks: &[V]) -> V {
    let children: Vec<_> = list(&n["children"])
        .iter()
        .filter(|x| x.is_object())
        .map(|x| calibrate(x, blocks))
        .collect();
    let mut references: Vec<_> = BLOCK_ID
        .find_iter(string(&n["id"]))
        .filter_map(|m| blocks.iter().find(|b| b["id"] == m.as_str()))
        .collect();
    // A merged topic's prefix may be inherited all the way to a leaf.
    // A subrange can identify a unique owner but cannot invent a seek time.
    if references.len() > 1 {
        let mut matching = references.iter().copied().filter(|b| {
            let whole = ["start", "end"]
                .iter()
                .all(|k| n[*k].as_f64().is_some_and(|t| (t - num(&b[*k])).abs() < 1.));
            let inside = children.is_empty()
                && n["start"]
                    .as_f64()
                    .zip(n["end"].as_f64())
                    .is_some_and(|(a, z)| {
                        a < z
                            && a >= num(&b["start"]).floor()
                            && z <= num(&b["end"])
                            && z > num(&b["start"])
                    });
            (whole || inside)
                && children.iter().all(|c| {
                    num(&c["start"]) >= num(&b["start"]) && num(&c["end"]) <= num(&b["end"])
                })
        });
        if let (Some(exact), None) = (matching.next(), matching.next()) {
            references = vec![exact];
        }
    }
    if references.is_empty() {
        references.extend(&children)
    }
    let mut v = n.clone();
    if !references.is_empty() {
        v["start"] = json!(references.iter().map(|x| num(&x["start"])).reduce(f64::min));
        v["end"] = json!(references.iter().map(|x| num(&x["end"])).reduce(f64::max));
    }
    v["children"] = V::Array(children);
    v
}
struct Task<'a> {
    i: usize,
    original: Vec<Cue<'a>>,
    prose: Vec<Cue<'a>>,
    recap: Vec<Cue<'a>>,
    base: V,
    neighbor: String,
}
impl Run<'_> {
    pub(super) async fn outline(&self, p: &Provider, context: &str, blocks: &[V]) -> Result<V> {
        let index = blocks
            .iter()
            .map(|x| format!("- {} {}", string(&x["id"]), describe(x)))
            .collect::<Vec<_>>()
            .join("\n");
        let mut system = prompt!("outline_system", self.target());
        let mut user = prompt!("outline_user", self.title(), context, index);
        let evidence = anchors::add_index(
            &mut system,
            &mut user,
            self.lines(),
            p.window(),
            p.output_limit("outline", 5000),
        );
        let v = p
            .chat(system, user, "outline", json!(0.25), 5000, 180)
            .await?;
        let raw = rows(&v["outline"]);
        if raw.is_empty() || !valid_tree(raw, &mut Default::default()) {
            return Err(bad("大纲为空、条目缺失或编号重复，请重新生成大纲。"));
        }
        let mut nodes = vec![];
        let lib = self.service.lib.lock().unwrap();
        for x in raw {
            let node = lib.models.validate("OutlineNode", &normalize_outline(x))?;
            nodes.push(anchors::timed(x, &node, blocks, evidence));
        }
        Ok(V::Array(nodes))
    }
    async fn block(
        &self,
        p: &Provider,
        context: &str,
        tasks: &[Task<'_>],
        slot: usize,
        mode: &str,
    ) -> Result<V> {
        let t = &tasks[slot];
        let i = t.i;
        let n = i + 1;
        let start = num(&t.original[0].line["start"]);
        let end = num(&t.original.last().unwrap().line["end"]);
        let passage = |near: &str, lines: &[Cue<'_>], from: f64, until: f64| {
            prompt!(
                "block",
                self.title(),
                context,
                n,
                time(from),
                time(until),
                if near.is_empty() {
                    "No adjacent context."
                } else {
                    near
                },
                pairs(lines)
            )
        };
        let user = |near: &str, lines: &[Cue<'_>]| passage(near, lines, start, end);
        let s = self.strategy();
        let minutes = ((end - start) / 60.).max(0.25);
        let budget = |base: f64, rate: f64, low: usize, high: usize| {
            ((base + minutes * rate).round_ties_even() as usize).clamp(low, high)
        };
        let mut b = t.base.clone();
        if mode == "all" {
            let texts = t.original.iter().map(|x| x.translation).collect::<Vec<_>>();
            let prefix = match self.output() {
                "zh-CN" => format!("第 {n} 段："),
                "ja" => format!("セクション {n}: "),
                _ => format!("Block {n}: "),
            };
            b["title"] = json!(format!("{prefix}{}", first(texts[0], 8)));
            b["summary"] = json!(texts[..texts.len().min(2)].join(" "));
            b["priority"] = json!(if i == 0 { "focus" } else { "skim" });
            b["key_points"] = json!(&texts[..texts.len().min(3)]);
            let response = p
                .chat(
                    prompt!("structure_system", self.target(), self.target()),
                    user(&t.neighbor, &t.original),
                    p.stage("interpretation", "block_structure"),
                    json!(s.temp),
                    budget(s.base * 0.45, 360., 1600, 4000),
                    150,
                )
                .await;
            check(&self.token)?;
            if let Some(mut v) = response.ok().filter(V::is_object) {
                let mut fields = key_points(&v["key_points"]);
                fields.extend([string(&v["title"]).into(), string(&v["summary"]).into()]);
                if fields.iter().any(|x| repair_field(x, self.output())) {
                    let repaired = p
                        .chat(
                            prompt!("language_system", self.target()),
                            prompt!("language_user", user("", &t.original), structure(&v)),
                            p.stage("interpretation", "block_language"),
                            json!(0.1),
                            1200,
                            90,
                        )
                        .await
                        .unwrap_or_default();
                    check(&self.token)?;
                    for k in ["title", "summary"] {
                        let text = string(&repaired[k]).trim();
                        if !text.is_empty() {
                            v[k] = json!(text)
                        }
                    }
                    let points = key_points(&repaired["key_points"]);
                    if !points.is_empty() {
                        v["key_points"] = json!(points)
                    }
                }
                for k in ["title", "summary"] {
                    if !string(&v[k]).is_empty() {
                        b[k] = json!(string(&v[k]).trim())
                    }
                }
                let priority = string(&v["priority"]).to_lowercase();
                if matches!(priority.as_str(), "focus" | "skim" | "skip" | "review") {
                    b["priority"] = json!(priority)
                }
                let points = key_points(&v["key_points"]);
                if !points.is_empty() {
                    b["key_points"] = json!(points)
                }
                b["structure"] = json!(structure(&v));
            }
        }
        let serialized = b["structure"]
            .as_str()
            .map(str::to_owned)
            .unwrap_or_else(|| structure(&b));
        if mode != "high" {
            let payload = p
                .chat(
                    prompt!("interpretation_system", self.target()),
                    prompt!("interpretation_user", user("", &t.prose), serialized),
                    "interpretation",
                    json!(s.temp),
                    budget(s.base * 0.75, 700., 1800, s.cap),
                    180,
                )
                .await?;
            if !payload.is_object() {
                return Err(bad(
                    "Learning block interpretation payload must be an object",
                ));
            }
            let text = string(&payload["detailed_notes"]).trim();
            if text.is_empty() {
                return Err(bad("Learning block interpretation is empty or not text"));
            }
            b["detailed_notes"] = json!(text)
        }
        if mode != "detailed" {
            // Only the recap gets adjacent speech. It is never appended to the
            // assigned lines, the stored transcript, or the interpretation request.
            // A sentence may extend beyond the navigation clock. State the
            // full span of the assigned cues so the final clause is in scope.
            let recap_user = |near: &str| {
                passage(
                    near,
                    &t.recap,
                    num(&t.recap[0].line["start"]),
                    num(&t.recap.last().unwrap().line["end"]),
                )
            };
            let prose = recap_user("");
            let system = prompt!("fidelity_system", self.target());
            let base_request = narration_user(&prose, &serialized);
            let limit = budget(s.base, s.rate, 2200, s.cap);
            let remaining = continuity::allowance(
                p.window(),
                p.output_limit("high_fidelity", limit),
                &[&system, &base_request],
            );
            let reference = continuity::neighbors(tasks, slot, remaining);
            let request = if reference.is_empty() {
                base_request
            } else {
                narration_user(&recap_user(&reference), &serialized)
            };
            let payload = p
                .chat(system, request, "high_fidelity", json!(s.temp), limit, 180)
                .await?;
            if !payload.is_object() {
                return Err(bad(
                    "Learning block high-fidelity payload must be an object",
                ));
            }
            let text = string(&payload["high_fidelity_text"]).trim();
            if text.is_empty() {
                return Err(bad(
                    "Learning block high-fidelity text is empty or not text",
                ));
            }
            b["high_fidelity_text"] = json!(text)
        }
        Ok(b)
    }
    pub(super) async fn blocks(
        &self,
        p: &Provider,
        context: &str,
        translated: &[V],
        ranges: &[V],
        mode: &str,
        whole: bool,
    ) -> Result<Vec<V>> {
        let mut blocks = from_ranges(
            ranges,
            if mode == "all" || whole {
                &V::Null
            } else {
                &self.item["study"]
            },
        );
        let groups = assignment::partition(self.lines(), ranges, translated, mode)?;
        let mut pending = vec![];
        for (i, original) in groups.into_iter().enumerate() {
            pending.push(Task {
                i,
                prose: original.clone(),
                recap: Vec::new(),
                original,
                base: blocks[i].clone(),
                neighbor: nearby(ranges, i),
            })
        }
        // Keep the time map and the indexed subtitles unchanged. Both prose
        // layers need the complete utterance, also on single-layer regeneration.
        for i in 1..pending.len() {
            let (before, after) = pending.split_at_mut(i);
            let (left, right) = (&mut before[i - 1], &mut after[0]);
            if left.i + 1 == right.i {
                sentences::join(&mut left.prose, &mut right.prose);
            }
        }
        if mode != "detailed" {
            for t in &mut pending {
                t.recap.clone_from(&t.prose);
            }
            for i in 1..pending.len() {
                let (before, after) = pending.split_at_mut(i);
                let (left, right) = (&mut before[i - 1], &mut after[0]);
                if left.i + 1 == right.i {
                    sentences::finish_contrast(
                        &mut left.recap,
                        &mut right.recap,
                        right.original[0].line,
                    );
                }
            }
        }
        let (start, span, message) = if whole {
            (78, 10., "正在生成学习块")
        } else {
            (
                20,
                65.,
                match mode {
                    "high" => "正在重新生成回顾",
                    "detailed" => "正在重新生成解读",
                    _ => "正在重新生成学习块",
                },
            )
        };
        let total = pending.len();
        let mut workers = transport::bounded_env(
            &self.service.environment(),
            "COURSE_NAVIGATOR_LEARNING_BLOCK_WORKERS",
            3,
            3,
        )
        .min(total);
        let mut done = vec![false; blocks.len()];
        let mut completed = 0;
        while completed < total {
            workers = workers.min(total - completed);
            let mut next = pending
                .iter()
                .enumerate()
                .filter_map(|(j, t)| (!done[t.i]).then_some(j))
                .collect::<Vec<_>>()
                .into_iter();
            let active = FuturesUnordered::new();
            let make = |j: usize| {
                let t = &pending[j];
                let i = t.i;
                let f = self.block(p, context, &pending, j, mode);
                async move { (i, f.await) }
            };
            for t in next.by_ref().take(workers) {
                active.push(make(t))
            }
            let mut running = active;
            let mut downgrade = false;
            while let Some((i, result)) = running.next().await {
                check(&self.token)?;
                match result {
                    Ok(b) => {
                        blocks[i] = b;
                        done[i] = true;
                        completed += 1;
                        self.progress(
                            start
                                + (completed as f64 / total as f64 * span).round_ties_even() as u8,
                            "learning_blocks",
                            &format!("{message} {completed}/{total}"),
                        )?;
                    }
                    Err(_) if downgrade => (),
                    Err(e) if e.0 == 503 && workers > 1 => {
                        workers -= 1;
                        downgrade = true
                    }
                    Err(e) => return Err(e),
                }
                if !downgrade {
                    if let Some(t) = next.next() {
                        running.push(make(t))
                    }
                }
            }
        }
        Ok(blocks)
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn regenerated_index_rejects_lookalike_block_ids_and_unrelated_children() {
        let ranges = [json!({"start":0.0,"end":60.0,"title":"a","summary":"Summary"})];
        let saved = json!({"outline":[
            {"id":"block-10-a","start":540,"end":600,"summary":"Wrong block"},
            {"id":"block-1_block-2","start":0,"end":120,"children":[
                {"id":"block-1-a","start":2,"end":16,"title":"Inside"},
                {"id":"block-2-a","start":64,"end":110,"title":"Outside"}
            ]}
        ]});
        assert_eq!(
            from_ranges(&ranges, &saved)[0]["key_points"],
            json!(["Inside"])
        );
    }
    #[test]
    fn subtopics_from_one_block_can_seek_to_different_source_lines() {
        let block = json!({"id":"block-3","start":120.0,"end":180.0});
        let source = [
            json!({"start":120.0,"end":125.0,"text":"First identify the problem."}),
            json!({"start":141.53,"end":146.0,"text":"Now choose a reference point."}),
            json!({"start":164.24,"end":170.0,"text":"Finally verify the result."}),
        ];
        let raw = json!({"id":"block-3-main","start":120,"end":180,"children":[
            {"id":"block-3-a","start":120,"end":180,"cue":2,"quote":"choose a reference point"},
            {"id":"block-3-b","start":120,"end":180,"cue":3,"quote":"verify the result"}
        ]});
        let fixed = anchors::timed(&raw, &normalize_outline(&raw), &[block], &source);
        assert_eq!(fixed["children"][0]["start"], source[1]["start"]);
        assert_eq!(fixed["children"][0]["end"], source[2]["start"]);
        assert_eq!(fixed["children"][1]["start"], source[2]["start"]);
        assert_eq!(fixed["start"], 120.0);
        assert_eq!(fixed["end"], 180.0);
    }
    #[test]
    fn inferred_questions_are_not_source_dialogue() {
        let original = json!({
            "key_points":[{"text":"Why is the response biased?"}],
            "title":"Evidence", "open_questions":["Was a test performed?"]
        });
        let stored = structure(&original);
        let source = "Why is the response biased?";
        let request = narration_user(source, &stored);
        let (speech, copy) = request
            .split_once("\n\nLearning block structure:\n")
            .unwrap();
        assert!(speech.starts_with(prompt!("narration_questions").trim_end()));
        assert!(speech.ends_with(source));
        let mut expected: V = serde_json::from_str(&stored).unwrap();
        assert_eq!(expected["open_questions"][0], "Was a test performed?");
        expected["open_questions"] = json!([]);
        assert_eq!(serde_json::from_str::<V>(copy).unwrap(), expected);
        assert_eq!(stored, structure(&original));
        for notes in [copy, "legacy notes", "{}"] {
            assert_eq!(
                narration_user(source, notes),
                prompt!("fidelity_user", speech, notes)
            );
        }
    }
    #[test]
    fn inherited_ids_do_not_send_a_later_child_to_the_previous_block() {
        let blocks = [
            json!({"id":"block-2","start":41.919,"end":105.919}),
            json!({"id":"block-3","start":106.879,"end":210.88}),
        ];
        let mut group = json!({
            "id":"block-2_block-3", "start":41, "end":210, "children":[
                {"id":"block-2_block-3_1","start":41,"end":105},
                {"id":"block-2_block-3_2","start":106,"end":210,
                 "children":[{"id":"block-2_block-3_2_1","start":106,"end":210}]}
            ]
        });
        let fixed = calibrate(&group, &blocks);
        assert_eq!(fixed["start"], blocks[0]["start"]);
        assert_eq!(fixed["end"], blocks[1]["end"]);
        assert_eq!(fixed["children"][0]["end"], blocks[0]["end"]);
        assert_eq!(fixed["children"][1]["start"], blocks[1]["start"]);
        assert_eq!(
            fixed["children"][1]["children"][0]["start"],
            blocks[1]["start"]
        );
        // A matching start without its end must not narrow an interval.
        group["children"][1]["end"] = json!(162);
        assert_eq!(
            calibrate(&group, &blocks)["children"][1]["start"],
            blocks[0]["start"]
        );
        // A parent cannot be narrowed past either child.
        group["end"] = json!(105);
        assert_eq!(calibrate(&group, &blocks)["end"], blocks[1]["end"]);
    }
    #[test]
    fn outline_and_languages() {
        let b = json!({"id":"block-1","title":"x","summary":"s","start":0.0,"end":10.0});
        let mut v = outline(std::slice::from_ref(&b));
        assert_eq!(v[0]["summary"], "s");
        assert_eq!(v[0]["children"], json!([]));
        v[0]["end"] = json!(1.);
        assert_eq!(calibrate(&v[0], &[b])["end"], 10.);
        for (text, lang, repair) in [
            ("AI Prompting Evolution", "zh-CN", true),
            ("RAG", "zh-CN", true),
            ("使用 RAG 做检索", "zh-CN", false),
            ("プロンプトの改善", "ja", false),
            ("Prompt iteration", "ja", true),
            ("提示词迭代", "en", true),
            ("Prompt iteration with RAG", "en", false),
        ] {
            assert_eq!(repair_field(text, lang), repair)
        }
        assert!(repair_field("RAG", "ja"));
        assert!(!repair_field("RAG 中", "zh-CN"));
        assert!(repair_field("かな", "en"));
    }
}
