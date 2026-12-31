use crate::{bad, inputs::study_input, string, Result};
use chrono::{DateTime, Local, NaiveDate, NaiveDateTime};
use serde_json::{json, Value as V};
use std::{
    fs,
    path::{Path, PathBuf},
};
use unicode_casefold::UnicodeCaseFold;
pub(crate) type SortKey = (String, String, bool, f64, i64);
pub(crate) fn sort_key(v: &V) -> SortKey {
    let group = string(&v["collection_group_title"]);
    let collection = string(&v["collection_title"]);
    let index = v["course_index"].as_f64();
    let s = string(&v["created_at"]);
    let time = DateTime::parse_from_rfc3339(s)
        .map(|d| d.timestamp_micros())
        .ok()
        .or_else(|| {
            let d = s
                .parse::<NaiveDateTime>()
                .ok()
                .or_else(|| s.parse::<NaiveDate>().ok()?.and_hms_opt(0, 0, 0))?;
            Some(d.and_local_timezone(Local).earliest()?.timestamp_micros())
        })
        .unwrap_or(0);
    (
        group.case_fold().collect(),
        if collection.is_empty() {
            "未归档".into()
        } else {
            collection.case_fold().collect()
        },
        index.is_none(),
        index
            .or_else(|| v["sort_order"].as_f64())
            .unwrap_or(f64::INFINITY),
        -time,
    )
}
pub fn local(v: &V) -> bool {
    string(&v["source_url"]).starts_with("local-video://")
}
pub fn external(v: &V) -> bool {
    v["video_source_type"] == "external"
        || string(&v["source_url"]).starts_with("external-video://")
}
pub fn video_path(v: &V, root: &Path) -> Option<PathBuf> {
    let raw = v["local_video_path"].as_str()?;
    let path = if let Some(tail) = raw.strip_prefix("~/") {
        std::env::home_dir()?.join(tail)
    } else {
        PathBuf::from(raw)
    };
    let target = if external(v) || path.is_absolute() || !root.join(&path).exists() {
        path
    } else {
        root.join(path)
    };
    let target = dunce::canonicalize(target).ok()?;
    if !target.is_file() {
        return None;
    }
    if external(v) {
        if !matches!(
            target.extension()?.to_str()?.to_ascii_lowercase().as_str(),
            "mp4" | "m4v" | "mov" | "webm" | "mkv" | "avi" | "wmv"
        ) {
            return None;
        }
    } else if !dunce::canonicalize(root.join("downloads")).is_ok_and(|d| target.starts_with(d)) {
        // v1 center videos are immutable objects. Only accept digest names,
        // never an arbitrary path under the broader share.
        let name = target.file_stem()?.to_str()?;
        if !root.join("catalog.json").is_file()
            || target.parent() != Some(root.join("videos").as_path())
            || name.len() != 64
            || !name.bytes().all(|b| b.is_ascii_hexdigit())
        {
            return None;
        }
    }
    Some(if external(v) {
        crate::library::ordinary_unc_path(target)
    } else {
        target
    })
}
pub(crate) fn matching_files(dir: &Path, key: &str) -> Vec<PathBuf> {
    let prefix = format!("{key}.");
    let mut paths: Vec<_> = fs::read_dir(dir)
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|e| {
            let name = e.file_name();
            let name = name.to_str()?;
            ((name == key || name.starts_with(&prefix)) && e.file_type().ok()?.is_file())
                .then(|| e.path())
        })
        .collect();
    paths.sort();
    paths
}
pub(crate) fn recover_path(v: &V, root: &Path) -> Option<String> {
    let downloads = dunce::canonicalize(root.join("downloads")).ok()?;
    let path = video_path(v, root)
        .or_else(|| {
            let p = downloads.join(Path::new(v["local_video_path"].as_str()?).file_name()?);
            (p.is_file() && !p.is_symlink()).then_some(p)
        })
        .or_else(|| {
            matching_files(&downloads, string(&v["id"]))
                .into_iter()
                .next()
        })?;
    let path = dunce::canonicalize(path).ok()?;
    if !path.starts_with(&downloads) {
        return None;
    }
    Some(match path.strip_prefix(root) {
        Ok(relative) => relative.to_string_lossy().replace('\\', "/"),
        Err(_) => crate::library::ordinary_unc_path(path)
            .to_string_lossy()
            .into_owned(),
    })
}
pub(crate) fn available(mut v: V, root: &Path) -> V {
    if v["local_video_path"].is_string()
        && !external(&v)
        && (local(&v) || v["video_source_type"] == "workspace")
        && video_path(&v, root).is_none()
    {
        v["local_video_path"] = V::Null
    }
    v
}
pub fn duration(v: &V) -> V {
    for x in [&v["duration"], &v["metadata"]["duration"]] {
        if x.as_f64().is_some_and(|n| n > 0.) {
            return x.clone();
        }
    }
    json!(v["transcript"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|x| x["end"].as_f64())
        .reduce(f64::max)
        .filter(|n| *n > 0.))
}
fn capitalize(s: &str) -> String {
    let mut it = s.chars();
    it.next().map_or_else(String::new, |c| {
        format!("{}{}", c.to_uppercase(), it.as_str())
    })
}
fn slug(s: &str) -> String {
    let words = s
        .split(|c: char| c == '-' || c == '_' || c.is_whitespace())
        .filter(|w| !w.is_empty())
        .map(|w| {
            let w = w.to_lowercase();
            match w.as_str() {
                "agi" | "ai" | "api" | "asr" | "gpt" | "llm" | "ml" | "rag" | "url" => {
                    w.to_uppercase()
                }
                _ => w,
            }
        })
        .collect::<Vec<_>>()
        .join(" ");
    if words.is_empty() {
        s.to_owned()
    } else {
        capitalize(&words)
    }
}
fn defaults(row: &mut V, item: &V) {
    row["duration"] = duration(item);
    if let Some(n) = item["metadata"]["playlist_index"]
        .as_f64()
        .filter(|n| *n != 0.)
    {
        for k in ["course_index", "sort_order"] {
            if row[k].is_null() {
                row[k] = json!(n);
            }
        }
    }
    let Some((host, path)) = string(&item["source_url"])
        .split_once("//")
        .and_then(|(_, s)| s.split_once('/'))
    else {
        return;
    };
    let host = host.rsplit('@').next().unwrap();
    if !host
        .split(':')
        .next()
        .unwrap()
        .eq_ignore_ascii_case("learn.deeplearning.ai")
        || host
            .split_once(':')
            .is_some_and(|(_, p)| p.parse::<u16>().is_err())
    {
        return;
    }
    let parts: Vec<_> = path
        .split(['?', '#'])
        .next()
        .unwrap()
        .split('/')
        .filter(|s| !s.is_empty())
        .map(|s| percent_encoding::percent_decode_str(s).decode_utf8_lossy())
        .collect();
    if row["collection_title"].is_null() {
        if let Some(course) = parts
            .iter()
            .position(|s| s == "courses")
            .and_then(|i| parts.get(i + 1))
        {
            row["collection_title"] = json!(slug(course)
                .split_whitespace()
                .map(capitalize)
                .collect::<Vec<_>>()
                .join(" "));
        }
    }
    if item["custom_title"] != true {
        if let Some(i) = parts
            .iter()
            .position(|s| s == "lesson")
            .filter(|i| i + 2 < parts.len())
        {
            let title = parts.last().unwrap().trim();
            if title != parts[i + 1].trim() && title.contains(|c: char| c.is_ascii_alphabetic()) {
                row["title"] = json!(slug(title));
            }
        }
    }
}
pub const GUIDE: [&str; 5] = [
    "prerequisites",
    "thought_prompts",
    "review_suggestions",
    "beginner_focus",
    "experienced_guidance",
];

