use std::fs;
use std::path::{Path, PathBuf};

use crate::models::LauncherConfig;

pub use navigator_shared::{DEFAULT_API_PORT, DEFAULT_WEB_PORT};
const LEGACY_DEFAULT_API_PORT: u16 = 8000;
const LEGACY_DEFAULT_WEB_PORT: u16 = 5173;
pub fn load_config() -> LauncherConfig {
    let path = launcher_config_path();
    if let Ok(raw) = fs::read_to_string(path) {
        if let Ok(config) = serde_json::from_str::<LauncherConfig>(&raw) {
            return reconcile_config(config);
        }
    }
    default_config()
}

pub fn save_config(config: &LauncherConfig) -> Result<(), String> {
    let path = launcher_config_path();
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).map_err(|error| format!("无法创建启动器配置目录: {error}"))?;
    }
    let raw = serde_json::to_string_pretty(config)
        .map_err(|error| format!("无法序列化启动器配置: {error}"))?;
    fs::write(path, format!("{raw}\n")).map_err(|error| format!("无法写入启动器配置: {error}"))?;
    Ok(())
}

pub fn default_config() -> LauncherConfig {
    let project_root = default_project_root();
    let support_dir = application_support_dir();
    LauncherConfig {
        workspace_dir: default_workspace_dir(&project_root, &support_dir)
            .display()
            .to_string(),
        project_root: project_root.display().to_string(),
        api_host: "127.0.0.1".to_string(),
        api_port: DEFAULT_API_PORT,
        web_host: "127.0.0.1".to_string(),
        web_port: DEFAULT_WEB_PORT,
        open_browser_on_start: true,
    }
}

fn default_project_root() -> PathBuf {
    if !cfg!(dev) {
        return application_support_dir();
    }
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .and_then(Path::parent)
        .map(Path::to_path_buf)
        .unwrap_or_else(|| PathBuf::from("."))
}

fn reconcile_config(config: LauncherConfig) -> LauncherConfig {
    // projectRoot is retained for downgrade and legacy relative paths.
    // A Rust installation does not require that directory to exist.
    migrate_legacy_default_ports(config)
}

fn migrate_legacy_default_ports(mut config: LauncherConfig) -> LauncherConfig {
    if config.api_host == "127.0.0.1"
        && config.web_host == "127.0.0.1"
        && config.api_port == LEGACY_DEFAULT_API_PORT
        && config.web_port == LEGACY_DEFAULT_WEB_PORT
    {
        config.api_port = DEFAULT_API_PORT;
        config.web_port = DEFAULT_WEB_PORT;
    }
    config
}

pub fn config_exists() -> bool {
    launcher_config_path().is_file()
}

fn launcher_config_path() -> PathBuf {
    application_support_dir().join("launcher-config.json")
}

pub(crate) fn application_support_dir() -> PathBuf {
    platform_application_support_dir()
}

#[cfg(target_os = "windows")]
fn platform_application_support_dir() -> PathBuf {
    windows_application_support_dir(
        std::env::var_os("APPDATA"),
        std::env::var_os("LOCALAPPDATA"),
        std::env::var_os("USERPROFILE"),
    )
}

#[cfg(target_os = "windows")]
fn windows_application_support_dir(
    appdata: Option<std::ffi::OsString>,
    local_appdata: Option<std::ffi::OsString>,
    profile: Option<std::ffi::OsString>,
) -> PathBuf {
    appdata
        .or(local_appdata)
        .map(PathBuf::from)
        .or_else(|| profile.map(|path| PathBuf::from(path).join("AppData").join("Roaming")))
        .unwrap_or_else(|| PathBuf::from("."))
        .join("Course Navigator")
}

#[cfg(target_os = "macos")]
fn platform_application_support_dir() -> PathBuf {
    std::env::var_os("HOME")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("."))
        .join("Library")
        .join("Application Support")
        .join("Course Navigator")
}

#[cfg(all(not(target_os = "windows"), not(target_os = "macos")))]
fn platform_application_support_dir() -> PathBuf {
    std::env::var_os("XDG_DATA_HOME")
        .map(PathBuf::from)
        .or_else(|| {
            std::env::var_os("HOME")
                .map(PathBuf::from)
                .map(|home| home.join(".local").join("share"))
        })
        .unwrap_or_else(|| PathBuf::from("."))
        .join("Course Navigator")
}

fn runtime_root_for_support(support_dir: &Path) -> PathBuf {
    support_dir.join("runtime")
}

pub fn runtime_project_dir_for_support(support_dir: &Path) -> PathBuf {
    runtime_root_for_support(support_dir).join("project")
}

/// Keep the old runtime reserved for downgrades.
pub fn ensure_workspace_outside_runtime(target: &Path) -> Result<(), String> {
    workspace_outside_runtime(
        target,
        &runtime_root_for_support(&application_support_dir()),
    )
}

fn workspace_outside_runtime(target: &Path, runtime_root: &Path) -> Result<(), String> {
    if normalized_path(target).starts_with(normalized_path(runtime_root)) {
        return Err("Workspace 不能放在启动器的运行目录中，升级时该目录会被替换。".into());
    }
    Ok(())
}

