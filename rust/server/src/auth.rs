//! yt-dlp owns browser access. A private cache is scoped to the selected source.
use crate::processes::{expand, tool};
use navigator_core::{bad, library::private_text, string, Result};
use serde_json::{json, Value as V};
use std::{
    fs,
    path::{Path, PathBuf},
};
pub fn runtime(value: &str) -> Result<Vec<String>> {
    let spec = match value.trim() {
        "" => "quickjs",
        s => s,
    };
    let (name, path) = spec.split_once(':').unwrap_or((spec, ""));
    if !matches!(name, "quickjs" | "node" | "deno") {
        return Err(bad(
            "COURSE_NAVIGATOR_JS_RUNTIME 仅支持 quickjs、node 或 deno",
        ));
    }
    let binary = if path.is_empty() {
        tool(if name == "quickjs" { "qjs" } else { name })
    } else {
        Some(path.into())
    };
    let js = binary.map_or_else(|| name.to_owned(), |p| format!("{name}:{}", p.display()));
    Ok(vec![
        "--no-js-runtimes".into(),
        "--js-runtimes".into(),
        js,
        "--no-playlist".into(),
    ])
}
fn browser(r: &V) -> &str {
    match string(&r["browser"]).trim() {
        "" => "chrome",
        b => b,
    }
}
pub fn args(req: &V) -> Result<Vec<String>> {
    let mut args = vec![];
    if req["mode"] == "normal" {
        return Ok(args);
    }
    let path = string(&req["cookies_path"]);
    if !path.is_empty() {
        args.extend([
            "--cookies".into(),
            expand(path).to_string_lossy().into_owned(),
        ])
    }
    if req["mode"] == "browser" {
        args.extend(["--cookies-from-browser".into(), browser(req).into()])
    } else if path.is_empty() {
        return Err(bad("cookies_path is required when mode is cookies"));
    }
    Ok(args)
}
pub const LIMITED: &str = "视频网站限制了请求频率（HTTP 429），请稍后重试。";

pub fn rate_limited(message: &str) -> bool {
    static LIMIT: std::sync::LazyLock<regex::Regex> = std::sync::LazyLock::new(|| {
        regex::Regex::new(
            r"(?i)\b(?:(?:http(?: error)?|status(?: code)?)[: =]+429\b|too many requests\b)",
        )
        .unwrap()
    });
    LIMIT.is_match(message)
}
pub fn login(s: &str) -> bool {
    s.to_ascii_lowercase().contains("sign in to confirm")
}

