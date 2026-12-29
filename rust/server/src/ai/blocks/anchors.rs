//! Refine child navigation against the captions without moving block boundaries.
use super::{calibrate, list, num, string, translation, V};
use serde_json::json;

// If an index would crowd out the answer, keep the established block-only
// request. Never ask for line references to text the model did not receive.
pub(super) fn add_index<'a>(
    system: &mut String,
    user: &mut String,
    lines: &'a [V],
    window: usize,
    output: u64,
) -> &'a [V] {
    let rules = include_str!("../prompts/outline_cues.txt");
    let window = if window == 0 { 16_384 } else { window };
    // Keep the original safety margin for ordinary outlines. Larger
    // configured completions must also fit before adding a caption index.
    let reserve = usize::try_from(output).unwrap_or(usize::MAX).max(7200);
    let remaining = window.saturating_sub(reserve).saturating_sub(
        translation::estimate(system) + translation::estimate(user) + translation::estimate(rules),
    );
    let mut available = remaining.saturating_mul(3) / 4;
    let mut index = String::from("\nNumbered transcript cues in this index:\n");
    if lines.is_empty() || lines.len() > available / 4 {
        return &[];
    }
    for (i, line) in lines.iter().enumerate() {
        let s = format!(
            "{}. [{}] {}\n",
            i + 1,
            translation::time(num(&line["start"])),
            string(&line["text"])
                .split_whitespace()
                .collect::<Vec<_>>()
                .join(" ")
        );
        let Some(rest) = available.checked_sub(translation::estimate(&s) + 4) else {
            return &[];
        };
        available = rest;
        index.push_str(&s);
    }
    system.push_str("\n\n");
    system.push_str(rules);
    user.push_str(&index);
    lines
}

fn plain(s: &str) -> String {
    s.split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .to_lowercase()
}

fn position(source: &[V], raw: &V, node: &V) -> Option<f64> {
    // The server, not a generated clock, supplies the exact start. Do not
    // relocate a topic on the strength of an unverified number or paraphrase.
    let n = usize::try_from(raw["cue"].as_u64()?).ok()?.checked_sub(1)?;
    let line = source.get(n)?;
    let start = line["start"].as_f64()?;
    if start < node["start"].as_f64()? || start >= node["end"].as_f64()? {
        return None;
    }
    let quote = plain(raw["quote"].as_str()?);
    if quote.chars().filter(|c| c.is_alphanumeric()).count() < 3
        || !plain(line["text"].as_str()?).contains(&quote)
    {
        return None;
    }
    Some(start)
}

fn trim_end(node: &mut V, end: f64) {
    if num(&node["end"]) <= end {
        return;
    }
    node["end"] = json!(end);
    if let Some(children) = node["children"].as_array_mut() {
        for child in children {
            trim_end(child, end);
        }
    }
}

// Resolve verified evidence bottom-up, before applying any inherited times.
// An unlocated child cannot pull a verified parent back to the block opening.
fn locate(node: &mut V, raw: &V, source: &[V], root: bool) -> Option<f64> {
    let (a, z) = (num(&node["start"]), num(&node["end"]));
    let mut first = position(source, raw, node);
    if let Some(children) = node["children"].as_array_mut() {
        let mut all_verified = true;
        for (child, entry) in children
            .iter_mut()
            .zip(list(&raw["children"]).iter().filter(|c| c.is_object()))
        {
            if let Some(t) = locate(child, entry, source, false).filter(|t| (a..z).contains(t)) {
                first = Some(first.map_or(t, |p| p.min(t)));
            } else {
                all_verified = false;
            }
        }
        // A reversed pair of verified topics is an ordering error. Restore
        // the order of the speech, keeping ties and each subtree intact.
        if all_verified {
            children.sort_by(|x, y| num(&x["start"]).total_cmp(&num(&y["start"])));
        }
    }
    if !root {
        if let Some(at) = first {
            node["start"] = json!(at);
        }
    }
    first
}

