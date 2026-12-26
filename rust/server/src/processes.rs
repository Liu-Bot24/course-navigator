//! Subprocesses are suspended until assigned to a job on Windows. The wrapper
//! owns the whole tree even if the request future is dropped mid-read.
use navigator_core::{bad, settings::Environment, Result};
use process_wrap::tokio::*;
use std::{
    env,
    path::{Path, PathBuf},
    process::Stdio,
    time::Duration,
};
use tokio::io::{AsyncBufReadExt, AsyncRead, BufReader};
use tokio_util::sync::CancellationToken;

// The launcher uses the same key for bundled tools and extractor update state.
// Retain "windows" for installations which already have x64 updates.
pub fn platform_tool_dir() -> &'static str {
    match (env::consts::OS, env::consts::ARCH) {
        ("windows", "aarch64") => "windows-arm64",
        ("windows", _) => "windows",
        ("macos", "aarch64") => "darwin-arm64",
        ("macos", _) => "darwin-x64",
        _ => "unix",
    }
}

fn dirs(environment: &Environment) -> Vec<PathBuf> {
    let runtime = environment
        .var("COURSE_NAVIGATOR_RUNTIME_TOOL_PATHS")
        .unwrap_or_default();
    let path = env::var_os("PATH")
        .or_else(|| environment.var("PATH").map(Into::into))
        .unwrap_or_default();
    let mut extra: Vec<_> = env::split_paths(std::ffi::OsStr::new(&runtime)).collect();
    if runtime.is_empty() {
        // Discover the prepared P2 resources only for a binary inside this worktree.
        if let Some(root) = env::current_exe().ok().and_then(|exe| {
            exe.ancestors()
                .find(|p| p.ends_with("rust/target"))
                .and_then(|p| p.parent()?.parent())
                .map(Path::to_path_buf)
        }) {
            let dir = root
                .join("launcher/src-tauri/resources/runtime-tools")
                .join(platform_tool_dir());
            extra.extend(["extractor", "quickjs", "ffmpeg", "asr"].map(|name| dir.join(name)));
        }
    }
    search_path(
        extra
            .into_iter()
            .chain(["/opt/homebrew/bin", "/usr/local/bin"].map(PathBuf::from)),
        env::split_paths(&path),
    )
}
fn search_path(
    extra: impl Iterator<Item = PathBuf>,
    base: impl Iterator<Item = PathBuf>,
) -> Vec<PathBuf> {
    let existing: Vec<_> = base.filter(|p| !p.as_os_str().is_empty()).collect();
    let mut paths = Vec::new();
    for p in extra {
        if p.is_dir() && !existing.contains(&p) && !paths.contains(&p) {
            paths.push(p)
        }
    }
    paths.extend(existing);
    paths
}
pub fn tool(name: &str) -> Option<PathBuf> {
    tool_in(name, &Environment::default())
}
pub(crate) fn tool_in(name: &str, environment: &Environment) -> Option<PathBuf> {
    let exe = format!("{}{}", name, env::consts::EXE_SUFFIX);
    dirs(environment)
        .into_iter()
        .map(|dir| dir.join(&exe))
        .find(|p| p.is_file())
}
pub fn expand(s: &str) -> PathBuf {
    if let (Some(home), Some(rest)) = (
        env::home_dir(),
        s.strip_prefix("~/").or_else(|| s.strip_prefix("~\\")),
    ) {
        return home.join(rest);
    }
    s.into()
}
pub fn spawn(
    environment: &Environment,
    program: &Path,
    args: &[&str],
    input: Stdio,
    output: Stdio,
) -> Result<Box<dyn ChildWrapper>> {
    let mut command = CommandWrap::with_new(program, |c| {
        c.envs(environment.child_vars());
        if let Ok(path) = env::join_paths(dirs(environment)) {
            c.env("PATH", path);
        }
        c.args(args)
            .stdin(input)
            .stdout(output)
            .stderr(Stdio::piped());
    });
    #[cfg(windows)]
    command.wrap(CreationFlags(0x08000000)).wrap(JobObject);
    #[cfg(unix)]
    command.wrap(ProcessGroup::leader());
    command.wrap(KillOnDrop);
    command
        .spawn()
        .map_err(|e| bad(&format!("{}: {e}", program.display())))
}
async fn drain(stream: impl AsyncRead + Unpin, notify: impl Fn(&str)) -> std::io::Result<String> {
    let mut reader = BufReader::new(stream);
    let mut buf = Vec::new();
    let mut text = String::new();
    loop {
        buf.clear();
        if reader.read_until(b'\n', &mut buf).await? == 0 {
            break;
        }
        let line = String::from_utf8_lossy(&buf);
        notify(line.trim());
        text.push_str(&line);
    }
    Ok(text.trim().to_owned())
}
pub struct Output {
    pub success: bool,
    pub stdout: String,
    pub stderr: String,
}
pub async fn collect(
    child: &mut dyn ChildWrapper,
    token: &CancellationToken,
    seconds: u64,
    notify: impl Fn(&str) + Sync,
) -> Result<Output> {
    let stdout = child.stdout().take().unwrap();
    let stderr = child.stderr().take().unwrap();
    let deadline = async {
        if seconds == 0 {
            std::future::pending::<()>().await
        } else {
            tokio::time::sleep(Duration::from_secs(seconds)).await
        }
    };
    let error = tokio::select! {
    biased;
    _=token.cancelled()=>bad("Operation was cancelled"),
    _=deadline=>bad("Media command timed out"),
    result=async{tokio::try_join!(child.wait(),drain(stdout,&notify),drain(stderr,|_|{}))}=>{
    let (status,stdout,stderr)=result?;return Ok(Output{success:status.success(),stdout,stderr})
    }
    };
    let _ = child.start_kill();
    let _ = child.wait().await;
    Err(error)
}
pub async fn run(
    environment: &Environment,
    program: &Path,
    args: &[&str],
    token: &CancellationToken,
    seconds: u64,
    notify: impl Fn(&str) + Sync,
) -> Result<Output> {
    if token.is_cancelled() {
        return Err(bad("Operation was cancelled"));
    }
    let mut child = spawn(environment, program, args, Stdio::null(), Stdio::piped())?;
    collect(child.as_mut(), token, seconds, notify).await
}
pub async fn probe(
    environment: &Environment,
    path: &Path,
    token: &CancellationToken,
) -> Option<f64> {
    let o = run(
        environment,
        &tool_in("ffprobe", environment)?,
        &[
            "-v",
            "error",
            "-protocol_whitelist",
            "file",
            "-show_entries",
            "format=duration",
            "-of",
            "default=noprint_wrappers=1:nokey=1",
            path.to_str()?,
        ],
        token,
        60,
        |_| {},
    )
    .await
    .ok()?;
    o.stdout
        .parse()
        .ok()
        .filter(|n: &f64| o.success && n.is_finite() && *n > 0.)
}

#[test]
fn path_order_and_missing_dirs() {
    let d = tempfile::tempdir().unwrap();
    let root = d.path().to_path_buf();
    let base = root.join("base");
    let list = search_path(
        [
            root.join("missing"),
            root.clone(),
            root.clone(),
            base.clone(),
        ]
        .into_iter(),
        [base.clone()].into_iter(),
    );
    assert_eq!(list, [root, base]);
}
