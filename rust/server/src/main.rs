use navigator_server::{Config, Service};
use std::{env, path::PathBuf};
use tokio::net::TcpListener;

#[tokio::main(worker_threads = 2)]
async fn main() -> std::io::Result<()> {
    let args: Vec<_> = env::args().collect();
    if args.iter().any(|a| a == "--require-test-runner")
        && (!cfg!(feature = "test-runner") || env::var_os("CN_FAKE").is_none())
    {
        return Err(std::io::Error::other(
            "Contract tests require --features test-runner",
        ));
    }
    let arg = |k: &str| args.windows(2).find(|a| a[0] == k).map(|a| a[1].clone());
    if let Some(mode) = arg("--video-picker") {
        let dialog = rfd::FileDialog::new()
            .set_title("选择要导入的课程视频")
            .add_filter("Video files", navigator_server::EXTENSIONS)
            .add_filter("All files", &["*"]);
        let paths = if mode == "multiple" {
            dialog.pick_files().unwrap_or_default()
        } else {
            dialog.pick_file().into_iter().collect()
        };
        println!("{}", serde_json::json!(paths));
        return Ok(());
    }
    let workspace = PathBuf::from(arg("--workspace").expect("--workspace PATH is required"));
    let data = arg("--data").map_or_else(|| workspace.clone(), PathBuf::from);
    let dist = arg("--dist").map_or_else(|| PathBuf::from("frontend/dist"), PathBuf::from);
    let port = arg("--port")
        .unwrap_or_else(|| "0".into())
        .parse::<u16>()
        .expect("invalid port");
    let listener = TcpListener::bind(("127.0.0.1", port)).await?;
    let addr = listener.local_addr()?;
    let config = Config {
        workspace,
        data,
        dist: Some(dist),
        env: arg("--env").map(PathBuf::from),
        web_host: arg("--web-host").unwrap_or_else(|| "127.0.0.1".into()),
        web_port: arg("--web-port")
            .map(|s| s.parse().expect("invalid web port"))
            .unwrap_or(addr.port()),
        probe: Some(probe_duration),
    };
    let service = Service::open(config)
        .map_err(|e| std::io::Error::other(format!("Cannot open workspace ({})", e.0)))?;
    println!("http://{addr}");
    let stdin = args.iter().any(|s| s == "--stop-on-eof");
    service
        .serve(listener, async move {
            if stdin {
                let (tx, rx) = tokio::sync::oneshot::channel();
                std::thread::spawn(move || {
                    let _ = std::io::stdin().read_line(&mut String::new());
                    let _ = tx.send(());
                });
                let _ = rx.await;
            } else {
                let _ = tokio::signal::ctrl_c().await;
            }
        })
        .await
}

// Mirrors the legacy best-effort startup probe. Only local workspace files
// with missing duration reach here. The embedded caller can supply its own probe.
fn probe_duration(path: &std::path::Path) -> Option<f64> {
    use std::{
        process::{Command, Stdio},
        time::{Duration, Instant},
    };
    let mut cmd = Command::new(navigator_server::tool("ffprobe")?);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x08000000);
    }
    let mut proc = cmd
        .args([
            "-v",
            "error",
            "-protocol_whitelist",
            "file",
            "-show_entries",
            "format=duration",
            "-of",
            "default=noprint_wrappers=1:nokey=1",
        ])
        .arg(path)
        .stdin(Stdio::null())
        .stderr(Stdio::null())
        .stdout(Stdio::piped())
        .spawn()
        .ok()?;
    let deadline = Instant::now() + Duration::from_secs(60);
    loop {
        match proc.try_wait() {
            Ok(Some(status)) if status.success() => break,
            Ok(Some(_)) => return None,
            Ok(None) if Instant::now() < deadline => std::thread::sleep(Duration::from_millis(10)),
            _ => {
                let _ = proc.kill();
                let _ = proc.wait();
                return None;
            }
        }
    }
    let result = proc.wait_with_output().ok()?;
    std::str::from_utf8(&result.stdout)
        .ok()?
        .trim()
        .parse::<f64>()
        .ok()
        .filter(|d| d.is_finite() && *d > 0.)
}
