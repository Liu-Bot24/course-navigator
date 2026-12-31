use crate::{extractor::Pin, processes, ytdlp::Run};
use serde_json::json;
use std::{
    fs,
    path::{Path, PathBuf},
    time::Duration,
};
use tokio_util::sync::CancellationToken;
pub(crate) fn build(root: &Path) -> PathBuf {
    let p = root.join(format!("fixture{}", std::env::consts::EXE_SUFFIX));
    assert!(std::process::Command::new("rustc")
        .args(["--edition", "2021", "tests/support/tool.rs", "-o"])
        .arg(&p)
        .status()
        .unwrap()
        .success());
    p
}
#[tokio::test]
async fn child_receives_dotenv_variables() {
    let dir = tempfile::tempdir().unwrap();
    let exe = build(dir.path());
    let environment = navigator_core::settings::Environment::from_text(
        "CN_FIXTURE_CHILD=synthetic\nPATH=from-file",
    );
    let (environment, exe) = (&environment, &exe);
    let run = |key| async move {
        processes::run(
            environment,
            exe,
            &["env", key],
            &CancellationToken::new(),
            5,
            |_| {},
        )
        .await
        .unwrap()
        .stdout
    };
    assert_eq!(run("CN_FIXTURE_CHILD").await, "synthetic");
    assert_ne!(run("PATH").await, "from-file");
}
#[tokio::test]
async fn supervised_process_tree() {
    let d = tempfile::tempdir().unwrap();
    let exe = build(d.path());
    let lock = d.path().join("child");
    let token = CancellationToken::new();
    let args = ["tree", lock.to_str().unwrap()];
    let result = processes::run(&Default::default(), &exe, &args, &token, 5, |s| {
        if s == "ready" {
            token.cancel()
        }
    })
    .await;
    assert!(result.is_err() && token.is_cancelled());
    let f = fs::File::options()
        .read(true)
        .write(true)
        .open(&lock)
        .unwrap();
    f.try_lock().unwrap();
    drop(f);
    let token = CancellationToken::new();
    assert_eq!(
        processes::run(&Default::default(), &exe, &args, &token, 1, |_| {})
            .await
            .err()
            .unwrap()
            .1,
        "Media command timed out"
    );
    let done = processes::run(&Default::default(), &exe, &["--cpu"], &token, 2, |_| {})
        .await
        .unwrap();
    assert!(done.success);
    assert_eq!(done.stdout, "avx2");
}
#[tokio::test]
async fn standalone_commands_and_retries() {
    let d = tempfile::tempdir().unwrap();
    let root = d.path();
    let path = build(root);
    let ctx = Run {
        environment: Default::default(),
        pin: Some(crate::ytdlp::Extractor::Local(Pin::fixture(path))),
        data: root.into(),
        token: CancellationToken::new(),
        job: None,
        desktop_progress: None,
    };
    // Explicit synthetic profiles avoid any lookup of a host browser.
    let request =
        |s: &str| json!({"mode":"browser","browser":"firefox:fixture","url":s,"language":"auto"});
    let limit = ctx.metadata(&request("limited-empty")).await.unwrap_err();
    assert!(limit.1.as_str().unwrap().contains("429"));
    assert_eq!(
        ctx.metadata_for(&request("limited-empty"), true)
            .await
            .unwrap()
            .0["title"],
        "Fixture"
    );
    assert!(ctx.metadata(&request("limited-with-track")).await.is_ok());
    for (kind, expected) in [("chat-only-limit", "429"), ("chat-only-login", "登录验证")] {
        let req = request(kind);
        assert_eq!(
            ctx.metadata_for(&req, true).await.unwrap().0["title"],
            "Fixture"
        );
        let error = ctx.metadata(&req).await.unwrap_err();
        assert!(error.1.as_str().unwrap().contains(expected), "{error:?}");
    }
    let m = ctx.metadata(&request("lock")).await.unwrap();
    assert_eq!(m["title"], "Fixture");
    assert!(ctx
        .metadata(&request("denied"))
        .await
        .unwrap_err()
        .1
        .as_str()
        .unwrap()
        .contains("DPAPI"));
    fs::write(
        root.join("cookies/firefox-fixture.cookies.txt"),
        "example.test\tTRUE\t/\tTRUE\t0\tname\tfixture",
    )
    .unwrap();
    assert!(ctx.metadata(&request("cache")).await.is_ok());
    let dir = root.join("subs");
    fs::create_dir(&dir).unwrap();
    fs::write(dir.join("stale.vtt"), "stale").unwrap();
    let (lines, lang) = ctx.subtitles(&request("ok"), &m, &dir, None).await.unwrap();
    assert!(!dir.join("stale.vtt").exists());
    assert_eq!(lang, "ja");
    assert_eq!(lines[0]["text"], "字幕");
    let video = ctx.video(&request("retry"), &dir, "lesson").await.unwrap();
    assert_eq!(fs::read(video).unwrap(), b"video");
    assert!(!dir.join("lesson.part").exists());
    for online in [true, false] {
        let audio = ctx
            .audio(&request("ok"), &dir, "audio", online)
            .await
            .unwrap();
        assert!(audio.ends_with(if online {
            "audio.online-source.webm"
        } else {
            "audio.opus"
        }));
    }
    let cancel = async {
        tokio::time::sleep(Duration::from_millis(150)).await;
        ctx.token.cancel()
    };
    let r = request("hang");
    let (result, _) = tokio::join!(ctx.video(&r, &dir, "cancel"), cancel);
    assert!(result.is_err());
    assert!(ctx.audio(&r, &dir, "cancel", true).await.is_err());
}
#[tokio::test]
async fn pipeline_reaps_children_and_only_publishes_success() {
    let d = tempfile::tempdir().unwrap();
    let exe = build(d.path());
    let artifacts = navigator_core::artifacts::Artifacts::default();
    for mode in ["success", "crash", "bad_decode", "cancel"] {
        let ctx = Run {
            environment: Default::default(),
            pin: None,
            data: d.path().into(),
            token: CancellationToken::new(),
            job: None,
            desktop_progress: None,
        };
        let op = artifacts.prepare(d.path(), &["audio"]).unwrap();
        let subtitle = op.path().join("transcript.vtt");
        let input = Path::new(mode);
        let work = crate::whisper::pipeline(&ctx, input, &subtitle, "Chinese", &exe, &exe, input);
        let result = if mode == "cancel" {
            let cancel = async {
                tokio::time::sleep(Duration::from_millis(130)).await;
                ctx.token.cancel()
            };
            tokio::join!(work, cancel).0
        } else {
            work.await
        };
        if mode == "success" {
            result.unwrap();
            op.commit();
            assert!(subtitle.is_file())
        } else {
            assert!(result.is_err());
            drop(op);
            assert!(!subtitle.exists())
        }
    }
}

#[cfg(windows)]
#[tokio::test]
async fn worker_selection() {
    use crate::whisper::select_worker;
    let d = tempfile::tempdir().unwrap();
    let cpu = build(d.path());
    let token = CancellationToken::new();
    assert_eq!(
        select_worker(&Default::default(), cpu.clone(), &token).await,
        cpu
    );
    let fast = d.path().join("asr-worker-avx2.exe");
    fs::write(&fast, b"fixture").unwrap();
    let slow = d.path().join("portable.exe");
    fs::copy(&cpu, &slow).unwrap();
    assert_eq!(
        select_worker(&Default::default(), cpu.clone(), &token).await,
        if cfg!(target_arch = "x86_64") {
            fast
        } else {
            cpu
        }
    );
    assert_eq!(
        select_worker(&Default::default(), slow.clone(), &token).await,
        slow
    );
}
