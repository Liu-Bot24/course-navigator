pub(super) use navigator_shared::parse_env_text;
pub(super) use navigator_shared::{quote_env_value,update_env_text_with_values};
use std::collections::BTreeMap;
use std::fs;
use std::path::Path;

use crate::models::LauncherConfig;

pub(super) fn read_project_env(config: &LauncherConfig) -> BTreeMap<String, String> {
    let env_path = Path::new(&config.project_root).join(".env");
    let input = fs::read_to_string(env_path).unwrap_or_default();
    parse_env_text(&input)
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
