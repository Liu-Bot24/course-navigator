//! Small, read-only context on either side of a recap. Its text is never
//! counted as a second assignment, and never comes from another generated note.
use super::{translation::estimate, Cue, Task};

const MAX_SIDE: usize = 420;
const BEFORE: &str = "Earlier speech (context only)";
const AFTER: &str = "Following speech (context only)";

pub(super) fn allowance(window: usize, output: u64, inputs: &[&str]) -> usize {
    // The supplied messages include the entire narration instruction.
    // Reserve completion tokens and chat framing.
    // Drop context before touching any of the assigned source or output budget.
    let window = if window == 0 { 16_384 } else { window };
    let reserve = usize::try_from(output).unwrap_or(usize::MAX);
    inputs
        .iter()
        .fold(
            window.saturating_sub(reserve).saturating_sub(256),
            |room, part| room.saturating_sub(estimate(part)),
        )
        .min(MAX_SIDE * 2)
}

fn side(lines: &[Cue<'_>], before: bool, limit: usize) -> String {
    let label = if before { BEFORE } else { AFTER };
    let mut available = limit.min(MAX_SIDE).saturating_sub(estimate(label) + 8);
    let mut text = Vec::new();
    for i in 0..lines.len() {
        let cue = &lines[if before { lines.len() - i - 1 } else { i }];
        let line = cue.source.trim();
        if line.is_empty() {
            continue;
        }
        let Some(rest) = available.checked_sub(estimate(line) + 3) else {
            break;
        };
        available = rest;
        text.push(line);
    }
    if text.is_empty() {
        return String::new();
    }
    if before {
        text.reverse();
    }
    let passage = text
        .join(" ")
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ");
    format!("{label}: {passage}")
}

pub(super) fn neighbors(tasks: &[Task<'_>], slot: usize, room: usize) -> String {
    if room == 0 {
        return String::new();
    }
    let current = &tasks[slot];
    let left = slot
        .checked_sub(1)
        .and_then(|i| tasks.get(i))
        .filter(|t| t.i + 1 == current.i);
    let right = tasks.get(slot + 1).filter(|t| current.i + 1 == t.i);
    let share = if left.is_some() && right.is_some() {
        room / 2
    } else {
        room
    };
    let before = |n| left.map(|t| side(&t.recap, true, n)).unwrap_or_default();
    let after = |n| right.map(|t| side(&t.recap, false, n)).unwrap_or_default();
    let mut earlier = before(share);
    let mut following = after(share);
    // An indivisible long cue can leave its share completely unused.
    // Prefer the preceding utterance when only one direction can fit.
    if share < room && following.is_empty() {
        earlier = before(room);
    }
    if share < room && earlier.is_empty() {
        following = after(room);
    }
    [earlier, following]
        .into_iter()
        .filter(|s| !s.is_empty())
        .collect::<Vec<_>>()
        .join("\n")
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::{json, Value};

    fn cue<'a>(line: &'a Value, s: &'a str) -> Cue<'a> {
        Cue {
            line,
            source: s,
            translation: "do not quote an inferred translation",
        }
    }

    #[test]
    fn contexts_are_bounded_nearest_first_but_read_in_chronological_order() {
        let line = json!({});
        let long = "a ".repeat(2000);
        let a = cue(&line, "first sentence.");
        let b = cue(&line, "next sentence.");
        let c = cue(&line, &long);
        let prev = side(&[c, a, b], true, 90);
        let next = side(&[a, b, c], false, 90);
        for part in [prev, next] {
            assert!(part.ends_with("first sentence. next sentence."));
            assert!(!part.contains("translation"));
            assert!(estimate(&part) <= 90);
        }
        assert!(side(&[a, c], true, 90).is_empty());
        assert!(side(&[a, b], false, 1).is_empty());
    }

    #[test]
    fn budget_honors_the_actual_output_reservation() {
        assert_eq!(allowance(8192, 8000, &["short"]), 0);
        assert_eq!(allowance(16000, 8000, &["short"]), MAX_SIDE * 2);
        assert_eq!(allowance(0, u64::MAX, &[]), 0);
        assert_eq!(allowance(32000, 8000, &[&"文".repeat(25000)]), 0);
    }
    #[test]
    fn recap_only_offers_unused_room_to_the_neighbor_that_fits() {
        let line = json!({});
        let long = "无".repeat(600);
        let excerpt = "段".repeat(60);
        let make = |i, source| Task {
            i,
            original: vec![],
            prose: vec![],
            recap: vec![cue(&line, source)],
            base: Value::Null,
            neighbor: String::new(),
        };
        for (left, right, expect) in [(&long, &excerpt, AFTER), (&excerpt, &long, BEFORE)] {
            let tasks = [make(0, left), make(1, "own"), make(2, right)];
            let text = neighbors(&tasks, 1, 112);
            assert_eq!(text, format!("{expect}: {excerpt}"));
            assert!(estimate(&text) <= 112);
        }
    }

    #[test]
    fn never_bridge_an_empty_topic_or_include_the_current_assignment() {
        let line = json!({});
        let make = |i, source| Task {
            i,
            original: vec![],
            prose: vec![],
            recap: vec![cue(&line, source)],
            base: Value::Null,
            neighbor: String::new(),
        };
        let tasks = [make(0, "first."), make(2, "second."), make(3, "third.")];
        assert!(neighbors(&tasks, 0, 500).is_empty());
        assert_eq!(neighbors(&tasks, 1, 500), format!("{AFTER}: third."));
        assert_eq!(neighbors(&tasks, 2, 500), format!("{BEFORE}: second."));
        assert!(neighbors(&tasks, 2, 0).is_empty());
    }
}
