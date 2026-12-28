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
            let word = text[..i].split_whitespace().next_back().unwrap_or("");
            if !rest.starts_with(char::is_whitespace)
                || word.contains('.')
                || word.chars().count() == 1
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
