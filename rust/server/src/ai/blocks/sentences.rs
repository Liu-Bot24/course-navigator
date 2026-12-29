//! An imported subtitle can end halfway through a sentence. Give the sentence
//! to one prose request, preserving the text, order and original cue times.
use super::{cjk, num, span, V};

#[derive(Clone, Copy)]
pub(super) struct Cue<'a> {
    pub line: &'a V,
    pub source: &'a str,
    pub translation: &'a str,
}

pub(super) fn pairs(lines: &[Cue<'_>]) -> String {
    lines
        .iter()
        .map(|x| {
            format!(
                "[{}] source: {}\ntranslation: {}",
                span(x.line),
                x.source,
                x.translation
            )
        })
        .collect::<Vec<_>>()
        .join("\n")
}

const STOPS: &[char] = &['.', '?', '!', '。', '？', '！'];
const CLOSE: &[char] = &['"', '\'', '”', '’', '」', '』', ')', '）', '】'];

fn cuts(text: &str) -> Vec<usize> {
    let mut result = Vec::new();
    for (i, stop) in text.match_indices(STOPS) {
        let end = i + stop.len();
        let rest = text[end..].trim_start_matches(CLOSE);
        if rest.trim().is_empty() || rest.starts_with(STOPS) {
            continue;
        }
        if stop == "." {
            // Ignore dotted initials, short titles, decimals, file names and links.
            let mut words = text[..i].split_whitespace().rev();
            let word = words.next().unwrap_or("");
            let numbered = word.chars().all(|c| c.is_ascii_digit())
                && words.next().is_none_or(|before| {
                    matches!(
                        before.to_ascii_lowercase().as_str(),
                        "chapter" | "section" | "part" | "step"
                    )
                });
            if !rest.starts_with(char::is_whitespace)
                || word.contains('.')
                || word.chars().count() == 1
                || numbered
                || matches!(
                    word,
                    "Mr" | "Ms" | "Mrs" | "Dr" | "Prof" | "St" | "etc" | "vs"
                )
                || rest.trim_start().starts_with(char::is_lowercase)
            {
                continue;
            }
        }
        result.push(text.len() - rest.len());
    }
    result
}

impl<'a> Cue<'a> {
    // A translation can rearrange or merge clauses. Only transfer a fragment
    // when both sides have the same number of internal sentence boundaries.
    fn split(&self, first: bool) -> Option<(Self, Self)> {
        let src = cuts(self.source);
        let dst = cuts(self.translation);
        if src.is_empty() || src.len() != dst.len() {
            return None;
        }
        let i = if first { 0 } else { src.len() - 1 };
        let (s1, s2) = self.source.split_at(src[i]);
        let (t1, t2) = self.translation.split_at(dst[i]);
        Some((
            Self {
                source: s1,
                translation: t1,
                ..*self
            },
            Self {
                source: s2.trim_start(),
                translation: t2.trim_start(),
                ..*self
            },
        ))
    }
}

pub(super) fn join<'a>(left: &mut Vec<Cue<'a>>, right: &mut Vec<Cue<'a>>) {
    let (Some(a), Some(b)) = (left.last().copied(), right.first().copied()) else {
        return;
    };
    let gap = num(&b.line["start"]) - num(&a.line["end"]);
    let finished = |s: &str| s.trim_end().trim_end_matches(CLOSE).ends_with(STOPS);
    if !(0.0..=2.0).contains(&gap)
        || a.source.trim().is_empty()
        || finished(a.source)
        || finished(a.translation)
        || !b
            .source
            .trim_start()
            .starts_with(|c: char| c.is_lowercase() || cjk(c))
    {
        return;
    }

    // Prefer finishing the current sentence. If the next cue is itself
    // unfinished, move a trailing clause of the previous cue forward instead.
    if let Some((prefix, rest)) = b.split(true) {
        left.push(prefix);
        right[0] = rest;
    } else if let Some((rest, tail)) = a.split(false) {
        *left.last_mut().unwrap() = rest;
        right.insert(0, tail);
    } else if right.len() > 1
        && finished(b.source)
        && finished(b.translation)
        && cuts(b.source).is_empty()
        && cuts(b.translation).is_empty()
    {
        left.push(right.remove(0));
    }
}

