//! Boundaries are navigation hints. A transcript cue belongs to one teaching
//! passage even if it straddles a boundary, is instantaneous, or lies in a
//! subsecond gap left by rounding the navigation clocks.
use super::{bad, num, overlaps, string, Cue, HashMap, Result, V};

pub(super) fn partition<'a>(
    lines: &'a [V],
    ranges: &[V],
    translations: &'a [V],
    mode: &str,
) -> Result<Vec<Vec<Cue<'a>>>> {
    // Prefer exact positional alignment (including simultaneous speakers).
    // Use the legacy rounded clock only when it maps to a single translation.
    let key = |v: &V| format!("{:.2}", num(&v["start"]));
    let mut lookup = HashMap::new();
    for t in translations {
        lookup
            .entry(key(t))
            .and_modify(|entry| *entry = None)
            .or_insert(Some(t));
    }
    let cue = |i: usize| {
        let line = &lines[i];
        let translate = translations
            .get(i)
            .filter(|t| t["start"] == line["start"] && t["end"] == line["end"])
            .or_else(|| lookup.get(&key(line)).copied().flatten())
            .unwrap_or(line);
        Cue {
            line,
            source: string(&line["text"]),
            translation: string(&translate["text"]),
        }
    };
    // A standalone interpretation can request independent, overlapping
    // excerpts. Keep those requests independent of the recap partition.
    if mode == "detailed" {
        return Ok(ranges
            .iter()
            .map(|r| {
                let mut window: Vec<_> = lines
                    .iter()
                    .enumerate()
                    .filter(|(_, x)| overlaps(x, r))
                    .map(|(i, _)| cue(i))
                    .collect();
                if window.is_empty() {
                    if let Some(i) = lines.iter().position(|x| {
                        (num(&r["start"])..=num(&r["end"])).contains(&num(&x["start"]))
                    }) {
                        window.push(cue(i));
                    }
                }
                window
            })
            .collect());
    }

    let invalid =
        || bad("时间地图与字幕不匹配，无法完整生成回顾。请先核对字幕并重新生成学习地图。");
    if ranges.is_empty()
        || ranges
            .windows(2)
            .any(|w| num(&w[0]["start"]) >= num(&w[1]["start"]))
    {
        return Err(invalid());
    }
    let mut groups = vec![Vec::new(); ranges.len()];
    let mut group = 0;
    for (i, line) in lines.iter().enumerate() {
        let start = num(&line["start"]);
        // [start, next_start). Preserve the source's order for equal times.
        while group + 1 < ranges.len() && start >= num(&ranges[group + 1]["start"]) {
            group += 1;
        }
        let r = &ranges[group];
        if start < num(&r["start"]) - 1. || start > num(&r["end"]) + 1. {
            return Err(invalid());
        }
        groups[group].push(cue(i));
    }
    if groups.iter().any(Vec::is_empty) {
        return Err(invalid());
    }
    Ok(groups)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    #[test]
    fn paired_subtitles_with_the_same_clock_keep_both_translations() {
        let src = [
            json!({"start":0,"end":1,"text":"a"}),
            json!({"start":0,"end":1,"text":"b"}),
        ];
        let dst = [
            json!({"start":0,"end":1,"text":"甲"}),
            json!({"start":0,"end":1,"text":"乙"}),
        ];
        let range = [json!({"start":0,"end":1})];
        for mode in ["high", "all", "detailed"] {
            let grouped = partition(&src, &range, &dst, mode).unwrap();
            assert_eq!(grouped[0][0].translation, "甲");
            assert_eq!(grouped[0][1].translation, "乙");
        }
    }
    #[test]
    fn ambiguous_sparse_translation_falls_back_to_the_actual_source() {
        let src = [json!({"start":1.001,"end":2.0,"text":"original"})];
        let dst = [
            json!({"start":1.002,"end":3.0,"text":"A"}),
            json!({"start":1.004,"end":4.0,"text":"B"}),
        ];
        let range = [json!({"start":0,"end":2})];
        assert_eq!(
            partition(&src, &range, &dst, "high").unwrap()[0][0].translation,
            "original"
        );
    }
}
