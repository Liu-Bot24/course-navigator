//! Snapshot before I/O, then publish under the library and job locks in that order.
use crate::{
    extractor::Pin,
    jobs::{Context, Kind},
    local, online,
    sources::{self, Ticket},
    whisper,
    ytdlp::{Extractor, Run},
    Service,
};
use navigator_core::{
    bad, conflict, courses,
    inputs::{local_extraction_input, media_input, remote_extraction_input},
    missing, string, subtitles, Result,
};
use serde_json::{json, Value as V};
use std::path::Path;

impl Service {
    fn media_tool(&self, r: &V) -> Result<Option<Extractor>> {
        if sources::file_id(string(&r["url"])).is_some() {
            return Ok(None);
        }
        #[cfg(feature = "nas")]
        if self.nas_media.is_some() && r["mode"] == "browser" {
            return self.acquisitions.open(r).map(Extractor::Desktop).map(Some);
        }
        Ok(Some(Extractor::Local(Pin::new()?)))
    }
    fn runner(&self, job: Option<Context>, pin: Option<Extractor>) -> Result<Run> {
        let token = job
            .as_ref()
            .map_or_else(|| self.stop.child_token(), |c| c.token.clone());
        Ok(Run {
            environment: self.environment(),
            job,
            desktop_progress: None,
            token,
            pin,
            data: self.lib.lock().unwrap().data.clone(),
        })
    }
}
fn publish<T>(ctx: &Run, write: impl FnOnce() -> Result<T>) -> Result<T> {
    ctx.check()?;
    if let Some(c) = &ctx.job {
        c.publish(write)
    } else {
        write()
    }
}
const RECACHE: &str = "本地视频已经在 Workspace 中，无需再次缓存。";
pub async fn handle(s: Service, kind: &str, id: &str, r: V) -> Result<V> {
    let url = string(&r["url"]);
    if kind.starts_with("download") {
        let item = s.lib.lock().unwrap().get(id)?;
        if courses::local(&item) || courses::external(&item) {
            return Err(bad(RECACHE));
        }
        let tool = s.media_tool(&r)?;
        if kind == "download-jobs" {
            let jobs = s.jobs.clone();
            let instance = string(&item["instance_id"]).to_owned();
            return Ok(json!(jobs.submit(
                Kind::Download,
                id,
                &instance,
                move |job| async move {
                    let result = async {
                        let ctx = s.runner(Some(job), tool)?;
                        let current = s.lib.lock().unwrap().validate_snapshot(&item)?;
                        download(&s, &ctx, &current, &r).await
                    }
                    .await;
                    result.map(|_| ()).map_err(|e| string(&e.1).into())
                }
            )?));
        }
        let ctx = s.runner(None, tool)?;
        return download(&s, &ctx, &item, &r).await;
    }
    let tool = s.media_tool(&r)?;
    let ticket = s.sources.begin();
    if kind == "extract-jobs" {
        let item = if let Some(key) = sources::file_id(url) {
            Some(
                s.lib
                    .lock()
                    .unwrap()
                    .get(&key)
                    .map_err(|_| missing("Local video course not found"))?,
            )
        } else {
            sources::find(&s.lib.lock().unwrap().snapshots()?, url)
        };
        let v = item.as_deref().unwrap_or(&V::Null);
        let jobs = s.jobs.clone();
        let source = url.to_owned();
        return Ok(json!(jobs.submit_extract(
            string(&v["id"]),
            string(&v["instance_id"]),
            &source,
            move |job| async move {
                extract(&s, &r, ticket, Some(job), false, tool)
                    .await
                    .map(|_| ())
                    .map_err(|e| string(&e.1).into())
            }
        )?));
    }
    extract(&s, &r, ticket, None, kind == "preview", tool).await
}
async fn download(s: &Service, ctx: &Run, item: &V, r: &V) -> Result<V> {
    if item["source_url"] != r["url"] {
        return Err(bad("视频来源已变化，请刷新课程后重试。"));
    }
    let op = local::prepare(s, item)?;
    let path = ctx.video(r, op.path(), string(&item["id"])).await?;
    let reference = local::relative(s, &op, &path)?;
    let proof = if s.nas_media.is_some() {
        Some(crate::blocking(move || navigator_core::center::MovieProof::downloaded(&path)).await?)
    } else {
        None
    };
    let mut lib = s.lib.lock().unwrap();
    let updated = publish(ctx, || {
        lib.update_with_movie(
            item,
            json!({"video_source_type":"workspace","local_video_path":reference}),
            Some(media_input),
            proof.as_ref(),
        )
    })?;
    op.commit();
    Ok(json!({"path":updated["local_video_path"]}))
}
fn playable(m: &V) -> bool {
    ["hls_manifest_url", "stream_url"]
        .iter()
        .any(|k| !string(&m[k]).is_empty())
}
pub async fn playback(s: Service, id: &str, force: bool) -> Result<V> {
    let (item, root) = {
        let mut l = s.lib.lock().unwrap();
        (l.get(id)?, l.root.clone())
    };
    if item["local_video_path"].is_string() || !force && playable(&item["metadata"]) {
        return Ok(courses::response(&item, &root));
    }
    let ctx = s.runner(None, Some(Extractor::Local(Pin::new()?)))?;
    let m = ctx
        .metadata(&json!({"url":item["source_url"],"mode":if s.nas_media.is_some(){"normal"}else{"browser"},"browser":"chrome"}))
        .await?;
    if !playable(&m) {
        return Err(bad("No playable online video URL found"));
    }
    let mut l = s.lib.lock().unwrap();
    let current = l.validate_snapshot(&item)?;
    let d = courses::duration(
        &json!({"duration":current["duration"],"metadata":m,"transcript":current["transcript"]}),
    );
    let result = l.update(&item, json!({"metadata":m,"duration":d}), Some(media_input))?;
    Ok(courses::response(&result, &root))
}
fn same(a: &V, b: &V) -> bool {
    let (Some(a), Some(b)) = (a.as_array(), b.as_array()) else {
        return false;
    };
    a.len() == b.len()
        && a.iter().zip(b).all(|(x, y)| {
            x["text"] == y["text"]
                && ["start", "end"].iter().all(|k| {
                    (x[k].as_f64().unwrap_or_default() - y[k].as_f64().unwrap_or_default()).abs()
                        <= 0.001
                })
        })
}
fn remote_input(v: &V) -> V {
    V::String(remote_extraction_input(v))
}
async fn extract(
    s: &Service,
    r: &V,
    ticket: Ticket,
    job: Option<Context>,
    preview: bool,
    tool: Option<Extractor>,
) -> Result<V> {
    let url = string(&r["url"]);
    let key = sources::file_id(url);
    let ctx = s.runner(job, tool)?;
    let cookies = crate::auth::youtube_cookie_input(r)?;
    let r = cookies.as_ref().map_or(r, |(_, request)| request);
    let mut caption = None;
    let (old, mut item, path) = if let Some(id) = key {
        let mut l = s.lib.lock().unwrap();
        let v = l.get(&id).map_err(|_| {
            if preview {
                missing("Local video course not found")
            } else {
                bad("Local video course not found")
            }
        })?;
        if preview {
            return Ok(courses::response(&v, &l.root));
        }
        let path = courses::video_path(&v, &l.root).ok_or_else(|| {
            bad(if courses::external(&v) {
                "Linked video file is unavailable"
            } else {
                "Local video not found"
            })
        })?;
        (Some(v.clone()), (*v).clone(), Some(path))
    } else {
        ctx.progress("metadata", 3, "正在读取视频信息");
        let (expected, initial) = {
            let items = s.lib.lock().unwrap().snapshots()?;
            let inputs: std::collections::HashMap<_, _> = items
                .iter()
                .filter(|_| !preview)
                .map(|v| (v["instance_id"].clone(), remote_extraction_input(v)))
                .collect();
            (sources::find(&items, url), inputs)
        };
        let (m, track) = ctx.metadata_for(r, preview).await?;
        caption = track;
        ctx.check()?;
        let mut lib = s.lib.lock().unwrap();
        ticket.check(url, &m)?;
        let (old, item) = sources::prepare(&mut lib, url, &m)?;
        if expected.as_ref().is_some_and(|e| {
            old.as_ref()
                .is_none_or(|o| o["instance_id"] != e["instance_id"])
        }) {
            return Err(conflict(
                "Course was deleted or replaced while loading its source",
            ));
        }
        if preview {
            return if let Some(old) = old {
                lib.update(&old, sources::changes(&old, &item), None)
            } else {
                lib.create(&item)
            };
        }
        if old
            .as_ref()
            .is_some_and(|v| initial.get(&v["instance_id"]) != Some(&remote_extraction_input(v)))
        {
            return Err(conflict("Course inputs changed while loading metadata; extract again from the updated course"));
        }
        (old, item, None)
    };
    let id = string(&item["id"]);
    let op = {
        let l = s.lib.lock().unwrap();
        if let Some(c) = &ctx.job {
            c.bind(&item)?
        }
        ctx.check()?;
        if path.is_none() {
            ticket.check(url, &item["metadata"])?
        }
        l.artifacts
            .prepare(&l.data, &["subtitles", id, string(&item["instance_id"])])?
    };
    ctx.progress("metadata", 8, "已读取视频信息，正在准备字幕");
    let settings = s.settings.lock().unwrap().online_asr();
    let (lines, source, language) = transcript(
        &ctx,
        r,
        &item,
        op.path(),
        path.as_deref(),
        caption.as_ref(),
        &settings,
        s,
    )
    .await?;
    if !same(&item["transcript"], &lines) {
        item["study"] = V::Null
    }
    item["transcript"] = lines;
    item["transcript_source"] = source;
    item["transcript_language"] = language;
    item["duration"] = courses::duration(&item);
    ctx.progress("saving", 96, "正在保存字幕");
    let saved = {
        let mut lib = s.lib.lock().unwrap();
        if path.is_none() {
            ticket.check(url, &item["metadata"])?
        }
        let result = publish(&ctx, || {
            if let Some(old) = old {
                lib.update(
                    &old,
                    sources::changes(&old, &item),
                    Some(if path.is_some() {
                        local_extraction_input
                    } else {
                        remote_input
                    }),
                )
            } else {
                lib.create(&item)
            }
        })?;
        op.commit();
        if path.is_some() {
            courses::response(&result, &lib.root)
        } else {
            result
        }
    };
    if matches!(string(&saved["transcript_source"]), "asr" | "online_asr") {
        let mut settings = s.settings.lock().unwrap();
        settings.auto_cleanup()
    }
    Ok(saved)
}
fn unavailable(error: &str) -> bool {
    let msg = error.to_lowercase();
    [
        "did not produce a subtitle file",
        "there are no subtitles",
        "no subtitles",
        "no automatic captions",
    ]
    .iter()
    .any(|p| msg.contains(p))
}
async fn transcript(
    ctx: &Run,
    r: &V,
    item: &V,
    dir: &Path,
    path: Option<&Path>,
    caption: Option<&crate::ytdlp::Caption>,
    settings: &V,
    service: &Service,
) -> Result<(V, V, V)> {
    let local_asr = service.nas_media.is_none();
    let m = &item["metadata"];
    let id = string(&item["id"]);
    let mode = string(&r["subtitle_source"]);
    let forced = matches!(mode, "asr" | "online_asr");
    if !forced && path.is_none() {
        ctx.progress("subtitles", 15, "正在下载站方字幕");
        match ctx.subtitles(r, m, dir, caption).await {
            Ok((v, _)) if v == json!([]) => {
                if subtitles::has_tracks(m)
                    || item["transcript"]
                        .as_array()
                        .is_some_and(|rows| !rows.is_empty())
                {
                    return Err(bad("没有取得有效字幕，原字幕已保留。"));
                }
            }
            Ok((v, language)) => {
                ctx.progress("subtitles", 88, "站方字幕已下载");
                return Ok((v, json!("subtitles"), language));
            }
            Err(e) => {
                ctx.check()?;
                if !unavailable(string(&e.1)) {
                    return Err(e);
                }
                if subtitles::has_tracks(m) {
                    return Err(bad("视频列出了字幕，但未能取得有效内容。请稍后重试。"));
                }
            }
        }
    }
    let mut r = r.clone();
    if path.is_none()
        && matches!(string(&r["language"]), "" | "auto")
        && !string(&m["language"]).trim().is_empty()
    {
        r["language"] = json!(string(&m["language"]).trim())
    }
    let language = json!(subtitles::language(string(&r["language"])));
    let reason = if path.is_some() {
        "本地视频无站方字幕"
    } else {
        "站方字幕不可用"
    };
    let mut errors = vec![];
    if !local_asr {
        // A configured API key alone is never consent to send NAS audio to it.
        #[cfg(feature = "nas")]
        if mode != "online_asr" {
            let lines = service
                .transcriptions
                .transcribe(ctx, &r, dir, id, path)
                .await?;
            return Ok((lines, json!("asr"), language));
        }
        online::configured(settings)?;
    }
    for online in [true, false] {
        if !online && !local_asr {
            break;
        }
        if forced && (mode == "online_asr") != online {
            continue;
        }
        if !forced && online {
            if online::configured(settings).is_err() {
                continue;
            }
            ctx.progress("online_asr", 32, &format!("{reason}，正在切换在线 ASR"))
        }
        ctx.check()?;
        let result = if online {
            online::transcribe(ctx, &r, dir, id, path, settings).await
        } else {
            whisper::transcribe(ctx, &r, dir, id, path).await
        };
        ctx.check()?;
        let name = if online { "在线" } else { "本地" };
        match result {
            Ok(v) if forced || v != json!([]) => {
                return Ok((
                    v,
                    json!(if online { "online_asr" } else { "asr" }),
                    language,
                ))
            }
            Ok(_) => errors.push(format!("{name} ASR 没有返回字幕")),
            Err(e) if forced => return Err(e),
            Err(e) => {
                errors.push(format!("{name} ASR 失败：{}", string(&e.1)));
                if online && local_asr {
                    ctx.progress("asr", 39, "在线 ASR 不可用，正在切换本地 ASR")
                }
            }
        }
    }
    Err(bad(&format!(
        "{reason}，且字幕兜底失败：{}",
        errors.join("；")
    )))
}
#[test]
fn restricted_fallback() {
    for error in [
        "yt-dlp did not produce a subtitle file",
        "No automatic captions",
        "There are no subtitles",
    ] {
        assert!(unavailable(error))
    }
    for error in [
        "HTTP 403",
        "Sign in to confirm",
        "timed out",
        "failed to decrypt with dpapi",
    ] {
        assert!(!unavailable(error))
    }
}