// Propagate the latest position in reading order, not just the previous
// heading. Keep shared-caption siblings together until a later cue starts.
fn align(node: &mut V, floor: f64) -> f64 {
    let mut start = num(&node["start"]);
    if floor > start && floor < num(&node["end"]) {
        start = floor;
        node["start"] = json!(start);
    }
    let mut latest = start;
    if let Some(children) = node["children"].as_array_mut() {
        let mut group_start = 0;
        let mut group_latest = f64::NEG_INFINITY;
        for i in 0..children.len() {
            let last = align(&mut children[i], latest);
            let current = num(&children[i]["start"]);
            latest = latest.max(last);
            // Several details can share a single caption. Close the entire
            // group together so its first button cannot stay active too long.
            // A sibling without a quote may share the final cue of the
            // preceding subtree. Close both on the next distinct cue.
            if i > 0 && group_latest < current {
                for previous in &mut children[group_start..i] {
                    trim_end(previous, current);
                }
                group_start = i;
                group_latest = last;
            } else {
                group_latest = group_latest.max(last);
            }
        }
    }
    latest
}

pub(super) fn timed(raw: &V, validated: &V, blocks: &[V], source: &[V]) -> V {
    let mut adjusted = calibrate(validated, blocks);
    if !source.is_empty() {
        locate(&mut adjusted, raw, source, true);
        let start = num(&adjusted["start"]);
        align(&mut adjusted, start);
    }
    adjusted
}

#[cfg(test)]
mod tests {
    use super::super::normalize_outline;
    use super::*;

    #[test]
    fn an_unlocated_sibling_cannot_hide_the_next_verified_topic() {
        let blocks = [json!({"id":"block-1","start":0.0,"end":80.0})];
        let source = [
            json!({"start":20,"text":"first"}),
            json!({"start":40,"text":"example"}),
            json!({"start":60,"text":"third"}),
        ];
        let raw = json!({"id":"block-1","children":[
            {"id":"block-1-a","cue":1,"quote":"first","children":[{"id":"block-1-a1","cue":2,"quote":"example"}]},
            {"id":"block-1-b"},
            {"id":"block-1-c","cue":3,"quote":"third"}
        ]});
        let v = timed(&raw, &normalize_outline(&raw), &blocks, &source);
        let kids = &v["children"];
        assert_eq!(kids[1]["start"], 40.);
        assert_eq!(kids[0]["end"], 60.);
        assert_eq!(kids[0]["children"][0]["end"], 60.);
        assert_eq!(kids[1]["end"], 60.);
    }
    #[test]
    fn verified_sibling_times_follow_speech_instead_of_erasing_an_earlier_quote() {
        let blocks = [json!({"id":"block-1","start":0.0,"end":80.0})];
        let source = [
            json!({"start":20,"text":"earlier"}),
            json!({"start":40,"text":"later"}),
        ];
        let raw = json!({"id":"block-1","children":[
            {"id":"block-1-late","cue":2,"quote":"later"},
            {"id":"block-1-early","cue":1,"quote":"earlier"}
        ]});
        let v = timed(&raw, &normalize_outline(&raw), &blocks, &source);
        let kids = &v["children"];
        assert_eq!(kids[0]["id"], "block-1-early");
        assert_eq!(kids[0]["start"], 20.);
        assert_eq!(kids[1]["start"], 40.);
    }
    #[test]
    fn navigation_follows_the_previous_subtree_and_promotes_real_descendants() {
        let blocks = [json!({"id":"block-1","start":0.0,"end":80.0})];
        let source = [
            json!({"start":20.0,"text":"lead"}),
            json!({"start":40.0,"text":"example"}),
            json!({"start":60.0,"text":"return"}),
        ];
        let mut raw = json!({"id":"block-1","children":[
           {"id":"block-1-a","cue":1,"quote":"lead","children":[{"id":"block-1-a1","cue":2,"quote":"example"}]},
           {"id":"block-1-b"}
        ]});
        let first = timed(&raw, &normalize_outline(&raw), &blocks, &source);
        assert_eq!(first["children"][1]["start"], 40.);
        raw["children"][1]["children"] = json!([{"id":"block-1-b1","cue":3,"quote":"return"}]);
        let next = timed(&raw, &normalize_outline(&raw), &blocks, &source);
        assert_eq!(next["start"], 0.);
        assert_eq!(next["children"][1]["start"], 60.);
        assert_eq!(next["children"][0]["end"], 60.);
        assert_eq!(next["children"][0]["children"][0]["end"], 60.);
    }

