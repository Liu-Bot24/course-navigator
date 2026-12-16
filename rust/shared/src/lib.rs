use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::{Path, PathBuf};

pub fn update_env_text_with_values(
    input: &str,
    managed_keys: &[&str],
    updates: &BTreeMap<&str, String>,
) -> String {
    let mut seen = BTreeSet::new();
    let mut lines = Vec::new();

    for line in input.lines() {
        let Some((key, _)) = line.split_once('=') else {
            lines.push(line.to_string());
            continue;
        };
        let key = key.trim();
        if let Some(value) = updates.get(key) {
            lines.push(format!("{key}={value}"));
            seen.insert(key.to_string());
        } else {
            lines.push(line.to_string());
        }
    }

    for key in managed_keys {
        if !seen.contains(*key) {
            if let Some(value) = updates.get(*key) {
                lines.push(format!("{key}={value}"));
            }
        }
    }

    format!("{}\n", lines.join("\n"))
}

mod dotenv;
pub use dotenv::{
    parse_env_pairs, parse_env_pairs_with_environment, parse_env_text, update_bindings,
};

pub fn quote_env_value(value: &str) -> String {
    if value
        .chars()
        .any(|char| char.is_whitespace() || char == '"' || char == '#')
    {
        format!("\"{}\"", value.replace('\\', "\\\\").replace('"', "\\\""))
    } else {
        value.to_string()
    }
}

/// Mirrors the backend's `llm_service_identity`: two settings with the same
/// identity send requests to the same endpoints.
pub fn llm_service_identity(base_url: &str, provider_type: &str) -> (String, String) {
    let mut base = base_url.trim().trim_end_matches('/').to_string();
    let suffixes: &[&str] = if provider_type == "anthropic" {
        &["/messages", "/models"]
    } else {
        &["/chat/completions", "/models"]
    };
    if let Some(suffix) = suffixes.iter().find(|suffix| base.ends_with(*suffix)) {
        base.truncate(base.len() - suffix.len());
        base = base.trim_end_matches('/').to_string();
    } else if provider_type == "anthropic" {
        let after_scheme = base
            .split_once("://")
            .map_or(base.as_str(), |(_, rest)| rest);
        let path_start = after_scheme.find(['/', '?', '#']);
        let authority = &after_scheme[..path_start.unwrap_or(after_scheme.len())];
        let host = authority.rsplit('@').next().unwrap_or(authority);
        let host = host.split(':').next().unwrap_or(host).to_ascii_lowercase();
        let has_path = path_start.is_some_and(|start| after_scheme[start..].starts_with('/'));
        if (host == "api.anthropic.com" && !has_path) || base.ends_with("/anthropic") {
            base.push_str("/v1");
        }
    }
    (provider_type.to_string(), base)
}

/// Mirrors the backend's transcription endpoint for a custom online ASR.
pub fn transcription_endpoint(base_url: &str) -> String {
    let base = base_url.trim().trim_end_matches('/');
    if base.ends_with("/audio/transcriptions") {
        base.to_string()
    } else {
        format!("{base}/audio/transcriptions")
    }
}

pub fn preview_key(api_key: Option<&str>) -> Option<String> {
    let api_key = api_key?.trim();
    if api_key.is_empty() {
        return None;
    }
    let chars: Vec<_> = api_key.chars().collect();
    if chars.len() <= 10 {
        return Some("*".repeat(chars.len()));
    }
    Some(format!(
        "{}{}{}",
        chars[..4].iter().collect::<String>(),
        "*".repeat(8),
        chars[chars.len() - 4..].iter().collect::<String>()
    ))
}

pub fn profile_name_from_model(model: &str) -> String {
    let name = model
        .rsplit('/')
        .next()
        .unwrap_or(model)
        .replace(['-', '_'], " ")
        .trim()
        .to_string();
    if name.is_empty() {
        "Default Model".to_string()
    } else {
        name
    }
}

pub const THRESHOLD_BYTES: u64 = 500 * 1024 * 1024;
const AUDIO_SUFFIXES: &[&str] = &[
    "aac", "aiff", "alac", "flac", "m4a", "mka", "mp3", "ogg", "opus", "wav", "webm", "wma",
];

pub fn cache_files(root: &Path) -> impl Iterator<Item = PathBuf> {
    let mut files = Vec::new();
    collect_cache_files(root, &mut files);
    files.into_iter()
}

fn collect_cache_files(path: &Path, files: &mut Vec<PathBuf>) {
    if path.is_symlink() {
        return;
    }
    let Ok(entries) = fs::read_dir(path) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_symlink() {
            continue;
        }
        if path.is_dir() {
            collect_cache_files(&path, files);
            continue;
        }
        let suffix = path
            .extension()
            .and_then(|extension| extension.to_str())
            .map(|extension| extension.to_ascii_lowercase());
        if suffix
            .as_deref()
            .is_some_and(|extension| AUDIO_SUFFIXES.contains(&extension))
        {
            files.push(path);
        }
    }
}

