//! WebVTT/SRT and source track selection.
use crate::string;
use regex::Regex;
use serde_json::{json, Value as V};
use std::sync::LazyLock;

static TIMING: LazyLock<Regex> = LazyLock::new(|| {
    let time = r"((?:[0-9]{1,2}:)?[0-9]{2}:[0-9]{2}[.,][0-9]{1,3})";
    Regex::new(&format!(r"{time}\s+-->\s+{time}")).unwrap()
});
static TAG: LazyLock<Regex> = LazyLock::new(|| Regex::new("<[^>]+>").unwrap());
fn seconds(time: &str) -> f64 {
    time.replace(',', ".")
        .split(':')
        .fold(0., |t, p| 60. * t + p.parse::<f64>().unwrap())
}

struct Cue {
    start: f64,
    end: f64,
    text: String,
}
pub fn parse(raw: &str, format: &str) -> Result<V, String> {
    let fmt = format.trim_start_matches('.').to_lowercase();
    if !matches!(fmt.as_str(), "srt" | "vtt") {
        return Err(format!("Unsupported subtitle format: {format}"));
    }
    let raw = raw
        .replace('\u{feff}', "")
        .replace("\r\n", "\n")
        .replace('\r', "\n");
    let lines: Vec<_> = raw.lines().collect();
    let mut cues = Vec::new();
    let mut i = 0;
    while i < lines.len() {
        let line = lines[i];
        i += 1;
        let Some(m) = TIMING.captures(line) else {
            continue;
        };
        if fmt == "vtt"
            && lines
                .get(i)
                .is_some_and(|s| !s.is_empty() && s.trim().is_empty())
        {
            i += 1
        }
        let mut text = String::new();
        while let Some(line) = lines.get(i) {
            let line = line.trim();
            if line.is_empty()
                || TIMING.is_match(line)
                || (line.chars().all(char::is_numeric)
                    && lines.get(i + 1).is_some_and(|s| TIMING.is_match(s)))
            {
                break;
            }
            if !line.starts_with("NOTE") && !line.starts_with("STYLE") {
                text.push(' ');
                text.push_str(&TAG.replace_all(line, ""))
            }
            i += 1;
        }
        let text = text.split_whitespace().collect::<Vec<_>>().join(" ");
        if !text.is_empty() {
            cues.push(Cue {
                start: seconds(&m[1]),
                end: seconds(&m[2]),
                text,
            })
        }
    }
    cues.sort_by(|a, b| {
        a.start
            .total_cmp(&b.start)
            .then(a.end.total_cmp(&b.end))
            .then_with(|| a.text.chars().count().cmp(&b.text.chars().count()))
    });
    let mut merged: Vec<Cue> = vec![];
    let mut last = 0.;
    for c in cues {
        if let Some(p) = merged.last_mut() {
            if c.start <= p.end + 0.001 && (c.start - last).abs() <= 0.2 {
                if c.text.starts_with(&p.text) {
                    p.text = c.text;
                    p.end = p.end.max(c.end);
                    last = c.start;
                    continue;
                }
                if p.text.starts_with(&c.text) {
                    continue;
                }
            }
        }
        last = c.start;
        merged.push(c);
    }
    let mut end = f64::NEG_INFINITY;
    let mut recent = vec![];
    let mut result = vec![];
    for c in &merged {
        if c.start > end {
            recent.clear()
        }
        end = end.max(c.end);
        let words: Vec<_> = c.text.split_whitespace().collect();
        let n = (3..=words.len().min(recent.len()))
            .rev()
            .find(|n| recent.ends_with(&words[..*n]))
            .unwrap_or(0);
        if n < words.len() {
            result.push(json!({"start":c.start,"end":c.end,"text":words[n..].join(" ")}));
            recent.extend_from_slice(&words[n..]);
            recent.drain(..recent.len().saturating_sub(60));
        }
    }
    Ok(V::Array(result))
}
pub fn language(value: &str) -> Option<String> {
    static RE: LazyLock<Regex> =
        LazyLock::new(|| Regex::new("^[A-Za-z]{2,3}(?:-[A-Za-z0-9]{2,8})*$").unwrap());
    let mut tag = value.trim().replace('_', "-");
    if tag.to_ascii_lowercase().starts_with("ai-") {
        tag.drain(..3);
    }
    (RE.is_match(&tag) && !matches!(tag.to_ascii_lowercase().as_str(), "und" | "mul" | "zxx"))
        .then_some(tag)
}
pub fn is_caption_track(name: &str) -> bool {
    !matches!(
        name.trim().to_ascii_lowercase().as_str(),
        "" | "danmaku" | "live_chat" | "comments" | "rechat"
    )
}
fn tracks<'a>(m: &'a V, key: &str) -> Vec<&'a str> {
    m[key]
        .as_array()
        .into_iter()
        .flatten()
        .map(string)
        .filter(|s| is_caption_track(s))
        .collect()
}
pub fn has_tracks(m: &V) -> bool {
    !tracks(m, "subtitles").is_empty() || !tracks(m, "automatic_captions").is_empty()
}
fn base(s: &str) -> &str {
    s.split('-').next().unwrap()
}
fn preferred<'a>(all: &[&'a str], order: &[&str]) -> Option<&'a str> {
    for p in order {
        if let Some(&s) = all.iter().rev().find(|s| s.eq_ignore_ascii_case(p)) {
            return Some(s);
        }
    }
    for p in order {
        if let Some(&s) = all.iter().find(|s| {
            base(s).eq_ignore_ascii_case(base(p))
                || s.eq_ignore_ascii_case(&format!("ai-{}", base(p)))
        }) {
            return Some(s);
        }
    }
    None
}
pub fn choose<'a>(m: &'a V, request: &'a str) -> &'a str {
    if !matches!(request, "" | "auto") {
        return request;
    }
    let manual = tracks(m, "subtitles");
    let auto = tracks(m, "automatic_captions");
    let all = [manual.as_slice(), auto.as_slice()].concat();
    let src = string(&m["language"]).trim();
    if m["extractor"] == "youtube" {
        // yt-dlp can offer a translated track for every target language.
        // A human-made track in the spoken language takes precedence over
        // YouTube's automatic source track, then any language preference.
        let original = auto
            .iter()
            .filter_map(|&tag| Some((tag, tag.strip_suffix("-orig")?)))
            .find(|(_, lang)| {
                language(src).is_none() || base(lang).eq_ignore_ascii_case(base(src))
            });
        if let Some((tag, lang)) = original {
            return preferred(&manual, &[lang]).unwrap_or(tag);
        }
        if language(src).is_some() {
            if let Some(tag) = preferred(&manual, &[src]) {
                return tag;
            }
        }
    }
    if !src.is_empty() {
        if all.contains(&src) {
            return src;
        }
        if let Some(s) = all.iter().find(|s| base(s) == base(src)) {
            return s;
        }
    }
    if string(&m["extractor"]).to_lowercase().starts_with("bili")
        || ["title", "channel", "creator", "uploader"].iter().any(|k| {
            string(&m[k])
                .chars()
                .any(|c| ('\u{4e00}'..='\u{9fff}').contains(&c))
        })
    {
        if let Some(s) = preferred(
            &all,
            &["ai-zh", "zh-Hans", "zh-CN", "zh", "zh-Hant", "zh-TW"],
        ) {
            return s;
        }
    }
    for t in [manual, auto] {
        if !t.is_empty() {
            return preferred(
                &t,
                &[
                    "zh-Hans", "zh-CN", "ai-zh", "zh", "zh-Hant", "zh-TW", "en", "ja",
                ],
            )
            .unwrap_or(t[0]);
        }
    }
    if ["subtitles", "automatic_captions"]
        .iter()
        .any(|k| m[k].as_array().is_some_and(|a| !a.is_empty()))
    {
        "all,-danmaku,-live_chat,-comments,-rechat"
    } else if src.is_empty() {
        "en"
    } else {
        src
    }
}
#[test]
fn youtube_source_is_not_an_auto_translation() {
    let mut m = json!({"extractor":"youtube","subtitles":["live_chat"],"automatic_captions":["de","en","ja","ja-orig","zh-Hans"]});
    assert_eq!(choose(&m, "auto"), "ja-orig");
    assert_eq!(choose(&m, "de"), "de");
    m["subtitles"] = json!(["en", "ja"]);
    assert_eq!(choose(&m, "auto"), "ja");
    m["language"] = json!("en-US");
    assert_eq!(choose(&m, "auto"), "en");
    m["subtitles"] = json!(["live_chat"]);
    m["automatic_captions"] = json!(["en", "en-US-orig", "zh"]);
    assert_eq!(choose(&m, "auto"), "en-US-orig");
    m["extractor"] = json!("Other");
    assert_eq!(choose(&m, "auto"), "en");
}
#[test]
fn priority() {
    let mut m = json!({"subtitles":["danmaku"]});
    assert!(!has_tracks(&m));
    assert!(choose(&m, "auto").starts_with("all,"));
    m["automatic_captions"] = json!(["en", "ai-zh", "es-MX"]);
    m["extractor"] = json!("Bilibili");
    assert_eq!(choose(&m, "auto"), "ai-zh");
    m["language"] = json!("es");
    assert_eq!(choose(&m, "auto"), "es-MX");
    m["language"] = json!("en");
    assert_eq!(choose(&m, "auto"), "en");
    assert_eq!(choose(&m, "ja"), "ja");
    assert_eq!(language("ai-zh_Hans").unwrap(), "zh-Hans");
    assert_eq!(language("und"), None);
}