// An old introduction can be worth preserving even when it is no longer
// eligible for reuse in the requested language.
pub fn has_introduction(s: &V) -> bool {
    static PLACEHOLDER: std::sync::LazyLock<regex::Regex> = std::sync::LazyLock::new(|| {
        regex::Regex::new(r"(?s)^(?:.+ (?:已更新标题译文。|正在翻译字幕\.\.\.|已生成字幕译文。|暂时没有可用字幕。)|No transcript is available for .+ yet\.)$").unwrap()
    });
    let line = string(&s["one_line"]).trim();
    !line.is_empty() && !PLACEHOLDER.is_match(line)
}
fn populated(value: &V) -> bool {
    value.as_array().is_some_and(|items| !items.is_empty())
}
fn has_guide(s: &V) -> bool {
    has_introduction(s) || GUIDE.iter().any(|k| populated(&s[*k]))
}
pub fn has_learning_content(s: &V) -> bool {
    has_guide(s)
        || populated(&s["time_map"])
        || populated(&s["outline"])
        || ["detailed_notes", "high_fidelity_text"]
            .iter()
            .any(|k| !string(&s[*k]).trim().is_empty())
}

// A translation by itself is not a completed study map. In particular, the
// fallback outline displayed during a partial generation still needs a retry.
pub fn missing_sections(s: &V) -> Vec<&'static str> {
    let advised = ["beginner_focus", "experienced_guidance"]
        .iter()
        .all(|key| {
            s[*key]
                .as_array()
                .is_some_and(|a| a.iter().any(|v| !string(v).trim().is_empty()))
        });
    [
        ("guide", has_introduction(s) && advised),
        ("detailed", !string(&s["detailed_notes"]).trim().is_empty()),
        ("high", !string(&s["high_fidelity_text"]).trim().is_empty()),
        // Repair prose before outline when a legacy introduction has no time map.
        (
            "outline",
            populated(&s["outline"]) && s["outline_pending"] != true,
        ),
    ]
    .into_iter()
    .filter_map(|(name, present)| (!present).then_some(name))
    .collect()
}

