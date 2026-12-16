pub(super) use navigator_shared::parse_env_text;
pub(super) use navigator_shared::quote_env_value;
use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::OnceLock;

use crate::models::LauncherConfig;

static SETTINGS: OnceLock<PathBuf> = OnceLock::new();

pub fn initialize(config: &LauncherConfig) {
    let support = crate::config::application_support_dir();
    let old = crate::config::runtime_project_dir_for_support(&support).join(".env");
    let custom = Path::new(&config.project_root).join(".env");
    let old = if custom.is_file() { custom } else { old };
    let new = support.join("settings.env");
    SETTINGS.get_or_init(
        || match navigator_core::library::migrate_private_file(&old, &new) {
            Ok(migrated) => {
                if migrated {
                    crate::runtime::launcher_log("已复制并校验设置，旧文件保留。");
                }
                new
            }
            Err(_) => {
                crate::runtime::launcher_log("设置迁移失败，本次继续使用旧设置文件。");
                old
            }
        },
    );
}

pub fn path(config: &LauncherConfig) -> PathBuf {
    SETTINGS
        .get()
        .cloned()
        .unwrap_or_else(|| Path::new(&config.project_root).join(".env"))
}

pub fn read_text(config: &LauncherConfig) -> Result<String, String> {
    match fs::read_to_string(path(config)) {
        Ok(text) => Ok(text),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(String::new()),
        Err(_) => Err("无法读取设置文件".into()),
    }
}

pub fn write_text(config: &LauncherConfig, text: &str) -> Result<(), String> {
    navigator_core::library::private_text(&path(config), text)
        .map_err(|_| "无法写入设置文件".into())
}

pub(super) fn read_project_env(config: &LauncherConfig) -> BTreeMap<String, String> {
    parse_env_text(&read_text(config).unwrap_or_default())
}

pub(super) fn update_env_text_with_values(
    input: &str,
    managed_keys: &[&str],
    updates: &BTreeMap<&str, String>,
) -> String {
    let mut updates = updates.clone();
    for value in updates.values_mut() {
        // python-dotenv may consume the next assignment when it sees a
        // closing quote after a backslash. The empty expansion keeps the
        // closing quote unambiguous without changing the parsed value.
        if value.starts_with('"') && value.ends_with(r#"""#) {
            value.insert_str(value.len() - 1, "${}");
        }
    }
    navigator_shared::update_env_text_with_values(input, managed_keys, &updates)
}

pub fn data_dir(config: &LauncherConfig, values: &BTreeMap<String, String>) -> PathBuf {
    let key = "COURSE_NAVIGATOR_DATA_DIR";
    let configured = std::env::var(key).ok();
    data_dir_for_support(
        Path::new(&config.project_root),
        &crate::config::application_support_dir(),
        configured
            .as_deref()
            .or_else(|| values.get(key).map(String::as_str)),
    )
}

fn data_dir_for_support(project: &Path, support: &Path, configured: Option<&str>) -> PathBuf {
    let legacy_runtime = crate::config::runtime_project_dir_for_support(support);
    let legacy = if project != support && project.is_dir() {
        Some(project)
    } else if legacy_runtime.is_dir() {
        Some(legacy_runtime.as_path())
    } else {
        None
    };
    match (legacy, configured) {
        (Some(root), Some(dir)) => root.join(dir),
        (Some(root), None) => root.join(".course-navigator"),
        (None, Some(dir)) if !dir.is_empty() => project.join(dir),
        (None, _) => support.join("data"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn data_dir_preserves_legacy_defaults() {
        let directory = tempfile::tempdir().unwrap();
        let legacy = directory.path().join("legacy");
        fs::create_dir(&legacy).unwrap();
        let support = directory.path().join("support");
        fs::create_dir(&support).unwrap();

        assert_eq!(
            data_dir_for_support(&legacy, &support, None),
            legacy.join(".course-navigator")
        );
        assert_eq!(data_dir_for_support(&legacy, &support, Some("")), legacy);
        assert_eq!(
            data_dir_for_support(&legacy, &support, Some(" ")),
            legacy.join(" ")
        );
        assert_eq!(
            data_dir_for_support(&support, &support, None),
            support.join("data")
        );
        assert_eq!(
            data_dir_for_support(&support, &support, Some("")),
            support.join("data")
        );

        let installed_runtime = crate::config::runtime_project_dir_for_support(&support);
        fs::create_dir_all(&installed_runtime).unwrap();
        assert_eq!(
            data_dir_for_support(&support, &support, None),
            installed_runtime.join(".course-navigator")
        );
    }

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
