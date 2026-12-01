use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::Path;

use crate::models::LauncherConfig;

pub(super) fn update_env_text_with_values(
    input: &str,
    managed_keys: &[&str],
    updates: &BTreeMap<&'static str, String>,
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

pub(super) fn read_project_env(config: &LauncherConfig) -> BTreeMap<String, String> {
    let env_path = Path::new(&config.project_root).join(".env");
    let input = fs::read_to_string(env_path).unwrap_or_default();
    parse_env_text(&input)
}

pub(super) fn parse_env_text(input: &str) -> BTreeMap<String, String> {
    let mut values = BTreeMap::new();
    for line in input.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() || trimmed.starts_with('#') {
            continue;
        }
        let Some((key, value)) = trimmed.split_once('=') else {
            continue;
        };
        values.insert(key.trim().to_string(), unquote_env_value(value.trim()));
    }
    values
}

fn unquote_env_value(value: &str) -> String {
    let trimmed = value.trim();
    if trimmed.len() < 2 || !trimmed.starts_with('"') || !trimmed.ends_with('"') {
        return trimmed.to_string();
    }
    let mut output = String::new();
    let mut escaped = false;
    for char in trimmed[1..trimmed.len() - 1].chars() {
        if escaped {
            output.push(char);
            escaped = false;
        } else if char == '\\' {
            escaped = true;
        } else {
            output.push(char);
        }
    }
    output
}

pub(super) fn quote_env_value(value: &str) -> String {
    if value
        .chars()
        .any(|char| char.is_whitespace() || char == '"' || char == '#')
    {
        format!("\"{}\"", value.replace('\\', "\\\\").replace('"', "\\\""))
    } else {
        value.to_string()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn single_line_settings_round_trip_without_changing_unmanaged_lines() {
        for first in ["", " ", "#", "字", "=", "\\", "\""] {
            for second in ["", " x ", "#", "é", "=", "\\", "\""] {
                let value = format!("{first}{second}");
                let updates = BTreeMap::from([("TEST_VALUE", quote_env_value(&value))]);
                for prior in [
                    "# keep\nUNRELATED=raw\n",
                    "# keep\n TEST_VALUE =old\nUNRELATED=raw\nTEST_VALUE=older\n",
                ] {
                    let saved = update_env_text_with_values(prior, &["TEST_VALUE"], &updates);
                    assert_eq!(parse_env_text(&saved)["TEST_VALUE"], value);
                    assert_eq!(
                        saved
                            .lines()
                            .filter(|s| !s.starts_with("TEST_VALUE="))
                            .collect::<Vec<_>>(),
                        ["# keep", "UNRELATED=raw"]
                    );
                    assert_eq!(
                        update_env_text_with_values(&saved, &["TEST_VALUE"], &updates),
                        saved
                    );
                }
            }
        }
    }
}
