use navigator_shared::{cache_files, prune_empty_dirs, THRESHOLD_BYTES};
use std::collections::BTreeMap;
use std::fs;
use std::path::PathBuf;

use crate::models::LauncherConfig;
use crate::project_env::{read_project_env, update_env_text_with_values};
use crate::runtime::{self, ServiceState};

const AUTO_CLEANUP_ENV_KEY: &str = "COURSE_NAVIGATOR_ASR_CACHE_AUTO_CLEANUP_ENABLED";

#[derive(Clone, Debug)]
pub struct AsrCacheStatus {
    pub size_bytes: u64,
    pub auto_cleanup_enabled: bool,
}

pub fn load_status(config: &LauncherConfig) -> AsrCacheStatus {
    let env = read_project_env(config);
    AsrCacheStatus {
        size_bytes: cache_size_bytes(config, &env),
        auto_cleanup_enabled: env
            .get(AUTO_CLEANUP_ENV_KEY)
            .map(|value| env_bool(value))
            .unwrap_or(true),
    }
}

pub fn set_auto_cleanup(
    state: Option<&ServiceState>,
    config: &LauncherConfig,
    enabled: bool,
) -> Result<AsrCacheStatus, String> {
    runtime::edit_settings(
        state,
        config,
        navigator_core::settings::NativeSettingsEdit::AsrCache,
        || write_auto_cleanup_env(config, enabled),
    )?;
    if enabled {
        let env = read_project_env(config);
        if cache_size_bytes(config, &env) > THRESHOLD_BYTES {
            let _ = cleanup(state, config);
        }
    }
    Ok(load_status(config))
}

pub fn cleanup(
    state: Option<&ServiceState>,
    config: &LauncherConfig,
) -> Result<AsrCacheStatus, String> {
    // A running service may be transcribing from these files; it knows which
    // ones are in use, so the cleanup goes through it.
    if let Some(service) = state.and_then(ServiceState::service) {
        service.cleanup_cache()?;
        return Ok(load_status(config));
    }
    if runtime::service_may_be_running(state, config) {
        return Err("服务没有响应，无法确认哪些音频正在使用，请稍后再试或先停止服务。".to_string());
    }
    let env = read_project_env(config);
    let root = cache_root(config, &env);
    if root.exists() {
        for path in cache_files(&root) {
            let _ = fs::remove_file(path);
        }
        prune_empty_dirs(&root);
    }
    Ok(load_status(config))
}

pub fn format_cache_size(bytes: u64) -> String {
    const KB: f64 = 1024.0;
    const MB: f64 = 1024.0 * 1024.0;
    const GB: f64 = 1024.0 * 1024.0 * 1024.0;
    if bytes < 1024 {
        return format!("{bytes} B");
    }
    if bytes < 1024 * 1024 {
        return format!("{:.1} KB", bytes as f64 / KB);
    }
    if bytes < 1024 * 1024 * 1024 {
        return format!("{:.1} MB", bytes as f64 / MB);
    }
    format!("{:.1} GB", bytes as f64 / GB)
}

fn cache_size_bytes(config: &LauncherConfig, env: &BTreeMap<String, String>) -> u64 {
    let root = cache_root(config, env);
    cache_files(&root)
        .filter_map(|path| path.metadata().ok().map(|metadata| metadata.len()))
        .sum()
}

fn cache_root(config: &LauncherConfig, env: &BTreeMap<String, String>) -> PathBuf {
    crate::project_env::data_dir(config, env).join("subtitles")
}

fn write_auto_cleanup_env(config: &LauncherConfig, enabled: bool) -> Result<(), String> {
    let input = crate::project_env::read_text(config)?;
    let updates = BTreeMap::from([(AUTO_CLEANUP_ENV_KEY, enabled.to_string())]);
    let updated = update_env_text_with_values(&input, &[AUTO_CLEANUP_ENV_KEY], &updates);
    crate::project_env::write_text(config, &updated)
}

fn env_bool(value: &str) -> bool {
    matches!(
        value.trim().to_ascii_lowercase().as_str(),
        "1" | "true" | "yes" | "on"
    )
}