    #[test]
    fn navigation_narrows_a_grandchild_only_when_its_owning_interval_is_unambiguous() {
        let blocks = [
            json!({"id":"block-1","start":0.0,"end":40.0}),
            json!({"id":"block-2","start":40.0,"end":80.0}),
        ];
        let mut raw = json!({"id":"block-1_block-2","start":0,"end":80,"children":[
           {"id":"block-1-a","start":0,"end":40},
           {"id":"block-1_block-2-b","start":40,"end":80,"children":[
             {"id":"block-1_block-2-sub","start":60,"end":80}
           ]}
        ]});
        let fixed = timed(&raw, &normalize_outline(&raw), &blocks, &[]);
        assert_eq!(fixed["start"], 0.);
        assert_eq!(fixed["end"], 80.);
        assert_eq!(fixed["children"][1]["start"], 40.);
        assert_eq!(fixed["children"][1]["children"][0]["start"], 40.);
        raw["children"][1]["children"][0]["start"] = json!(25.0);
        let cross = timed(&raw, &normalize_outline(&raw), &blocks, &[]);
        assert_eq!(cross["children"][1]["start"], 0.);
    }

    #[test]
    fn no_evidence_or_malformed_evidence_keeps_block_start() {
        let block = json!({"id":"block-4","start":4.2,"end":10.3});
        let source = [
            json!({"start":0.0,"text":"wrong block"}),
            json!({"start":5.6,"text":"this clue is valid"}),
            json!({"start":10.3,"text":"next block"}),
        ];
        for (cue, quote) in [
            (json!(0), "valid"),
            (json!(1), "wrong block"),
            (json!(3), "next block"),
            (json!(2), "different"),
            (json!(2), ""),
            (json!(4), "valid"),
            (json!(1.2), "valid"),
            (json!(-1), "valid"),
            (json!(null), "valid"),
        ] {
            let raw =
                json!({"id":"block-4","children":[{"id":"block-4-test","cue":cue,"quote":quote}]});
            let node = normalize_outline(&raw);
            let range = std::slice::from_ref(&block);
            let fixed = timed(&raw, &node, range, &source);
            assert_eq!(fixed, calibrate(&node, range));
            assert!(fixed["children"][0].get("quote").is_none());
        }
    }

    #[test]
    fn missing_nested_evidence_cannot_rewind_a_verified_parent_or_sibling() {
        let blocks = [json!({"id":"block-1","start":1.9,"end":61})];
        let source = [
            json!({"start":20.0,"text":"Previous point"}),
            json!({"start":33.7,"text":"Hard questions"}),
            json!({"start":48.8,"text":"Next example"}),
        ];
        let raw = json!({"id":"block-1","children":[
            {"id":"block-1-prior","cue":1,"quote":"Previous point"},
            {"id":"block-1-main","cue":2,"quote":"Hard questions","children":[
                {"id":"block-1-detail","cue":1,"quote":"absent evidence"}
            ]},
            {"id":"block-1-no-evidence"},
            {"id":"block-1-next","cue":3,"quote":"Next example"}
        ]});
        let fixed = timed(&raw, &normalize_outline(&raw), &blocks, &source);
        let items = &fixed["children"];
        assert_eq!(fixed["start"], 1.9);
        assert_eq!(items[1]["start"], 33.7);
        assert_eq!(items[1]["children"][0]["start"], 33.7);
        assert_eq!(items[2]["start"], 33.7);
        assert_eq!(items[0]["end"], 33.7);
        assert_eq!(items[1]["end"], 48.8);
        assert_eq!(items[1]["children"][0]["end"], 48.8);
        assert_eq!(items[2]["end"], 48.8);
        assert_eq!(items[3]["start"], 48.8);
    }

