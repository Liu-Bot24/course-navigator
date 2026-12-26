//! Same state and advisory lock protocol as the P2 updater.
use super::processes::tool;
use navigator_core::{bad, id, Result};
use regex::Regex;
use serde_json::Value;
use std::{
    env,
    fs::{self, File},
    path::{Path, PathBuf},
    sync::LazyLock,
};
static KEY: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"^[0-9]{4}\.[0-9]{2}\.[0-9]{2}(?:\.[0-9]+)?-[a-f0-9]{32}$").unwrap()
});
pub struct Pin {
    pub path: PathBuf,
    lease: Option<(PathBuf, File)>,
}
fn lock(root: &Path) -> Result<File> {
    fs::create_dir_all(root)?;
    let file = File::options()
        .create(true)
        .truncate(false)
        .read(true)
        .write(true)
        .open(root.join("state.lock"))?;
    file.lock()?;
    Ok(file)
}
fn state(root: &Path) -> Result<Value> {
    let invalid = || bad("提取器版本记录无效");
    let data = match fs::read(root.join("state.json")) {
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
            return Ok(serde_json::json!({"active":"bundled"}))
        }
        x => x?,
    };
    let v: Value = serde_json::from_slice(&data).map_err(|_| invalid())?;
    for k in ["active", "previous"] {
        if k == "previous" && v[k].is_null() {
            continue;
        }
        let name = v[k].as_str().ok_or_else(invalid)?;
        if name != "bundled" && !KEY.is_match(name) {
            return Err(invalid());
        }
    }
    Ok(v)
}
impl Pin {
    #[cfg(test)]
    pub fn fixture(path: PathBuf) -> Self {
        Self { path, lease: None }
    }
    pub fn new() -> Result<Self> {
        let root = env::var_os("COURSE_NAVIGATOR_EXTRACTOR_DIR")
            .filter(|s| !s.is_empty())
            .map(PathBuf::from);
        Self::at(root.as_deref())
    }
    fn at(root: Option<&Path>) -> Result<Self> {
        if let Some(root) = root {
            let _state = lock(root)?;
            let v = state(root)?;
            let key = v["active"].as_str().unwrap();
            if key != "bundled" {
                let dir = root.join(key);
                if dir.is_symlink() {
                    return Err(bad("提取器版本记录无效"));
                }
                let path = dir.join(format!("yt-dlp{}", env::consts::EXE_SUFFIX));
                let marker = dir.join(format!(".using-{}", id()));
                let f = File::create_new(&marker)?;
                f.lock()?;
                return Ok(Self {
                    path,
                    lease: Some((marker, f)),
                });
            }
        }
        Ok(Self {
            path: tool("yt-dlp").unwrap_or_else(|| "yt-dlp".into()),
            lease: None,
        })
    }
}
impl Drop for Pin {
    fn drop(&mut self) {
        let Some((marker, file)) = self.lease.take() else {
            return;
        };
        let dir = marker.parent().unwrap();
        let root = dir.parent().unwrap();
        let Ok(_guard) = lock(root) else { return };
        drop(file);
        let _ = fs::remove_file(&marker);
        let Ok(v) = state(root) else { return };
        let Some(key) = dir.file_name().and_then(|s| s.to_str()) else {
            return;
        };
        if !KEY.is_match(key) || dir.is_symlink() || v["active"] == key || v["previous"] == key {
            return;
        }
        retire(dir, key);
    }
}
fn retire(dir: &Path, key: &str) {
    if dir.is_symlink() || !KEY.is_match(key) {
        return;
    }
    let Ok(files) = fs::read_dir(dir) else { return };
    for entry in files {
        let Ok(entry) = entry else { return };
        if entry.file_name().to_string_lossy().starts_with(".using-") {
            let Ok(f) = File::options().read(true).write(true).open(entry.path()) else {
                return;
            };
            if f.try_lock().is_err() {
                return;
            }
        }
    }
    let _ = fs::remove_dir_all(dir);
}
#[test]
fn leases_survive_two_switches() {
    let d = tempfile::tempdir().unwrap();
    let root = d.path();
    let key = format!("2026.12.12-{}", id());
    fs::create_dir(root.join(&key)).unwrap();
    let switch =
        |s: &str| fs::write(root.join("state.json"), format!(r#"{{"active":"{s}"}}"#)).unwrap();
    switch(&key);
    let a = Pin::at(Some(root)).unwrap();
    let b = Pin::at(Some(root)).unwrap();
    switch("bundled");
    drop(a);
    assert!(b.path.starts_with(root.join(&key)));
    assert!(root.join(&key).exists());
    drop(b);
    assert!(!root.join(&key).exists());
    switch("../bad");
    assert!(Pin::at(Some(root)).is_err());
}

// Launcher-only. Never mount an administrative route on the course API.
static VERSION: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"^[0-9]{4}\.[0-9]{2}\.[0-9]{2}(?:\.[0-9]+)?$").unwrap());
fn program(root: &Path, key: &str) -> PathBuf {
    if key == "bundled" {
        tool("yt-dlp").unwrap_or_else(|| "yt-dlp".into())
    } else {
        root.join(key)
            .join(format!("yt-dlp{}", env::consts::EXE_SUFFIX))
    }
}
fn version_number(s: &str) -> Result<Vec<u64>> {
    if !VERSION.is_match(s) {
        return Err(bad("官方发布版本无效"));
    }
    s.split('.')
        .map(|n| n.parse().map_err(|_| bad("官方发布版本无效")))
        .collect()
}
fn switch(root: &Path, key: &str, previous: &str) -> Result<()> {
    use std::io::Write;
    let _guard = lock(root)?;
    let mut pending = tempfile::NamedTempFile::new_in(root)?;
    write!(
        pending,
        "{}",
        serde_json::json!({"active":key,"previous":previous})
    )?;
    pending.as_file().sync_all()?;
    pending
        .persist(root.join("state.json"))
        .map_err(|e| e.error)?;
    if let Ok(entries) = fs::read_dir(root) {
        for e in entries.flatten() {
            let name = e.file_name();
            if let Some(s) = name
                .to_str()
                .filter(|s| *s != key && *s != previous && KEY.is_match(s))
            {
                retire(&e.path(), s);
            }
        }
    }
    Ok(())
}
fn checksum(bytes: &[u8], sums: &[u8], asset: &str) -> Result<()> {
    use sha2::{Digest, Sha256};
    let text = String::from_utf8_lossy(sums);
    let mut values = text.lines().filter_map(|line| {
        let mut fields = line.split_whitespace();
        let hash = fields.next()?;
        (fields.next()?.trim_start_matches('*') == asset
            && fields.next().is_none()
            && hash.len() == 64
            && hash.bytes().all(|b| b.is_ascii_hexdigit()))
        .then_some(hash)
    });
    let value = values
        .next()
        .filter(|_| values.next().is_none())
        .ok_or_else(|| bad("官方校验清单缺失或重复"))?;
    if !value.eq_ignore_ascii_case(&format!("{:x}", Sha256::digest(bytes))) {
        return Err(bad("视频提取器 SHA-256 校验失败"));
    }
    Ok(())
}
#[derive(Clone, Copy, Eq, PartialEq)]
enum Release {
    WindowsX64,
    WindowsArm64,
    Mac,
}

