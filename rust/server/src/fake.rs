//! Offline runner for the contract suite only. The fixture supplies values,
//! never HTTP responses. A one-shot filesystem barrier lets the original
//! test interleave edits and cancellations while a real Rust job is running.
use crate::ytdlp::Run;
use navigator_core::{bad, models::Models, string, subtitles, Result};
use serde_json::{json, Value as V};
use std::{
    fs,
    path::{Path, PathBuf},
    sync::atomic::{AtomicUsize, Ordering},
    time::Duration,
};

pub struct Fake {
    root: PathBuf,
    pub values: V,
}
pub fn runner() -> Option<Fake> {
    let root = PathBuf::from(std::env::var_os("CN_FAKE")?);
    let values = serde_json::from_slice(&fs::read(root.join("scenario.json")).unwrap()).unwrap();
    Some(Fake { root, values })
}
pub fn duration(_: &Path) -> Option<f64> {
    runner()?.values["duration"].as_f64()
}
impl Fake {
    pub(crate) fn observe_write(&self, id: &str) {
        if self.values["observe_write"] == true {
            use std::io::Write;
            writeln!(
                fs::OpenOptions::new()
                    .append(true)
                    .create(true)
                    .open(self.root.join("writes"))
                    .unwrap(),
                "{id}"
            )
            .unwrap()
        }
    }

    fn record(&self, key: &str, v: V) {
        fs::write(self.root.join(key), v.to_string()).unwrap()
    }
    pub async fn pause(&self, phase: &str, n: usize, ctx: Option<&Run>) -> Result<()> {
        if self.values["pause"] != phase || self.values["at"].as_u64().unwrap_or(1) != n as u64 {
            return Ok(());
        }
        self.record("started", json!(phase));
        for _ in 0..1600 {
            if let Some(run) = ctx {
                run.check()?
            }
            if self.root.join("release").exists() {
                return Ok(());
            }
            tokio::time::sleep(Duration::from_millis(5)).await
        }
        Err(bad("Fixture barrier timed out"))
    }
    pub async fn metadata(&self, ctx: &Run, r: &V) -> Result<V> {
        static CALL: AtomicUsize = AtomicUsize::new(0);
        let n = CALL.fetch_add(1, Ordering::SeqCst) + 1;
        self.record("fetch", json!(n));
        self.pause("metadata", n, Some(ctx)).await?;
        let url = string(&r["url"]);
        let mut m = json!({"id":"abc123","title":"Sample Lesson","duration":42,"uploader":"Sample Teacher","channel":"Sample Channel","creator":"Sample Creator","description":"A course summary mentioning D-tail terminology.","webpage_url":url,"extractor":"youtube","stream_url":"https://cdn.example.com/sample.m3u8","subtitles":["en"],"automatic_captions":[]});
        for row in [&self.values["metadata"], &self.values["sequence"][n - 1]] {
            if let Some(row) = row.as_object() {
                m.as_object_mut().unwrap().extend(row.clone())
            }
        }
        if self.values["query_id"] == true {
            m["id"] = json!(url.split("v=").last().unwrap())
        }
        Models::default().validate("VideoMetadata", &m)
    }
    pub async fn subtitle(
        &self,
        ctx: &Run,
        dir: &Path,
        metadata: &V,
        language: &str,
    ) -> Result<Option<(V, V)>> {
        static CALL: AtomicUsize = AtomicUsize::new(0);
        self.record("subtitle", json!(dir));
        self.pause(
            "subtitles",
            CALL.fetch_add(1, Ordering::SeqCst) + 1,
            Some(ctx),
        )
        .await?;
        if let Some(msg) = self.values["subtitle_error"].as_str() {
            return Err(bad(msg));
        }
        if self.values["manifest"] == true {
            return Ok(None);
        }
        if let Some(suffix) = self.values.get("suffix") {
            let part = suffix.as_str().map(|s| format!(".{s}")).unwrap_or_default();
            fs::write(
                dir.join(format!("abc123{part}.vtt")),
                "WEBVTT\n\n00:00:00.000 --> 00:00:04.000\nA subtitle\n",
            )?;
            return Ok(None);
        }
        if self.values["write_vtt"] == true {
            fs::write(dir.join("abc123.en.vtt"), "WEBVTT")?
        }
        let lines=self.values.get("lines").cloned().unwrap_or_else(||json!([{"start":0,"end":4,"text":"Opening idea."},{"start":4,"end":8,"text":"Important detail."}]));
        Ok(Some((
            lines,
            json!(subtitles::language(subtitles::choose(metadata, language))),
        )))
    }
    pub async fn download(&self, ctx: &Run, dir: &Path, id: &str) -> Result<PathBuf> {
        let path = dir.join(format!("{id}.mp4"));
        ctx.progress("download", 42, "正在缓存视频");
        fs::write(&path, b"video")?;
        self.pause("download", 1, Some(ctx)).await?;
        if self.values["download_error"] == true {
            fs::write(dir.join(format!("{id}.part")), b"partial")?;
            return Err(bad("download failed"));
        }
        tokio::time::sleep(Duration::from_millis(80)).await;
        ctx.check()?;
        Ok(path)
    }
    pub async fn asr(
        &self,
        ctx: &Run,
        r: &V,
        dir: &Path,
        source: Option<&Path>,
        info: V,
    ) -> Result<V> {
        let mut report = info;
        report["source_video_path"] = json!(source);
        report["language"] = r["language"].clone();
        report["binary"] = V::Null;
        report["yt_dlp_binary"] = V::Null;
        let online = report["online"].clone();
        self.record("asr", report);
        ctx.progress("asr", 55, "正在本地 ASR 转写音频");
        if self.values["audio"] == true {
            fs::write(dir.join("audio.wav"), b"123456")?
        }
        self.pause("asr", 1, Some(ctx)).await?;
        if let Some(e) = self.values["asr_error"].as_str() {
            return Err(bad(e));
        }
        if self.values["online"].is_boolean() && self.values["online"] != online {
            return Err(bad("Unexpected ASR provider"));
        }
        Ok(self.values.get("asr").cloned().unwrap_or_else(|| json!([])))
    }

    pub async fn picker(&self, multiple: bool) -> Result<Vec<PathBuf>> {
        self.record("picker", json!(multiple));
        self.pause("picker", 1, None).await?;
        if let Some(e) = self.values["picker_error"].as_str() {
            return Err(bad(e));
        }
        Ok(serde_json::from_value(self.values["paths"].clone()).unwrap_or_default())
    }
}