    #[test]
    fn a_verified_earlier_detail_still_takes_precedence_over_a_later_parent() {
        let blocks = [json!({"id":"block-1","start":0.0,"end":60})];
        let source = [
            json!({"start":8.5,"text":"First detail"}),
            json!({"start":20.0,"text":"Later wording"}),
        ];
        let raw = json!({"id":"block-1","children":[
            {"id":"block-1-main","cue":2,"quote":"Later wording","children":[
                {"id":"block-1-first","cue":1,"quote":"First detail"}
            ]}
        ]});
        let fixed = timed(&raw, &normalize_outline(&raw), &blocks, &source);
        assert_eq!(fixed["children"][0]["start"], 8.5);
        assert_eq!(fixed["children"][0]["children"][0]["start"], 8.5);
    }

    #[test]
    fn nested_references_preserve_time_ranges_and_honor_source_order() {
        let blocks = [json!({"id":"block-2","start":0,"end":50})];
        let source = [
            json!({"start":1.25,"text":"First case"}),
            json!({"start":10.50,"text":"A detail"}),
            json!({"start":21.75,"text":"Other case"}),
        ];
        let raw = json!({"id":"block-2","children":[
            {"id":"block-2-one","cue":1,"quote":"FIRST case","children":[
                {"id":"block-2-detail","cue":2,"quote":"a detail"}]},
            {"id":"block-2-two","cue":3,"quote":"other case"}
        ]});
        let node = normalize_outline(&raw);
        let fixed = timed(&raw, &node, &blocks, &source);
        assert_eq!(fixed["children"][0]["start"], 1.25);
        assert_eq!(fixed["children"][0]["children"][0]["start"], 10.50);
        assert_eq!(fixed["children"][0]["children"][0]["end"], 21.75);
        assert_eq!(fixed["children"][1]["start"], 21.75);
        assert_eq!(timed(&raw, &node, &blocks, &[]), calibrate(&node, &blocks));
    }

    #[test]
    fn two_topics_beginning_in_one_caption_end_when_the_next_topic_begins() {
        let blocks = [json!({"id":"block-1","start":0,"end":60})];
        let source = [
            json!({"start":12,"text":"one thing and another"}),
            json!({"start":31.25,"text":"later example"}),
        ];
        let raw = json!({"id":"block-1","children":[
            {"id":"block-1-a","cue":1,"quote":"one thing"},
            {"id":"block-1-b","cue":1,"quote":"another"},
            {"id":"block-1-c","cue":2,"quote":"later example"}
        ]});
        let fixed = timed(&raw, &normalize_outline(&raw), &blocks, &source);
        for n in &fixed["children"].as_array().unwrap()[..2] {
            assert_eq!(n["start"], 12.0);
            assert_eq!(n["end"], 31.25);
        }
    }

    #[test]
    fn cue_index_has_a_bounded_context_fallback() {
        let mut s = String::from("system");
        let mut u = String::from("user");
        let lines = [json!({"start":61.9,"text":"human\nvoice"})];
        assert!(add_index(&mut s, &mut u, &lines, 4096, 5000).is_empty());
        assert!(add_index(&mut s, &mut u, &lines, 16000, 15999).is_empty());
        assert_eq!(s, "system");
        assert_eq!(u, "user");
        assert_eq!(add_index(&mut s, &mut u, &lines, 32000, 7200), &lines);
        assert!(u.ends_with("1. [01:01] human voice\n"));
        assert!(s.contains("\"quote\""));
    }
}