pub(crate) fn summary(v: &V) -> V {
    let mut row = json!({});
    for k in [
        "id",
        "instance_id",
        "media_revision",
        "source_url",
        "title",
        "collection_group_title",
        "collection_title",
        "course_index",
        "sort_order",
        "duration",
        "created_at",
        "video_source_type",
        "local_video_path",
    ] {
        row[k] = v[k].clone();
    }
    row["translated_title"] = v["study"]["translated_title"].clone();
    row["has_metadata"] = json!(!v["metadata"].is_null());
    row["has_transcript"] = json!(!v["transcript"].as_array().unwrap().is_empty());
    defaults(&mut row, v);
    row
}
pub fn response(item: &V, root: &Path) -> V {
    let mut row = available(item.clone(), root);
    defaults(&mut row, item);
    let study = &row["study"];
    if let Some(translated) = study["translated_transcript"]
        .as_array()
        .filter(|a| !a.is_empty())
    {
        let source = item["transcript"].as_array().unwrap();
        let verified = study["translation_complete"] == true
            && study["output_language"].is_string()
            && study["generation_version"] == 3
            && study["input_fingerprint"] == study_input(&row);
        let normalized = |x: &V| {
            string(&x["text"])
                .split_whitespace()
                .collect::<Vec<_>>()
                .join(" ")
                .to_lowercase()
        };
        if source.len() != translated.len()
            || source.iter().zip(translated).any(|(a, b)| {
                ["start", "end"]
                    .iter()
                    .any(|k| (a[*k].as_f64().unwrap() - b[*k].as_f64().unwrap()).abs() > 0.4)
                    || string(&b["text"]).trim().is_empty()
                    || (!verified
                        && normalized(a) == normalized(b)
                        && string(&a["text"]).chars().any(char::is_alphabetic))
            })
        {
            row["study"]["translated_transcript"] = json!([]);
        }
    }
    row
}
pub fn transcript(lines: &V) -> Result<V> {
    let mut last = -1.;
    let mut out = vec![];
    for line in lines.as_array().unwrap() {
        let text = string(&line["text"]).trim();
        if text.is_empty() {
            continue;
        }
        let start = line["start"].as_f64().unwrap();
        if line["end"].as_f64().unwrap() < start {
            return Err(bad("字幕结束时间不能早于开始时间"));
        }
        if start < last {
            return Err(bad("字幕时间轴必须保持递增"));
        }
        last = start;
        let mut line = line.clone();
        line["text"] = json!(text);
        out.push(line);
    }
    if out.is_empty() {
        return Err(bad("字幕不能为空"));
    }
    Ok(V::Array(out))
}
pub fn edit_transcript(item: &V, req: &V, raw: &V) -> Result<V> {
    let lines = transcript(&req["transcript"])?;
    let a = lines.as_array().unwrap();
    let b = item["transcript"].as_array().unwrap();
    let ms = |n: &V| (n.as_f64().unwrap() * 1000. + 0.5).floor();
    let same = a.len() == b.len()
        && a.iter().zip(b).all(|(x, y)| {
            ms(&x["start"]) == ms(&y["start"])
                && ms(&x["end"]) == ms(&y["end"])
                && string(&x["text"]) == string(&y["text"]).trim()
        });
    let mut changes = json!({"transcript":if same{&item["transcript"]}else{&lines}});
    if raw.get("language").is_some() && (!same || !req["language"].is_null()) {
        changes["transcript_language"] = req["language"].clone();
    }
    if !same && item["study"].is_object() {
        changes["study"] = item["study"].clone();
        changes["study"]["translated_transcript"] = json!([]);
        changes["study"]["context_summary"] = V::Null;
    }
    Ok(changes)
}
pub fn edit(item: &V, req: &V, raw: &V) -> Result<V> {
    let mut changes = json!({});
    let study = &item["study"];
    if let Some(s) = req["title"].as_str() {
        if s.trim().is_empty() {
            return Err(bad("Course title is required"));
        }
        changes["title"] = json!(s.trim());
        changes["custom_title"] = json!(true);
        if raw.get("translated_title").is_none() && study.is_object() {
            changes["study"] = study.clone();
            changes["study"]["translated_title"] = V::Null;
        }
    }
    if raw.get("translated_title").is_some() {
        let s = string(&req["translated_title"]).trim();
        if study.is_object() {
            changes["study"] = study.clone();
            changes["study"]["translated_title"] = json!((!s.is_empty()).then_some(s));
        } else if !s.is_empty() {
            changes["study"] = json!({"one_line":format!("{} 已更新标题译文。",string(&item["title"])),"translated_title":s,"time_map":[],"outline":[],"detailed_notes":"","high_fidelity_text":""});
        }
    }
    for key in [
        "collection_title",
        "collection_group_title",
        "course_index",
        "sort_order",
    ] {
        if raw.get(key).is_some() {
            changes[key] = if key.starts_with("collection") {
                json!(string(&req[key]).trim())
            } else {
                req[key].clone()
            };
        }
    }
    if changes == json!({}) {
        return Err(bad("No course updates provided"));
    }
    Ok(changes)
}