/// yt-dlp opens --cookies for both reading and writing. Keep its changes for
/// this job's caption request, never in the user's imported file.
pub fn youtube_cookie_input(req: &V) -> Result<Option<(tempfile::TempPath, V)>> {
    if req["mode"] != "cookies"
        || req["subtitle_source"] != "subtitles"
        || reqwest::Url::parse(string(&req["url"]))
            .ok()
            .and_then(|u| crate::sources::youtube_id(&u))
            .is_none()
    {
        return Ok(None);
    }
    let path = expand(string(&req["cookies_path"]));
    let prepare = || -> std::io::Result<tempfile::TempPath> {
        if !fs::symlink_metadata(&path)?.is_file() {
            return Err(std::io::Error::other("Expected a regular file"));
        }
        let mut input = fs::File::open(&path)?;
        let mut temporary = tempfile::Builder::new()
            .prefix("cn-yt-")
            .suffix(".txt")
            .tempfile()?;
        #[cfg(windows)]
        navigator_core::library::restrict_access(temporary.path())?;
        if std::io::copy(&mut input, temporary.as_file_mut())? == 0 {
            return Err(std::io::Error::other("Empty cookie file"));
        }
        Ok(temporary.into_temp_path())
    };
    let tmp = prepare().map_err(|_| bad("无法读取导入的 Cookie 文件，请检查文件是否可用。"))?;
    let mut scoped = req.clone();
    scoped["cookies_path"] = json!(tmp.to_path_buf());
    Ok(Some((tmp, scoped)))
}
pub fn denied(s: &str) -> bool {
    let s = s.to_ascii_lowercase();
    s.contains("failed to decrypt with dpapi")
        || s.contains("cookie database")
            && [
                "could not copy",
                "database is locked",
                "file is locked",
                "fileaccessdenied",
            ]
            .iter()
            .any(|p| s.contains(p))
}
pub fn friendly(message: &str, r: &V) -> String {
    if rate_limited(message) {
        return LIMITED.into();
    }
    let s = message.to_ascii_lowercase();
    if denied(message) {
        let reason = if s.contains("failed to decrypt with dpapi") {
            "Windows 的登录数据保护（DPAPI/App-Bound）阻止了提取器读取。"
        } else {
            "浏览器的 Cookie 数据库正在使用或不可读。"
        };
        return format!("无法读取浏览器 Cookie。{reason}");
    }
    if s.contains("ffmpeg")
        && [
            "not found",
            "not installed",
            "please install",
            "install ffmpeg",
            "ffmpeg-location",
        ]
        .iter()
        .any(|p| s.contains(p))
    {
        return format!("缺少 ffmpeg，当前操作需要合并或转换媒体文件。请安装 ffmpeg 后重试；字幕提取、字幕浏览和 AI 校正仍可继续使用。原始错误：{message}");
    }
    if !login(message) {
        return message.into();
    }
    match string(&r["mode"]) {
        "browser" => "YouTube 要求登录验证。浏览器已登录时，网站仍可能要求对提取请求单独验证。",
        "cookies" => "已使用导入的 Cookie，YouTube 仍要求登录验证。",
        _ => "YouTube 要求登录验证。请在「提取登录」中选择浏览器或已导入的 Cookie。",
    }
    .into()
}
fn cache(dir: &Path, b: &str) -> PathBuf {
    let s = regex::Regex::new("[^A-Za-z0-9_.-]+")
        .unwrap()
        .replace_all(b, "-");
    let s = s.trim_matches(['.', '-']);
    dir.join(format!(
        "{}.cookies.txt",
        if s.is_empty() { "browser" } else { s }
    ))
}
pub fn cached(req: &V, dir: Option<&Path>) -> Result<V> {
    let mut r = req.clone();
    if let Some(d) = dir.filter(|_| r["mode"] == "browser" && string(&r["cookies_path"]).is_empty())
    {
        let p = cache(d, browser(req));
        if !p.exists() {
            private_text(&p, "# Netscape HTTP Cookie File\n")?
        }
        r["cookies_path"] = json!(p);
    }
    Ok(r)
}
pub fn profiles(req: &V) -> Vec<V> {
    let name = browser(req);
    if !matches!(
        name.to_ascii_lowercase().as_str(),
        "chrome" | "chromium" | "edge" | "brave" | "vivaldi" | "whale"
    ) {
        return vec![];
    }
    let mut names = vec![];
    if let Some(dir) = profile_dir(name) {
        for entry in fs::read_dir(dir).into_iter().flatten().flatten() {
            let n = entry.file_name().to_string_lossy().into_owned();
            if entry.path().is_dir() && (n == "Default" || n.starts_with("Profile ")) {
                names.push(n)
            }
        }
    }
    if names.is_empty() {
        names = ["Default", "Profile 1", "Profile 2", "Profile 3"]
            .map(String::from)
            .into()
    }
    names.sort_by_key(|n| {
        if n == "Default" {
            0
        } else {
            n[8..].parse().unwrap_or(u32::MAX)
        }
    });
    names
        .into_iter()
        .map(|n| {
            let mut r = req.clone();
            r["browser"] = json!(format!("{name}:{n}"));
            r
        })
        .collect()
}
fn profile_dir(name: &str) -> Option<PathBuf> {
    let (win, mac, linux) = match name.to_lowercase().as_str() {
        "chrome" => ("Google/Chrome", "Google/Chrome", "google-chrome"),
        "edge" => ("Microsoft/Edge", "Microsoft Edge", "microsoft-edge"),
        "brave" => (
            "BraveSoftware/Brave-Browser",
            "BraveSoftware/Brave-Browser",
            "BraveSoftware/Brave-Browser",
        ),
        "chromium" => ("Chromium", "Chromium", "chromium"),
        "vivaldi" => ("Vivaldi", "Vivaldi", "vivaldi"),
        "whale" => ("Naver/Naver Whale", "Naver/Whale", "naver-whale"),
        _ => return None,
    };
    Some(if cfg!(windows) {
        PathBuf::from(std::env::var_os("LOCALAPPDATA")?)
            .join(win)
            .join("User Data")
    } else if cfg!(target_os = "macos") {
        std::env::home_dir()?
            .join("Library/Application Support")
            .join(mac)
    } else {
        std::env::home_dir()?.join(".config").join(linux)
    })
}
pub fn from_cache(dir: &Path, req: &V) -> Option<V> {
    let p = cache(dir, browser(req));
    let text = fs::read_to_string(&p).ok()?;
    if !text
        .lines()
        .any(|s| !s.trim().is_empty() && !s.trim_start().starts_with('#'))
    {
        return None;
    }
    let mut r = req.clone();
    r["mode"] = json!("cookies");
    r["cookies_path"] = json!(p);
    Some(r)
}

