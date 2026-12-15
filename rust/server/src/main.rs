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
        navigator_server::video_picker(&mode);
        return Ok(());
    }
    let workspace = PathBuf::from(arg("--workspace").expect("--workspace PATH is required"));
    let data = arg("--data").map_or_else(|| workspace.clone(), PathBuf::from);
    let dist = arg("--dist").map_or_else(|| PathBuf::from("frontend/dist"), PathBuf::from);
    let port = arg("--port")
        .unwrap_or_else(|| "0".into())
        .parse::<u16>()
        .expect("invalid port");
    let host = arg("--host").unwrap_or_else(|| "127.0.0.1".into());
    let listener = TcpListener::bind((host.as_str(), port)).await?;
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
        probe: Some(navigator_server::probe_duration),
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