/// Resolves the existing part of `path`, so paths that do not exist yet still
/// compare with the same spelling, case and drive prefix as existing ones.
fn normalized_path(path: &Path) -> PathBuf {
    if let Ok(resolved) = path.canonicalize() {
        return resolved;
    }
    match (path.parent(), path.file_name()) {
        (Some(parent), Some(name)) if !parent.as_os_str().is_empty() => {
            normalized_path(parent).join(name)
        }
        _ => path.to_path_buf(),
    }
}

fn default_workspace_dir_for_support(support_dir: &Path) -> PathBuf {
    support_dir.join("Workspace")
}

fn default_workspace_dir(project_root: &Path, support_dir: &Path) -> PathBuf {
    if cfg!(dev) {
        project_root.join("course-navigator-workspace")
    } else {
        default_workspace_dir_for_support(support_dir)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_config_uses_non_common_launcher_ports() {
        let config = default_config();

        assert_eq!(config.api_port, DEFAULT_API_PORT);
        assert_eq!(config.web_port, DEFAULT_WEB_PORT);
        assert_ne!(config.api_port, LEGACY_DEFAULT_API_PORT);
        assert_ne!(config.web_port, LEGACY_DEFAULT_WEB_PORT);
    }

    #[test]
    fn reconcile_config_migrates_legacy_default_ports() {
        let config = LauncherConfig {
            project_root: "/app".into(),
            api_host: "127.0.0.1".into(),
            api_port: 8000,
            web_host: "127.0.0.1".into(),
            web_port: 5173,
            workspace_dir: "/tmp/workspace".into(),
            open_browser_on_start: true,
        };

        let reconciled = reconcile_config(config);

        assert_eq!(reconciled.api_port, DEFAULT_API_PORT);
        assert_eq!(reconciled.web_port, DEFAULT_WEB_PORT);
    }

    #[test]
    fn reconcile_config_keeps_custom_ports() {
        let config = LauncherConfig {
            project_root: "/app".into(),
            api_host: "127.0.0.1".into(),
            api_port: 8100,
            web_host: "127.0.0.1".into(),
            web_port: 5188,
            workspace_dir: "/tmp/workspace".into(),
            open_browser_on_start: true,
        };

        let reconciled = reconcile_config(config);

        assert_eq!(reconciled.api_port, 8100);
        assert_eq!(reconciled.web_port, 5188);
    }

    #[test]
    fn reconcile_config_preserves_missing_saved_project_path() {
        let config = LauncherConfig {
            project_root: "/definitely/missing/course-navigator".into(),
            api_host: "127.0.0.1".into(),
            api_port: 8100,
            web_host: "127.0.0.1".into(),
            web_port: 5188,
            workspace_dir: "/tmp/workspace".into(),
            open_browser_on_start: true,
        };

        let repaired = reconcile_config(config);

        assert_eq!(
            repaired.project_root,
            "/definitely/missing/course-navigator"
        );
        assert_eq!(repaired.api_port, 8100);
        assert_eq!(repaired.web_port, 5188);
    }

    #[test]
    fn installed_runtime_and_default_workspace_use_separate_app_support_paths() {
        let support_dir = Path::new("/Users/example/Library/Application Support/Course Navigator");

        assert_eq!(
            runtime_project_dir_for_support(support_dir),
            support_dir.join("runtime").join("project")
        );
        assert_eq!(
            default_workspace_dir_for_support(support_dir),
            support_dir.join("Workspace")
        );
        assert!(!default_workspace_dir_for_support(support_dir)
            .starts_with(runtime_project_dir_for_support(support_dir)));
    }

    #[test]
    fn dev_default_workspace_stays_inside_project_root() {
        let project_root = Path::new("/Users/example/course-navigator");
        let support_dir = Path::new("/Users/example/Library/Application Support/Course Navigator");

        assert_eq!(
            default_workspace_dir(project_root, support_dir),
            project_root.join("course-navigator-workspace")
        );
    }

    #[test]
    #[cfg(windows)]
    fn windows_application_support_dir_uses_windows_profile_location() {
        let appdata = r"C:\Fixture\Roaming";
        let local = r"C:\Fixture\Local";
        let profile = r"C:\Fixture\User";
        assert_eq!(
            windows_application_support_dir(
                Some(appdata.into()),
                Some(local.into()),
                Some(profile.into())
            ),
            Path::new(appdata).join("Course Navigator")
        );
        assert_eq!(
            windows_application_support_dir(None, Some(local.into()), Some(profile.into())),
            Path::new(local).join("Course Navigator")
        );
        assert_eq!(
            windows_application_support_dir(None, None, Some(profile.into())),
            Path::new(profile)
                .join("AppData")
                .join("Roaming")
                .join("Course Navigator")
        );
    }

    #[test]
    fn workspace_must_stay_outside_the_runtime_directory() {
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path();
        let runtime = root.join("support/runtime");
        fs::create_dir_all(runtime.join("project")).expect("runtime");

        assert!(workspace_outside_runtime(&runtime.join("project/Workspace"), &runtime).is_err());
        assert!(workspace_outside_runtime(&runtime, &runtime).is_err());
        assert!(workspace_outside_runtime(&root.join("support/Workspace"), &runtime).is_ok());
        assert!(workspace_outside_runtime(&root.join("support/runtime-data"), &runtime).is_ok());
    }
}