// The directory lives through exactly one invocation. Never change the original
// request used for diagnostics or fall back to a different user's profile.
#[cfg(windows)]
pub fn snapshot(req: &V) -> Option<(tempfile::TempDir, V)> {
    if req["mode"] != "browser" {
        return None;
    }
    let spec = browser(req).split("::").next()?;
    let (prefix, profile) = spec.split_once(':').unwrap_or((spec, "Default"));
    let name = prefix.split('+').next()?.trim().to_lowercase();
    if !matches!(
        name.as_str(),
        "chrome" | "edge" | "brave" | "chromium" | "whale" | "vivaldi" | "opera"
    ) {
        return None;
    }
    let profile = profile.trim();
    let source = if profile.contains(['/', '\\']) {
        expand(profile)
    } else if name == "opera" {
        PathBuf::from(std::env::var_os("APPDATA")?).join("Opera Software/Opera Stable")
    } else {
        profile_dir(&name)?.join(profile)
    };
    let state = if name == "opera" {
        source.as_path()
    } else {
        source.parent()?
    }
    .join("Local State");
    let db = [source.join("Network/Cookies"), source.join("Cookies")]
        .into_iter()
        .find(|p| p.is_file())?;
    if !state.is_file() {
        return None;
    }
    let temp = tempfile::Builder::new()
        .prefix("course-nav-browser-cookies-")
        .tempdir()
        .ok()?;
    let root = temp.path().join("User Data");
    let dest = if name == "opera" {
        root.clone()
    } else {
        root.join(source.file_name()?)
    };
    let network = dest.join("Network");
    fs::create_dir_all(&network).ok()?;
    let copy = |src: &Path, dst: &Path| -> Option<()> {
        if src.is_symlink() {
            return None;
        }
        let mut input = fs::File::open(src).ok()?;
        let mut output = fs::File::create_new(dst).ok()?;
        navigator_core::library::restrict_access(dst).ok()?;
        std::io::copy(&mut input, &mut output).ok()?;
        Some(())
    };
    copy(&state, &root.join("Local State"))?;
    for suffix in ["", "-journal", "-wal", "-shm"] {
        let name = format!("Cookies{suffix}");
        let p = db.with_file_name(&name);
        if suffix.is_empty() || p.exists() {
            copy(&p, &network.join(name))?
        }
    }
    let mut r = req.clone();
    r["browser"] = json!(format!("{}:{}", prefix.trim(), dest.display()));
    Some((temp, r))
}
#[cfg(all(test, windows))]
#[test]
fn chromium_snapshot_lifetime() {
    let d = tempfile::tempdir().unwrap();
    let profile = d.path().join("Profile 2");
    let dir = profile.join("Network");
    fs::create_dir_all(&dir).unwrap();
    fs::write(d.path().join("Local State"), "{}").unwrap();
    for f in ["Cookies", "Cookies-wal"] {
        fs::write(dir.join(f), "fixture").unwrap()
    }
    let request = |browser: &str| json!({"mode":"browser","browser":format!("{browser}:{}",profile.display())});
    let (guard, r) = snapshot(&request("chrome")).unwrap();
    let path = PathBuf::from(browser(&r).strip_prefix("chrome:").unwrap());
    assert_eq!(
        fs::read(path.join("Network/Cookies-wal")).unwrap(),
        b"fixture"
    );
    assert!(path.parent().unwrap().join("Local State").exists());
    drop(guard);
    assert!(!path.exists());
    assert!(dir.join("Cookies").is_file());
    assert!(snapshot(&request("firefox")).is_none())
}
#[test]
fn private_cache_rows() {
    let d = tempfile::tempdir().unwrap();
    let r = json!({"mode":"browser","browser":"chrome:Profile 1"});
    let next = cached(&r, Some(d.path())).unwrap();
    let path = Path::new(string(&next["cookies_path"]));
    assert!(path.ends_with("chrome-Profile-1.cookies.txt"));
    assert!(from_cache(d.path(), &r).is_none());
    fs::write(path, ".example.test\tTRUE\t/\tTRUE\t0\tk\ttest").unwrap();
    assert_eq!(from_cache(d.path(), &r).unwrap()["mode"], "cookies");
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn youtube_cookie_input_isolated_for_the_entire_job() {
        let d = tempfile::tempdir().unwrap();
        let original = d.path().join("import.txt");
        let req = json!({"mode":"cookies","cookies_path":original,
            "url":"https://www.youtube.com/watch?v=VideoTest01","subtitle_source":"subtitles"});
        assert!(youtube_cookie_input(&req).is_err());
        fs::write(&original, "test-only").unwrap();
        let (owner, first) = youtube_cookie_input(&req).unwrap().unwrap();
        let p = PathBuf::from(&args(&first).unwrap()[1]);
        assert_ne!(p, original);
        assert_eq!(fs::read_to_string(&p).unwrap(), "test-only");
        fs::write(&p, "new job session").unwrap();
        let (_owner, second) = youtube_cookie_input(&req).unwrap().unwrap();
        assert_ne!(first["cookies_path"], second["cookies_path"]);
        assert_eq!(
            fs::read_to_string(string(&second["cookies_path"])).unwrap(),
            "test-only"
        );
        drop(owner);
        assert!(!p.exists());
        assert_eq!(fs::read_to_string(&original).unwrap(), "test-only");
        for (key, value) in [
            ("url", "https://example.test/watch?v=VideoTest01"),
            ("mode", "browser"),
            ("subtitle_source", "asr"),
        ] {
            let mut other = req.clone();
            other[key] = json!(value);
            assert!(youtube_cookie_input(&other).unwrap().is_none());
        }
    }
    #[test]
    fn authentication() {
        assert!(args(&json!({"mode":"normal"})).unwrap().is_empty());
        assert!(args(&json!({"mode":"cookies"})).is_err());
        assert_eq!(
            args(&json!({"mode":"browser","browser":"  "})).unwrap(),
            ["--cookies-from-browser", "chrome"]
        );
        assert_eq!(
            args(&json!({"mode":"browser","browser":"firefox","cookies_path":"cache"})).unwrap(),
            ["--cookies", "cache", "--cookies-from-browser", "firefox"]
        );
        assert_eq!(
            args(&json!({"mode":"cookies","cookies_path":"~/file"})).unwrap()[1],
            std::env::home_dir().unwrap().join("file").to_string_lossy()
        );
        assert!(profiles(&json!({"browser":"chrome:Default"})).is_empty());
    }
    #[test]
    fn js() {
        for name in ["quickjs", "deno", "node"] {
            let js = format!("{name}:D:/tools/js.exe");
            assert_eq!(
                runtime(&js).unwrap(),
                ["--no-js-runtimes", "--js-runtimes", &js, "--no-playlist"]
            )
        }
        assert!(runtime("other").is_err());
    }
    #[test]
    fn rate_limit_is_not_a_login_failure() {
        let issue = "HTTP Error 429: Too Many Requests\nSign in to confirm you're not a bot. private-fixture-only";
        for mode in ["normal", "browser", "cookies"] {
            let msg = friendly(issue, &json!({"mode":mode}));
            assert!(
                msg.contains("429") && !msg.contains("登录") && !msg.contains("private-fixture")
            );
        }
        assert_eq!(friendly("course 4291", &V::Null), "course 4291");
    }
    #[test]
    fn messages() {
        let msg = "Sign in to confirm - private-fixture-only";
        assert!(friendly(msg, &json!({})).contains("提取登录"));
        assert!(friendly(msg, &json!({"mode":"browser"})).contains("浏览器"));
        assert!(friendly(msg, &json!({"mode":"cookies"})).contains("导入的 Cookie"));
        for mode in ["normal", "browser", "cookies"] {
            assert!(!friendly(msg, &json!({"mode":mode})).contains("private-fixture"));
        }
        for e in [
            "Could not copy cookie database",
            "Failed to decrypt with DPAPI",
        ] {
            assert!(denied(e));
            assert!(friendly(e, &V::Null).contains("无法读取浏览器"))
        }
        assert!(friendly("ffmpeg not found", &V::Null).starts_with("缺少"));
    }
}