// A cue can close an example and immediately qualify it: "... is fine.
// But ...". In a stand-alone account that qualification belongs to the
// evaluation, not to the next illustration. Move it at most once, only when
// the same cue was split by join(), and only with a bilingual sentence end.
pub(super) fn finish_contrast<'a>(
    left: &mut Vec<Cue<'a>>,
    right: &mut Vec<Cue<'a>>,
    first_original: &V,
) {
    let (Some(prev), Some(first)) = (left.last().copied(), right.first().copied()) else {
        return;
    };
    if !std::ptr::eq(prev.line, first.line)
        || !std::ptr::eq(first.line, first_original)
        || !split_of_same_utterance(prev, first)
    {
        return;
    }
    let begins = first.source.trim_start().to_lowercase();
    if begins.starts_with("但凡")
        || ![
            "but ",
            "but,",
            "yet ",
            "yet,",
            "however,",
            "however ",
            "nevertheless,",
            "但",
            "可是",
            "不过",
            "不過",
            "然而",
            "しかし",
            "ただし",
            "でも",
        ]
        .iter()
        .any(|s| begins.starts_with(s))
    {
        return;
    }
    let complete = |s: &str| s.trim_end().trim_end_matches(CLOSE).ends_with(STOPS);
    let mut size = 0;
    for i in 0..right.len().min(2) {
        let cue = right[i];
        if i != 0 && !(0.0..=2.0).contains(&(num(&cue.line["start"]) - num(&first.line["end"]))) {
            return;
        }
        size += cue.source.chars().count() + cue.translation.chars().count();
        if size > 600 || num(&cue.line["end"]) - num(&first.line["start"]) > 20.0 {
            return;
        }
        if !cuts(cue.source).is_empty() || !cuts(cue.translation).is_empty() {
            if let Some((tail, rest)) = cue.split(true) {
                left.extend(right.drain(..i));
                left.push(tail);
                right[0] = rest;
            }
            return;
        }
        let (a, b) = (complete(cue.source), complete(cue.translation));
        if a || b {
            if a && b && i + 1 < right.len() {
                left.extend(right.drain(..=i));
            }
            return;
        }
    }
}

