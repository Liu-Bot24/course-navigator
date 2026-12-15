//! OpenCC-Python-Reimplemented 0.1.7 t2s. Match longest phrases first,
//! left to right on ties, then convert unmatched characters only.
use std::{collections::HashMap, sync::LazyLock};
const PHRASES: &str = include_str!("../opencc/TSPhrases.txt");
const CHARS: &str = include_str!("../opencc/TSCharacters.txt");
type Map = HashMap<&'static str, &'static str>;
fn table(s: &'static str) -> Map {
    s.lines()
        .filter_map(|l| {
            let mut parts = l.split_whitespace();
            Some((parts.next()?, parts.next()?))
        })
        .collect()
}
static WORDS: LazyLock<Map> = LazyLock::new(|| table(PHRASES));
static SINGLE: LazyLock<Map> = LazyLock::new(|| table(CHARS));
static MAX: LazyLock<usize> =
    LazyLock::new(|| WORDS.keys().map(|k| k.chars().count()).max().unwrap());
pub fn convert(s: &str) -> String {
    let mut offsets: Vec<_> = s.char_indices().map(|(i, _)| i).collect();
    let n = offsets.len();
    offsets.push(s.len());
    let mut slots = vec![None; n];
    for len in (2..=(*MAX).min(n)).rev() {
        for i in 0..=n - len {
            if let Some(value) = WORDS.get(&s[offsets[i]..offsets[i + len]]) {
                if slots[i..i + len].iter().all(Option::is_none) {
                    slots[i..i + len].fill(Some(""));
                    slots[i] = Some(*value)
                }
            }
        }
    }
    let mut out = String::new();
    for (i, v) in slots.into_iter().enumerate() {
        let c = &s[offsets[i]..offsets[i + 1]];
        out.push_str(v.unwrap_or_else(|| SINGLE.get(c).copied().unwrap_or(c)));
    }
    out
}
#[test]
fn python_golden() {
    use sha2::{Digest, Sha256};
    let mut sha = Sha256::new();
    for s in CHARS
        .lines()
        .chain(PHRASES.lines())
        .filter_map(|l| l.split_whitespace().next())
        .chain(["繁體中文裡的頭髮、乾燥與乾隆", "這是臺灣的資訊科技課程。"])
    {
        sha.update(format!("{s}\t{}\n", convert(s)))
    }
    assert_eq!(
        format!("{:x}", sha.finalize()),
        "b2ab58476cae684f74577be6bef96f23dd1efceb283d5a813139749892b2984e"
    )
}