impl Release {
    fn current() -> Self {
        match super::platform_tool_dir() {
            "windows-arm64" => Self::WindowsArm64,
            "windows" => Self::WindowsX64,
            _ => Self::Mac,
        }
    }

    fn asset(self) -> &'static str {
        match self {
            Self::WindowsX64 => "yt-dlp_win.zip",
            Self::WindowsArm64 => "yt-dlp_win_arm64.zip",
            Self::Mac => "yt-dlp_macos",
        }
    }
}

fn unpack(dir: &Path, bytes: &[u8], release: Release) -> Result<()> {
    if release != Release::Mac {
        let err = |_| bad("视频提取器压缩包无效");
        let mut zip = zip::ZipArchive::new(std::io::Cursor::new(bytes)).map_err(err)?;
        for i in 0..zip.len() {
            let mut file = zip.by_index(i).map_err(err)?;
            let name = file
                .enclosed_name()
                .ok_or_else(|| bad("视频提取器压缩包无效"))?;
            if file.is_symlink() {
                return Err(bad("视频提取器压缩包无效"));
            }
            let path = dir.join(name);
            if file.is_dir() {
                fs::create_dir_all(path)?;
                continue;
            }
            fs::create_dir_all(path.parent().unwrap())?;
            std::io::copy(&mut file, &mut File::create_new(path)?)?;
        }
        if release == Release::WindowsArm64 {
            // The ARM64 zip uses a different entry point. Keep one executable
            // name for leases, launch, self-check and rollback.
            let exe = dir.join("yt-dlp.exe");
            let arm = dir.join("yt-dlp_arm64.exe");
            if exe.exists() || !arm.is_file() {
                return Err(bad("视频提取器缺少正确的 ARM64 程序"));
            }
            fs::rename(arm, exe)?;
        }
        if !dir
            .join("_internal/yt_dlp_ejs/yt/solver/core.min.js")
            .is_file()
        {
            return Err(bad("视频提取器缺少内置 EJS"));
        }
    } else {
        let p = dir.join("yt-dlp");
        fs::write(&p, bytes)?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            fs::set_permissions(p, fs::Permissions::from_mode(0o755))?;
        }
    }
    Ok(())
}
async fn download(
    environment: &navigator_core::settings::Environment,
    url: String,
    limit: usize,
) -> Result<Vec<u8>> {
    let fail = |_| bad("视频提取器下载失败");
    let mut r = crate::network::client(environment)?
        .user_agent("Course-Navigator-Launcher")
        .https_only(true)
        .timeout(std::time::Duration::from_secs(60))
        .build()
        .map_err(fail)?
        .get(url)
        .send()
        .await
        .map_err(fail)?
        .error_for_status()
        .map_err(fail)?;
    let mut bytes = vec![];
    while let Some(chunk) = r.chunk().await.map_err(fail)? {
        if bytes.len() + chunk.len() > limit {
            return Err(bad("下载文件过大"));
        }
        bytes.extend_from_slice(&chunk)
    }
    Ok(bytes)
}
async fn version(
    environment: &navigator_core::settings::Environment,
    binary: PathBuf,
) -> Result<String> {
    let out = crate::processes::run(
        environment,
        &binary,
        &["--ignore-config", "--version"],
        &Default::default(),
        30,
        |_| {},
    )
    .await?;
    if !out.success || !VERSION.is_match(&out.stdout) {
        return Err(bad("视频提取器自检失败"));
    }
    Ok(out.stdout)
}
pub async fn change_version(
    root: &Path,
    rollback: bool,
    environment: &navigator_core::settings::Environment,
) -> Result<String> {
    change(
        root,
        rollback,
        Release::current(),
        |url, limit| download(environment, url, limit),
        |binary| version(environment, binary),
    )
    .await
}
async fn change<D, F, C, G>(
    root: &Path,
    rollback: bool,
    release: Release,
    fetch: D,
    check: C,
) -> Result<String>
where
    D: Fn(String, usize) -> F,
    F: std::future::Future<Output = Result<Vec<u8>>>,
    C: Fn(PathBuf) -> G,
    G: std::future::Future<Output = Result<String>>,
{
    fs::create_dir_all(root)?;
    let guard = File::options()
        .create(true)
        .read(true)
        .write(true)
        .truncate(false)
        .open(root.join("update.lock"))?;
    guard.try_lock().map_err(|_| bad("已有更新操作正在进行"))?;
    let v = state(root)?;
    let active = v["active"].as_str().unwrap();
    if rollback {
        let previous = v["previous"]
            .as_str()
            .ok_or_else(|| bad("暂无可回退的版本"))?;
        let version = check(program(root, previous)).await?;
        switch(root, previous, active)?;
        return Ok(format!("已回退到 {version}"));
    }
    let latest = fetch(
        "https://api.github.com/repos/yt-dlp/yt-dlp/releases/latest".into(),
        1024 * 1024,
    )
    .await?;
    let payload: Value = serde_json::from_slice(&latest).map_err(|_| bad("官方发布版本无效"))?;
    let tag = navigator_core::string(&payload["tag_name"]);
    let target = version_number(tag)?;
    let current = check(program(root, active)).await?;
    if version_number(&current)? >= target {
        return Ok(format!("当前已是最新版本 {current}"));
    }
    let asset = release.asset();
    let base = format!("https://github.com/yt-dlp/yt-dlp/releases/download/{tag}/");
    let sums = fetch(format!("{base}SHA2-256SUMS"), 1024 * 1024).await?;
    let bytes = fetch(format!("{base}{asset}"), 128 * 1024 * 1024).await?;
    checksum(&bytes, &sums, asset)?;
    let dir = tempfile::Builder::new()
        .prefix("pending-")
        .tempdir_in(root)?;
    unpack(dir.path(), &bytes, release)?;
    let exe = dir.path().join(if release == Release::Mac {
        "yt-dlp"
    } else {
        "yt-dlp.exe"
    });
    if check(exe).await? != tag {
        return Err(bad("视频提取器版本与官方发布不一致"));
    }
    let key = format!("{tag}-{}", id());
    fs::rename(dir.path(), root.join(&key))?;
    switch(root, &key, active)?;
    Ok(format!("已更新到 {tag}，新任务将使用此版本"))
}
#[cfg(test)]
mod updates {
    use super::*;
    use sha2::{Digest, Sha256};
    use std::io::{Cursor, Write};
    const WINDOWS: bool = cfg!(windows);
    async fn update(root: &Path, problem: &str, rollback: bool) -> Result<String> {
        update_for(root, problem, rollback, Release::current()).await
    }
    async fn update_for(
        root: &Path,
        problem: &str,
        rollback: bool,
        release: Release,
    ) -> Result<String> {
        let reported: &[u8] = if problem == "self-check" {
            b"2026.12.01"
        } else {
            b"2026.12.12"
        };
        let bytes = if release != Release::Mac {
            let mut zip = zip::ZipWriter::new(Cursor::new(vec![]));
            let options = zip::write::SimpleFileOptions::default();
            let entry = if release == Release::WindowsArm64 && problem != "x64" {
                "yt-dlp_arm64.exe"
            } else {
                "yt-dlp.exe"
            };
            zip.start_file(entry, options).unwrap();
            zip.write_all(reported).unwrap();
            if problem != "no-ejs" {
                zip.start_file("_internal/yt_dlp_ejs/yt/solver/core.min.js", options)
                    .unwrap();
                zip.write_all(b"x").unwrap()
            }
            zip.finish().unwrap().into_inner()
        } else {
            reported.to_vec()
        };
        let name = if problem == "filename" {
            "other"
        } else if release == Release::WindowsArm64 {
            "yt-dlp_win_arm64.zip"
        } else if release == Release::WindowsX64 {
            "yt-dlp_win.zip"
        } else {
            "yt-dlp_macos"
        };
        let sum = format!("{:x}  {name}", Sha256::digest(&bytes));
        let tag = if problem == "version" {
            "../bad"
        } else {
            "2026.12.12"
        };
        change(
            root,
            rollback,
            release,
            |url, _| {
                let data = if url.ends_with("latest") {
                    serde_json::json!({"tag_name":tag}).to_string().into_bytes()
                } else if url.ends_with("SUMS") {
                    sum.as_bytes().to_vec()
                } else if problem == "hash" {
                    vec![0]
                } else {
                    if problem != "filename" {
                        assert!(url.ends_with(name));
                    }
                    bytes.clone()
                };
                std::future::ready(Ok(data))
            },
            |p| {
                std::future::ready(if p.starts_with(root) {
                    fs::read_to_string(p).map_err(Into::into)
                } else {
                    Ok("2026.12.06".to_string())
                })
            },
        )
        .await
    }
    #[tokio::test]
    async fn arm64_requires_native_entry_and_normalizes_it() {
        let d = tempfile::tempdir().unwrap();
        let root = d.path();
        let arm = Release::WindowsArm64;
        assert!(update_for(root, "x64", false, arm).await.is_err());
        assert_eq!(state(root).unwrap()["active"], "bundled");
        update_for(root, "", false, arm).await.unwrap();
        let dir = root.join(state(root).unwrap()["active"].as_str().unwrap());
        assert_eq!(fs::read(dir.join("yt-dlp.exe")).unwrap(), b"2026.12.12");
        assert!(!dir.join("yt-dlp_arm64.exe").exists());
        update_for(root, "", true, arm).await.unwrap();
        assert_eq!(state(root).unwrap()["active"], "bundled");
    }
    #[tokio::test]
    async fn first_update_self_check_and_rollback() {
        let d = tempfile::tempdir().unwrap();
        let root = d.path();
        let pin = Pin::at(Some(root)).unwrap();
        assert!(update(root, "", true).await.is_err());
        assert!(update(root, "", false).await.unwrap().contains("已更新"));
        assert!(!pin.path.starts_with(root));
        assert!(update(root, "", false).await.unwrap().contains("最新"));
        assert!(update(root, "", true).await.unwrap().contains("已回退"));
        assert_eq!(state(root).unwrap()["active"], "bundled");
    }
    #[tokio::test]
    async fn broken_release_cannot_switch() {
        let d = tempfile::tempdir().unwrap();
        // Only the Windows archive carries the embedded EJS solver.
        let problems: &[&str] = if WINDOWS {
            &["hash", "filename", "self-check", "version", "no-ejs"]
        } else {
            &["hash", "filename", "self-check", "version"]
        };
        for &problem in problems {
            assert!(update(d.path(), problem, false).await.is_err(), "{problem}");
            assert_eq!(state(d.path()).unwrap()["active"], "bundled");
            assert!(!fs::read_dir(d.path())
                .unwrap()
                .flatten()
                .any(|e| e.path().is_dir()));
        }
    }
}