fn split_of_same_utterance(prev: Cue<'_>, next: Cue<'_>) -> bool {
    let original = super::string(&prev.line["text"]);
    !prev.source.trim().is_empty()
        && original
            .strip_prefix(prev.source)
            .is_some_and(|rest| rest.trim_start() == next.source)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn cue<'a>(line: &'a V, source: &'a str, translation: &'a str) -> Cue<'a> {
        Cue {
            line,
            source,
            translation,
        }
    }

    #[test]
    fn boundary_preserves_numbered_headings_and_short_qualifications() {
        assert!(cuts("10. Next topic").is_empty());
        assert!(cuts("12.3. Other topic").is_empty());
        assert!(cuts("Section 10. Next topic").is_empty());
        assert_eq!(cuts("We can stop. Another idea.").len(), 1);
        assert_eq!(cuts("It cost 80. Another idea.").len(), 1);
        for word in ["But,", "Yet,"] {
            let a = json!({"start":0,"end":3,"text":format!("This works. {word} only here.")});
            let b = json!({"start":3,"end":6,"text":"Another case."});
            let mut left = vec![cue(&a, "This works.", "可行。")];
            let tail = format!("{word} only here.");
            let mut right = vec![
                cue(&a, &tail, "但只限这里。"),
                cue(&b, "Another case.", "再看一例。"),
            ];
            finish_contrast(&mut left, &mut right, &a);
            assert_eq!(left.len(), 2);
            assert_eq!(right[0].source, "Another case.");
        }
    }

    #[test]
    fn the_short_contrast_ends_before_the_next_demonstration() {
        let a = json!({"start":1,"end":4,"text":"It works. But another choice"});
        let b = json!({"start":4,"end":9,"text":"is possible. Consider this route."});
        let mut left = vec![cue(&a, "It works.", "这可行。")];
        let mut right = vec![
            cue(&a, "But another choice", "但还有"),
            cue(
                &b,
                "is possible. Consider this route.",
                "另一种选择。看看这条路线。",
            ),
        ];
        finish_contrast(&mut left, &mut right, &a);
        assert_eq!(
            left.iter().map(|x| x.source).collect::<Vec<_>>().join(" "),
            "It works. But another choice is possible."
        );
        assert_eq!(left.last().unwrap().translation, "另一种选择。");
        assert_eq!(right.len(), 1);
        assert_eq!(right[0].source, "Consider this route.");
        assert_eq!(right[0].translation, "看看这条路线。");
    }

    #[test]
    fn ambiguous_or_unfinished_contrasts_do_not_move() {
        for (prefix, rest, tr, delay) in [
            ("But next", "we turn", "转向", 0),
            ("But next", "we turn. Another step.", "换个做法", 0),
            (
                "But next",
                "we turn. Another step.",
                "换个做法。下一步。",
                9,
            ),
            ("Another", "topic. Another step.", "话题。下一步。", 0),
            ("Butter", "melts. Another step.", "融化。下一步。", 0),
        ] {
            let a = json!({"start":0,"end":3,"text":format!("Ready. {prefix}")});
            let b = json!({"start":3+delay,"end":9+delay,"text":rest});
            let mut left = vec![cue(&a, "Ready.", "就绪。")];
            let mut right = vec![cue(&a, prefix, "接着"), cue(&b, rest, tr)];
            let keep = (pairs(&left), pairs(&right));
            finish_contrast(&mut left, &mut right, &a);
            assert_eq!((pairs(&left), pairs(&right)), keep);
        }
        let one = json!({"start":0,"end":3,"text":"Ready. But wait."});
        let mut left = vec![cue(&one, "Ready.", "就绪。")];
        let mut right = vec![cue(&one, "But wait.", "但请等一下。")];
        finish_contrast(&mut left, &mut right, &one);
        assert_eq!(right.len(), 1);
    }

    #[test]
    fn connects_a_split_predicate_without_borrowing_the_next_example() {
        let a = json!({"start":0,"end":5});
        let b = json!({"start":6,"end":10});
        let mut left = vec![cue(&a, "Show what you are", "展示自己")];
        let mut right = vec![cue(
            &b,
            "most proud of. A second exercise.",
            "最自豪的事。第二个练习。",
        )];
        join(&mut left, &mut right);
        assert_eq!(left[1].source, "most proud of.");
        assert_eq!(left[1].translation, "最自豪的事。");
        assert_eq!(right[0].source, "A second exercise.");
        assert!(pairs(&left).contains("[00:06-00:10] source: most proud of."));
        assert_eq!(right[0].translation, "第二个练习。");
        assert_eq!(a["end"], 5);
    }

    #[test]
    fn joins_forward_if_the_next_cue_has_no_break() {
        let a = json!({"start":0,"end":3});
        let b = json!({"start":3,"end":9});
        let mut left = vec![cue(&a, "It can be wrong. But it also", "它会犯错。但它也")];
        let mut right = vec![cue(&b, "helps with research and", "有助于研究和")];
        join(&mut left, &mut right);
        assert_eq!(left[0].source, "It can be wrong.");
        assert_eq!(right[0].source, "But it also");
        assert_eq!(right[1].source, "helps with research and");
        assert_eq!(right[0].translation, "但它也");
        assert_eq!(span(right[0].line), "00:00-00:03");
    }

    #[test]
    fn a_whole_continuation_never_empties_a_block() {
        let a = json!({"start":0,"end":5});
        let b = json!({"start":5,"end":9});
        let c = json!({"start":9,"end":12});
        let mut left = vec![cue(&a, "这些错例并不能", "这些错例并不能")];
        let mut right = vec![cue(&b, "代表总体能力。", "代表总体能力。")];
        join(&mut left, &mut right);
        assert_eq!(right.len(), 1);
        right.push(cue(&c, "例如。", "例如。"));
        join(&mut left, &mut right);
        assert_eq!(left[1].source, "代表总体能力。");
        assert_eq!(right[0].source, "例如。");
    }

    #[test]
    fn preserves_overlaps_pauses_completed_quotes_and_uncertain_alignment() {
        let a = json!({"start":0,"end":5});
        for (begin, src, other, translation) in [
            (4, "Yet", "one. Next.", "一。下。"),
            (8, "Yet", "one. Next.", "一。下。"),
            (5, "He says “Finish.”", "one. Next.", "一。下。"),
            (5, "Yet", "Another example. Next.", "另一个例子。下。"),
            (5, "Yet", "one. Next.", "一句话"),
            (5, "Yet", "one. Next.", "一。另。下。"),
            (5, "Yet", "at 3.14 or 2.71", "在 3.14 或 2.71"),
            (5, "Yet", "a Mr. Smith", "一位先生。后半"),
        ] {
            let b = json!({"start":begin,"end":10});
            let mut left = vec![cue(&a, src, src)];
            let mut right = vec![cue(&b, other, translation)];
            let before = (pairs(&left), pairs(&right));
            join(&mut left, &mut right);
            assert_eq!((pairs(&left), pairs(&right)), before);
        }
        assert!(cuts("U.S. Dollar 1.23 at e.g. Seattle").is_empty());
        assert!(cuts("Dr. Jones").is_empty());
    }
}