pub fn prune_empty_dirs(root: &Path) {
    let mut directories = Vec::new();
    collect_dirs(root, &mut directories);
    directories.sort_by_key(|path| std::cmp::Reverse(path.components().count()));
    for directory in directories {
        let _ = fs::remove_dir(directory);
    }
    let _ = fs::remove_dir(root);
}

fn collect_dirs(path: &Path, directories: &mut Vec<PathBuf>) {
    if path.is_symlink() {
        return;
    }
    let Ok(entries) = fs::read_dir(path) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_symlink() {
            continue;
        }
        if path.is_dir() {
            collect_dirs(&path, directories);
            directories.push(path);
        }
    }
}

pub const DEFAULT_API_PORT: u16 = 18000;
pub const DEFAULT_WEB_PORT: u16 = 15173;

#[cfg(test)]
mod dotenv_tests {
    use super::*;
    use std::process::Command;

    #[test]
    fn dotenv_matches_python() {
        let input = r#"export CN_FIRST = 'it\'s \\ literal \n' # comment
'CN_QUOTED_KEY' = "value" # comment
CN_PLAIN=abc#keep # drop
CN_COMMENT=#keep
CN_ESCAPES="\\ \' \" \a \b \f \n \r \t \v \u0041"
CN_WINDOWS="D:\models\whisper"
CN_MULTILINE="first
second"
CN_EXPAND='[${CN_FIRST}][${CN_MISSING_8A2:-fallback}][$CN_FIRST]'
CN_UNSET
CN_EMPTY=
CN_UNSET_RESULT=${CN_UNSET:-fallback}:${CN_EMPTY:-fallback}
CN_DUP=old
CN_DUP
CN_BAD="discard" garbage
invalid assignment = nope
CN_AFTER=works
CN_FROM_ENV=${CN_PARITY_PROCESS:-fallback}
"#;
        let actual = parse_env_text(input);
        assert_eq!(parse_env_text(&input.replace('\n', "\r\n")), actual);
        let expected = BTreeMap::from([
            ("CN_FIRST".into(), r"it's \ literal \n".into()),
            ("CN_QUOTED_KEY".into(), "value".into()),
            ("CN_PLAIN".into(), "abc#keep".into()),
            ("CN_COMMENT".into(), "#keep".into()),
            (
                "CN_ESCAPES".into(),
                "\\ ' \" \x07 \x08 \x0c \n \r \t \x0b \\u0041".into(),
            ),
            ("CN_WINDOWS".into(), r"D:\models\whisper".into()),
            ("CN_MULTILINE".into(), "first\nsecond".into()),
            (
                "CN_EXPAND".into(),
                r"[it's \ literal \n][fallback][$CN_FIRST]".into(),
            ),
            ("CN_EMPTY".into(), String::new()),
            ("CN_UNSET_RESULT".into(), ":".into()),
            ("CN_AFTER".into(), "works".into()),
            (
                "CN_FROM_ENV".into(),
                std::env::var("CN_PARITY_PROCESS").unwrap_or_else(|_| "fallback".into()),
            ),
        ]);

        let venv = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../.venv");
        let python = venv.join(if cfg!(windows) {
            "Scripts/python.exe"
        } else {
            "bin/python"
        });
        if python.is_file() {
            let script = r#"
import io, sys
from pathlib import Path
from tempfile import TemporaryDirectory
from dotenv import dotenv_values
from importlib.metadata import version
assert version('python-dotenv') == '1.2.2'
values = dotenv_values(stream=io.StringIO(sys.argv[1]))
with TemporaryDirectory() as folder:
    path = Path(folder) / "fixture.env"
    path.write_bytes(sys.argv[1].replace("\n", "\r\n").encode())
    assert dotenv_values(path) == values
for key, value in sorted(values.items()):
    if value is not None:
        print(key.encode().hex(), value.encode().hex())
"#;
            let output = Command::new(python)
                .args(["-I", "-c", script, input])
                .output()
                .unwrap();
            assert!(
                output.status.success(),
                "{}",
                String::from_utf8_lossy(&output.stderr)
            );
            let hex = |s: &str| s.bytes().map(|b| format!("{b:02x}")).collect::<String>();
            let encoded = actual
                .iter()
                .map(|(key, value)| format!("{} {}", hex(key), hex(value)))
                .collect::<Vec<_>>()
                .join("\n");
            assert_eq!(
                encoded,
                String::from_utf8(output.stdout)
                    .unwrap()
                    .replace("\r\n", "\n")
                    .trim_end_matches('\n')
            );
        }
        assert_eq!(actual, expected);
    }
}
