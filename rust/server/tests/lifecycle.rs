use navigator_server::{jobs::Kind, Config, Service};
use serde_json::Value;
use tokio::{
    net::TcpListener,
    sync::oneshot,
    time::{timeout, Duration},
};

#[tokio::test]
async fn independent_servers_progress_and_graceful_stop() {
    let dir = tempfile::tempdir().unwrap();
    let open = |name: &str| {
        Service::open(Config {
            workspace: dir.path().join(name),
            data: dir.path().join(name),
            dist: None,
            env: None,
            web_host: "127.0.0.1".into(),
            web_port: 15173,
            probe: None,
        })
        .unwrap()
    };
    let server = open("a");
    let other = open("b");
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let (tx, rx) = oneshot::channel();
    let jobs = server.jobs.clone();
    let handle = tokio::spawn(async move {
        server
            .serve(listener, async { rx.await.unwrap() })
            .await
            .unwrap()
    });
    let (start, started) = oneshot::channel();
    let job = jobs
        .submit(Kind::Study, "x", "one", move |ctx| async move {
            ctx.progress(39, "reading", "读取中");
            start.send(()).unwrap();
            ctx.token.cancelled().await;
            Ok(())
        })
        .unwrap();
    started.await.unwrap();
    let url = format!("http://{addr}/api/jobs/{}", job.job_id);
    let client = reqwest::Client::builder().no_proxy().build().unwrap();
    let body = client
        .get(&url)
        .send()
        .await
        .unwrap()
        .json::<Value>()
        .await
        .unwrap();
    assert_eq!(body["progress"], 39);
    assert_eq!(body["message"], "读取中");
    assert_eq!(other.jobs.get(&job.job_id).unwrap_err().0, 404);
    let cancel = client
        .post(format!("{url}/cancel"))
        .send()
        .await
        .unwrap()
        .json::<Value>()
        .await
        .unwrap();
    assert_eq!(cancel["status"], "cancelling");
    let tail = jobs
        .submit(Kind::Download, "y", "two", |c| async move {
            c.token.cancelled().await;
            Ok(())
        })
        .unwrap();
    tx.send(()).unwrap();
    timeout(Duration::from_secs(3), handle)
        .await
        .unwrap()
        .unwrap();
    for id in [job.job_id, tail.job_id] {
        assert_eq!(jobs.get(&id).unwrap().status, "cancelled");
    }
    assert!(TcpListener::bind(addr).await.is_ok());
}
