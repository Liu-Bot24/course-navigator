use super::*;
use translation::{estimate, lines};
pub(super) struct Strategy {
    pub target: f64,
    pub min: f64,
    pub max: f64,
    pub base: f64,
    pub rate: f64,
    pub cap: usize,
    pub temp: f64,
}
pub(super) fn strategy(level: &str) -> Strategy {
    let (target, min, max, base, rate, cap, temp) = match level {
        "fast" => (420., 150., 540., 1200., 450., 4200, 0.25),
        "detailed" => (105., 45., 180., 2600., 1300., 12000, 0.35),
        "faithful" => (70., 30., 120., 3600., 1800., 18000, 0.35),
        _ => (300., 120., 480., 1800., 850., 7200, 0.3),
    };
    Strategy {
        target,
        min,
        max,
        base,
        rate,
        cap,
        temp,
    }
}
fn label(t: f64) -> String {
    if t < 90. {
        format!("{} seconds", t.round_ties_even())
    } else {
        format!("{:.1} minutes", t / 60.)
    }
}
pub(super) fn first(s: &str, n: usize) -> String {
    let words = s.split_whitespace().collect::<Vec<_>>();
    if words.len() <= 1 && s.chars().count() > n * 4 {
        format!("{}...", cut(s, n * 4).trim_end())
    } else if words.len() <= n {
        s.into()
    } else {
        format!("{}...", words[..n].join(" "))
    }
}
fn title(lang: &str, i: usize) -> String {
    format!(
        "{} {}",
        match lang {
            "zh-CN" => "学习块",
            "ja" => "学習ブロック",
            _ => "Learning block",
        },
        i + 1
    )
}
pub(super) fn overlaps(x: &V, r: &V) -> bool {
    num(&x["start"]) < num(&r["end"]) && num(&x["end"]) > num(&r["start"])
}
fn fallback(lines: &[V], lang: &str, s: &Strategy, seed: Option<&V>) -> Vec<V> {
    let mut start = 0;
    let mut ranges = vec![];
    for end in 1..=lines.len() {
        if end < lines.len()
            && (num(&lines[end]["start"]) == num(&lines[end - 1]["start"])
                || num(&lines[end]["end"]) - num(&lines[start]["start"]) < s.target)
        {
            continue;
        }
        let chunk = &lines[start..end];
        let i = ranges.len();
        let (t, summary) = if let Some(r) = seed.filter(|_| i == 0) {
            (string(&r["title"]).into(), string(&r["summary"]).into())
        } else {
            (
                format!(
                    "{}: {}",
                    title(lang, i),
                    first(string(&chunk[0]["text"]), 9)
                ),
                chunk
                    .iter()
                    .take(3)
                    .map(|x| string(&x["text"]))
                    .collect::<Vec<_>>()
                    .join(" "),
            )
        };
        let last = chunk
            .iter()
            .map(|x| num(&x["end"]))
            .reduce(f64::max)
            .unwrap();
        let stop = lines
            .get(end)
            .map_or(last, |next| last.min(num(&next["start"])));
        ranges.push(json!({"start":lines[start]["start"],"end":stop,"title":t,"summary":summary,"priority":if i==0{"focus"}else{"skim"}}));
        start = end
    }
    if let Some(last) = ranges.last_mut() {
        last["end"] = json!(lines
            .iter()
            .map(|x| num(&x["end"]))
            .reduce(f64::max)
            .unwrap());
    }
    ranges
}
fn merge(a: &V, b: &V, use_second: bool) -> V {
    let mut v = if use_second { b } else { a }.clone();
    v["start"] = a["start"].clone();
    v["end"] = b["end"].clone();
    let (x, y) = (string(&a["summary"]).trim(), string(&b["summary"]).trim());
    v["summary"] = json!(if x.contains(y) {
        x.to_owned()
    } else {
        format!("{x} {y}").trim().into()
    });
    v
}
fn validate(payload: &V, source: &[V], lang: &str, s: &Strategy) -> Option<Vec<V>> {
    let raw = if list(&payload["blocks"]).is_empty() {
        &payload["time_map"]
    } else {
        &payload["blocks"]
    };
    let float = |v: &V| {
        v.as_f64()
            .or_else(|| string(v).trim().parse::<f64>().ok())
            .filter(|n| n.is_finite())
    };
    let mut ranges=list(raw).iter().enumerate().filter_map(|(i,b)|{
 let (a,z)=(float(&b["start"])?,float(&b["end"])?);
 let t=string(&b["title"]).trim();let t=if t.is_empty(){title(lang,i)}else{t.into()};
 let summary=string(&b["summary"]).trim();
 Some(json!({"start":a,"end":z,"title":t,"summary":if summary.is_empty(){&t}else{summary},"priority":"skim"}))
 }).collect::<Vec<_>>();
    let start = num(&source.first()?["start"]);
    let end = source.iter().map(|x| num(&x["end"])).reduce(f64::max)?;
    let duration = (end - start).max(0.);
    let covered = ranges.iter().map(|r| num(&r["end"])).reduce(f64::max)?;
    if covered - start < duration * 0.8 || covered > end + 60f64.max(duration * 0.2) {
        return None;
    }
    ranges.sort_by(|a, b| {
        num(&a["start"])
            .total_cmp(&num(&b["start"]))
            .then_with(|| num(&a["end"]).total_cmp(&num(&b["end"])))
    });
    let snap = |v: f64, k: &str| {
        let value = start.max(v.min(end));
        source
            .iter()
            .map(|x| num(&x[k]))
            .min_by(|a, b| (a - value).abs().total_cmp(&(b - value).abs()))
            .unwrap()
    };
    let mut fixed: Vec<V> = vec![];
    let mut cursor = start;
    for mut r in ranges {
        let mut a = snap(num(&r["start"]), "start");
        let z = snap(num(&r["end"]), "end");
        if let Some(last) = fixed.last_mut() {
            if a > cursor + 1. {
                last["end"] = json!(a)
            }
        } else {
            a = start
        }
        a = a.max(cursor);
        if z <= a {
            continue;
        }
        r["start"] = json!(a);
        r["end"] = json!(z);
        cursor = z;
        fixed.push(r);
    }
    let last = fixed.last_mut()?;
    if num(&last["end"]) < end {
        last["end"] = json!(end)
    }
    let short = |r: &V| num(&r["end"]) - num(&r["start"]) < s.min;
    let mut merged: Vec<V> = vec![];
    for r in fixed {
        if let Some(last) = merged.last_mut().filter(|_| short(&r)) {
            *last = merge(last, &r, false)
        } else {
            merged.push(r)
        }
    }
    if merged.len() > 1 && short(&merged[0]) {
        merged[1] = merge(&merged[0], &merged[1], true);
        merged.remove(0);
    }
    // Use the same [start, next_start) ownership as the narration jobs.
    // An overlap can push a proposed boundary past its only cue. Coalesce
    // that empty span here, never silently repair a stored, stale time map.
    let mut occupied: Vec<(usize, V)> = Vec::new();
    for (i, r) in merged.iter().enumerate() {
        let first = source.partition_point(|x| num(&x["start"]) < num(&r["start"]));
        let empty = source.get(first).is_none_or(|x| {
            merged
                .get(i + 1)
                .is_some_and(|next| num(&x["start"]) >= num(&next["start"]))
        });
        if empty {
            let (_, last) = occupied.last_mut()?;
            *last = merge(last, r, false);
        } else {
            occupied.push((first, r.clone()));
        }
    }
    let mut result = vec![];
    for (i, (first, r)) in occupied.iter().enumerate() {
        if num(&r["end"]) - num(&r["start"]) > s.max * 1.6 {
            let limit = occupied.get(i + 1).map_or(source.len(), |(i, _)| *i);
            let mut parts = fallback(&source[*first..limit], lang, s, Some(r));
            parts[0]["start"] = r["start"].clone();
            let tail = parts.last_mut().unwrap();
            // A cue in a subsecond rounding gap belongs to the previous
            // passage. If it starts the last split, stop at the next real
            // boundary instead of giving that split a negative duration.
            tail["end"] = if num(&tail["start"]) >= num(&r["end"]) {
                occupied
                    .get(i + 1)
                    .map_or_else(|| r["end"].clone(), |(_, next)| next["start"].clone())
            } else {
                r["end"].clone()
            };
            result.extend(parts);
        } else {
            result.push(r.clone());
        }
    }
    Some(result)
}
impl Run<'_> {
    pub(super) fn strategy(&self) -> Strategy {
        strategy(string(&self.req["detail_level"]))
    }
    pub(super) async fn ranges(&self, p: &Provider, context: &str) -> Result<Vec<V>> {
        let s = self.strategy();
        let source = self.lines();
        let full = lines(source).join("\n");
        if p.window() == 0
            || estimate(&full) + estimate(context) + 800 <= (p.window() as f64 * 0.72) as usize
        {
            let last = source
                .iter()
                .map(|x| num(&x["end"]))
                .reduce(f64::max)
                .unwrap();
            let duration = (last - num(&source[0]["start"])).max(0.);
            let count = (duration / s.target).round_ties_even().max(1.) as usize;
            let rule = if self.req["detail_level"] == "faithful" {
                prompt!("block_count_instruction_yes")
            } else {
                let (extra, factor) = if duration >= 7200. {
                    (8, 1.45)
                } else if duration >= 3600. {
                    (5, 1.35)
                } else {
                    (3, 1.25)
                };
                prompt!(
                    "block_count_instruction_no",
                    count
                        .saturating_add(extra)
                        .max((count as f64 * factor).round_ties_even() as usize)
                )
            };
            for extra in [String::new(), prompt!("retry")] {
                let system = prompt!(
                    "semantic_system",
                    self.target(),
                    self.target(),
                    label(s.target),
                    label(s.min),
                    label(s.max),
                    rule,
                    extra
                );
                let user = prompt!(
                    "semantic_user",
                    self.title(),
                    context,
                    label(duration),
                    count,
                    full
                );
                let result = p
                    .chat(
                        system,
                        user,
                        "semantic_segmentation",
                        json!(0.2),
                        (900 + count.min(100) * 260).clamp(1800, 14000),
                        240,
                    )
                    .await;
                check(&self.token)?;
                if let Some(r) = result
                    .ok()
                    .and_then(|v| validate(&v, source, self.output(), &s))
                {
                    self.progress(
                        78,
                        "segmentation",
                        &format!("已完成语义分块，共 {} 个学习块", r.len()),
                    )?;
                    return Ok(r);
                }
            }
        }
        let r = fallback(source, self.output(), &s, None);
        self.progress(
            78,
            "segmentation",
            &format!("语义分块失败，已使用本地分块，共 {} 个学习块", r.len()),
        )?;
        Ok(r)
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    fn cues(times: &[(f64, f64)]) -> Vec<V> {
        times
            .iter()
            .enumerate()
            .map(|(i, (a, z))| json!({"start":a,"end":z,"text":format!("row{i}")}))
            .collect()
    }
    use super::super::blocks::verify_coverage;
    #[test]
    fn long_split_never_ends_before_a_caption_in_a_rounding_gap() {
        let example = cues(&[
            (0., 60.),
            (60., 130.),
            (130., 200.),
            (200.2, 200.8),
            (200.9, 260.),
        ]);
        let groups = validate(
            &json!({"blocks":cues(&[(0.,200.),(200.9,260.)])}),
            &example,
            "en",
            &strategy("faithful"),
        )
        .unwrap();
        assert!(groups.iter().all(|g| num(&g["start"]) <= num(&g["end"])));
        verify_coverage(&example, &groups);
        let source = cues(&[(0., 200.), (200.4, 200.8), (201., 250.)]);
        let split = validate(
            &json!({"blocks":cues(&[(0.,200.),(201.,250.)])}),
            &source,
            "en",
            &strategy("faithful"),
        )
        .unwrap();
        assert!(split
            .iter()
            .all(|group| num(&group["start"]) <= num(&group["end"])));
        assert_eq!(split.last().unwrap()["start"], 201.);
        verify_coverage(&source, &split);
    }
    #[test]
    fn boundary_fallback_keeps_simultaneous_captions_in_one_passage() {
        let src = cues(&[(0., 5.), (0., 80.)]);
        let rs = fallback(&src, "zh-CN", &strategy("faithful"), None);
        assert_eq!(rs.len(), 1);
        verify_coverage(&src, &rs);
    }
    #[test]
    fn boundary_normalization_keeps_each_cue_once_across_new_segments() {
        let check = |times: &[(f64, f64)], proposed: &[(f64, f64)]| {
            let src = cues(times);
            let rs = validate(
                &json!({"blocks":cues(proposed)}),
                &src,
                "zh-CN",
                &strategy("faithful"),
            )
            .unwrap();
            assert!(rs
                .windows(2)
                .all(|ab| num(&ab[0]["start"]) < num(&ab[1]["start"])));
            verify_coverage(&src, &rs);
        };
        check(&[(0., 40.), (39.9, 80.)], &[(0., 40.), (39.9, 80.)]);
        check(
            &[(0., 40.), (40., 90.), (46., 130.), (130., 180.)],
            &[(0., 40.), (40., 90.), (87., 130.), (130., 180.)],
        );
        check(
            &[(0., 35.), (30., 34.), (34., 250.)],
            &[(0., 34.), (34., 250.)],
        );
        check(
            &[(0., 40.), (40.1, 40.8), (41., 80.)],
            &[(0., 40.), (41., 80.)],
        );
        check(
            &[(0., 40.), (40., 40.), (40., 80.), (80., 80.)],
            &[(0., 40.), (40., 80.)],
        );
        check(
            &[
                (0., 50.),
                (40., 100.),
                (45., 180.),
                (60., 190.),
                (200., 400.),
            ],
            &[(0., 50.), (50., 100.), (100., 400.)],
        );
    }
    #[test]
    fn generated_ranges_always_have_owners_for_sorted_subtitles() {
        let mut state = 11_u32;
        let mut rand = || {
            state = state.wrapping_mul(1664525).wrapping_add(1013904223);
            state
        };
        for _ in 0..120 {
            let mut at = 0.;
            let mut times = Vec::new();
            for _ in 0..24 {
                at += f64::from(rand() % 5) * 6.;
                times.push((at, at + f64::from(rand() % 97)));
            }
            let source = cues(&times);
            let limit = times.iter().map(|x| x.1).reduce(f64::max).unwrap();
            let plan = cues(&[(0., 40.), (40., 120.), (120., limit)]);
            let s = strategy("faithful");
            let computed = validate(&json!({"blocks":plan}), &source, "en", &s).unwrap();
            verify_coverage(&source, &computed);
            verify_coverage(&source, &fallback(&source, "en", &s, None));
        }
    }
    #[test]
    fn repair() {
        let lines = (0..10)
            .map(|i| json!({"start":i*60,"end":(i+1)*60}))
            .collect::<Vec<_>>();
        let s = strategy("standard");
        assert!(validate(&json!({"blocks":[{"start":1,"end":10}]}), &lines, "en", &s).is_none());
        let v=validate(&json!({"blocks":[{"start":10,"end":120},{"start":240,"end":420},{"start":360,"end":590}]}),&lines,"en",&s).unwrap();
        assert_eq!(v.len(), 3);
        assert_eq!(v[0]["start"], 0.);
        assert_eq!(v[0]["end"], 240.);
        assert_eq!(v[2]["start"], 420.);
        assert_eq!(v[2]["end"], 600.);
        assert_eq!(
            fallback(&lines, "ja", &strategy("faithful"), None).len(),
            10
        );
    }
}
