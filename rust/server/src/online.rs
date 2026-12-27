//! Direct MP3 encoding, overlapping chunks and timestamped responses.
use crate::{
    processes::{probe, run, tool},
    ytdlp::Run,
};
use navigator_core::{bad, string, subtitles, Result};
use reqwest::multipart::{Form, Part};
use serde_json::{json, Value as V};
use std::{
    collections::HashSet,
    path::{Path, PathBuf},
    time::Duration,
};
const LIMIT: u64 = 20 * 1024 * 1024;
pub fn configured(settings: &V) -> Result<()> {
    let p = string(&settings["provider"]);
    let service = &settings[p];
    if p == "none" {
        return Err(bad(
            "请先选择在线 ASR 服务，或把字幕来源改为原字幕优先/本地 ASR。",
        ));
    }
    if p != "custom" && string(&service["api_key"]).is_empty() {
        return Err(bad("在线 ASR 需要先在模型配置中填写 API Key"));
    }
    if p == "custom"
        && ["base_url", "model"]
            .iter()
            .any(|k| string(&service[k]).is_empty())
    {
        return Err(bad("自定义在线 ASR 需要填写接口地址和模型名称"));
    }
    Ok(())
}
pub async fn transcribe(
    ctx: &Run,
    r: &V,
    dir: &Path,
    id: &str,
    source: Option<&Path>,
    settings: &V,
) -> Result<V> {
    configured(settings)?;
    ctx.check()?;
    let report = |n, msg: &str| ctx.progress("online_asr", n, msg);
    report(5, "正在为在线 ASR 准备音频");
    let audio = dir.join(format!("{id}.online-asr.mp3"));
    prepare_audio(ctx, r, id, source, &audio, "online_asr").await?;
    report(38, "正在检查在线 ASR 音频分块");
    let chunks = chunks(ctx, &audio, dir, id, LIMIT).await?;
    let count = chunks.len();
    let progress = |i: usize| 42 + (i as f64 / count as f64 * 46.).round_ties_even() as u8;
    let mut lines = vec![];
    for (i, (path, offset)) in chunks.into_iter().enumerate() {
        ctx.check()?;
        let n = i + 1;
        report(progress(i), &format!("正在请求在线 ASR 第 {n}/{count} 段"));
        let payload = tokio::select! {
        _=ctx.token.cancelled()=>return Err(bad("Online ASR request was cancelled")),
        result=request(settings,&path,string(&r["language"]),&ctx.environment)=>result?
        };
        ctx.check()?;
        lines.extend(segments(&payload, offset)?);
        report(progress(n), &format!("已完成在线 ASR 第 {n}/{count} 段"));
    }
    report(94, "在线 ASR 已返回，正在合并字幕");
    Ok(merge(lines))
}
/// Encode only the first audio track. No source path, cover art or metadata
/// travels with a transcription request.
pub(crate) async fn prepare_audio(
    ctx: &Run,
    r: &V,
    id: &str,
    source: Option<&Path>,
    audio: &Path,
    phase: &str,
) -> Result<()> {
    let tmp;
    let download;
    let input = if let Some(p) = source {
        p
    } else {
        tmp = tempfile::tempdir_in(audio.parent().unwrap())?;
        download = ctx.audio(r, tmp.path(), id, true).await?;
        &download
    };
    ctx.progress(
        phase,
        28,
        if phase == "online_asr" {
            "正在压缩在线 ASR 音频"
        } else {
            "正在为电脑转写提取音频"
        },
    );
    encode(
        ctx,
        &[
            "-y",
            "-i",
            &input.to_string_lossy(),
            "-map",
            "0:a:0",
            "-vn",
            "-map_metadata",
            "-1",
            "-map_chapters",
            "-1",
            "-af",
            "aformat=sample_fmts=s16:sample_rates=16000:channel_layouts=mono",
            "-b:a",
            "64k",
            &audio.to_string_lossy(),
        ],
        audio,
        "ffmpeg failed to compress audio for ASR",
    )
    .await
}
async fn encode(ctx: &Run, args: &[&str], path: &Path, fallback: &str) -> Result<()> {
    let program = tool("ffmpeg").ok_or_else(|| bad("ASR 需要 ffmpeg 来抽取并压缩音频"))?;
    let out = run(&ctx.environment, &program, args, &ctx.token, 0, |_| {}).await?;
    if !out.success || !path.is_file() {
        return Err(bad(if out.stderr.is_empty() {
            fallback
        } else {
            &out.stderr
        }));
    }
    Ok(())
}
fn ranges(size: u64, limit: u64, duration: f64) -> Vec<(f64, f64)> {
    let count = size.div_ceil(limit).clamp(2, 24);
    let length = duration / count as f64;
    (0..count)
        .map(|i| {
            (
                (length * i as f64 - 5.).max(0.),
                (length * (i + 1) as f64 + 5.).min(duration),
            )
        })
        .collect()
}
async fn chunks(
    ctx: &Run,
    path: &Path,
    dir: &Path,
    id: &str,
    limit: u64,
) -> Result<Vec<(PathBuf, f64)>> {
    let size = path.metadata()?.len();
    if size <= limit {
        return Ok(vec![(path.into(), 0.)]);
    }
    let duration = probe(&ctx.environment, path, &ctx.token)
        .await
        .ok_or_else(|| bad("无法读取音频时长，不能为在线 ASR 分块"))?;
    let mut chunks = vec![];
    for (i, (start, end)) in ranges(size, limit, duration).into_iter().enumerate() {
        let target = dir.join(format!("{id}.online-asr.part-{:03}.mp3", i + 1));
        encode(
            ctx,
            &[
                "-y",
                "-ss",
                &format!("{start:.3}"),
                "-i",
                &path.to_string_lossy(),
                "-t",
                &format!("{:.3}", end - start),
                "-vn",
                "-ac",
                "1",
                "-ar",
                "16000",
                "-b:a",
                "64k",
                &target.to_string_lossy(),
            ],
            &target,
            "ffmpeg failed to split audio for online ASR",
        )
        .await?;
        chunks.push((target, start));
    }
    Ok(chunks)
}
fn fields(provider: &str, model: &str, lang: &str) -> Vec<(&'static str, String)> {
    let mut data = vec![];
    let language = lang.trim().split('-').next().unwrap().to_lowercase();
    if provider == "xai" {
        if matches!(
            language.as_str(),
            "en" | "fr"
                | "de"
                | "it"
                | "pt"
                | "pl"
                | "tr"
                | "ru"
                | "nl"
                | "cs"
                | "ar"
                | "es"
                | "ja"
                | "ko"
                | "hi"
                | "th"
                | "vi"
        ) {
            data.push(("language", language));
            data.push(("format", "true".into()))
        }
    } else {
        data.push(("model", model.into()));
        data.push(("response_format", "verbose_json".into()));
        data.push(("timestamp_granularities[]", "segment".into()));
        if lang != "auto" && !language.is_empty() {
            data.push(("language", language))
        }
    }
    data
}
fn detail(mut v: &V) -> Option<&str> {
    while v.is_object() {
        for key in ["message", "detail", "error"] {
            let s = string(&v[key]).trim();
            if !s.is_empty() {
                return Some(s);
            }
        }
        v = &v["error"];
    }
    None
}
async fn request(
    settings: &V,
    path: &Path,
    lang: &str,
    environment: &navigator_core::settings::Environment,
) -> Result<V> {
    let p = string(&settings["provider"]);
    let service = &settings[p];
    let (label, base, model) = match p {
        "groq" => (
            "Groq",
            "https://api.groq.com/openai/v1",
            "whisper-large-v3-turbo",
        ),
        "openai" => ("OpenAI", "https://api.openai.com/v1", "whisper-1"),
        "xai" => ("xAI", "https://api.x.ai/v1", ""),
        _ => (
            "自定义",
            string(&service["base_url"]),
            string(&service["model"]),
        ),
    };
    let base = base.trim_end_matches('/');
    let url = if p == "xai" {
        format!("{base}/stt")
    } else if base.ends_with("/audio/transcriptions") {
        base.into()
    } else {
        format!("{base}/audio/transcriptions")
    };
    let err = |e: reqwest::Error| {
        if e.is_timeout() {
            bad(&format!(
                "{label} 在线 ASR 请求超时，请稍后重试或换用更短的视频。"
            ))
        } else {
            bad(&format!("{label} 在线 ASR 请求失败：{}", e.without_url()))
        }
    };
    let mut form = Form::new();
    for (k, v) in fields(p, model, lang) {
        form = form.text(k, v)
    }
    let file = tokio::fs::File::open(path).await?;
    let part = Part::stream_with_length(file, path.metadata()?.len())
        .file_name(path.file_name().unwrap().to_string_lossy().into_owned())
        .mime_str("audio/mpeg")
        .map_err(err)?;
    let timeout = Duration::from_secs(300);
    let client = crate::network::client(environment)?
        .connect_timeout(timeout)
        .read_timeout(timeout)
        .redirect(reqwest::redirect::Policy::none())
        .build()
        .map_err(err)?;
    let mut request = client.post(url);
    if let Some(key) = service["api_key"].as_str().filter(|s| !s.trim().is_empty()) {
        request = request.bearer_auth(key);
    }
    let response = tokio::time::timeout(timeout, request.multipart(form.part("file", part)).send())
        .await
        .map_err(|_| {
            bad(&format!(
                "{label} 在线 ASR 请求超时，请稍后重试或换用更短的视频。"
            ))
        })?
        .map_err(err)?;
    let status = response.status().as_u16();
    let is_json = response
        .headers()
        .get("content-type")
        .is_some_and(|v| v.to_str().unwrap_or("").contains("json"));
    let body = response.text().await.map_err(err)?;
    let parsed = is_json
        .then(|| serde_json::from_str::<V>(&body).ok())
        .flatten();
    if status >= 400 {
        let fallback: String = body.trim().chars().take(500).collect();
        let description = parsed
            .as_ref()
            .and_then(detail)
            .unwrap_or(if fallback.is_empty() {
                "接口没有返回错误详情"
            } else {
                &fallback
            });
        return Err(bad(&format!(
            "{label} 在线 ASR 请求失败（HTTP {status}）：{description}"
        )));
    }
    if is_json {
        return parsed.ok_or_else(|| bad("在线 ASR 返回格式无法识别"));
    }
    Ok(V::String(body))
}
fn number(v: &V) -> Option<f64> {
    v.as_f64()
        .or_else(|| string(v).parse().ok())
        .filter(|n| n.is_finite())
}
fn line(start: f64, end: f64, text: &str) -> V {
    json!({"start":start,"end":end,"text":text})
}
fn words(items: &[V]) -> Vec<V> {
    let mut lines = vec![];
    let mut group = vec![];
    let (mut a, mut b) = (0., 0.);
    let join = |words: &[&str]| {
        words.join(
            if words
                .iter()
                .any(|s| s.chars().any(|c| ('\u{4e00}'..='\u{9fff}').contains(&c)))
            {
                ""
            } else {
                " "
            },
        )
    };
    for w in items {
        let text = string(&w["word"]);
        let text = if text.is_empty() {
            string(&w["text"])
        } else {
            text
        }
        .trim();
        let Some(start) = number(&w["start"]).or_else(|| number(&w["start_time"])) else {
            continue;
        };
        let Some(end) = number(&w["end"]).or_else(|| number(&w["end_time"])) else {
            continue;
        };
        if text.is_empty() || end <= start {
            continue;
        }
        if !group.is_empty()
            && (group
                .iter()
                .map(|s: &&str| s.chars().count())
                .sum::<usize>()
                >= 32
                || start - b >= 0.8
                || end - a >= 7.)
        {
            lines.push(line(a, b, &join(&group)));
            group.clear()
        }
        if group.is_empty() {
            a = start
        }
        group.push(text);
        b = end;
    }
    if !group.is_empty() {
        lines.push(line(a, b, &join(&group)))
    }
    lines
}
fn segments(p: &V, offset: f64) -> Result<Vec<V>> {
    let mut lines = vec![];
    if !p.is_string() && !p.is_object() {
        return Err(bad("在线 ASR 返回格式无法识别"));
    }
    if let Some(items) = ["segments", "results", "chunks"]
        .iter()
        .filter_map(|k| p[k].as_array())
        .find(|a| !a.is_empty())
    {
        for item in items {
            let (Some(a), Some(b)) = (number(&item["start"]), number(&item["end"])) else {
                continue;
            };
            let t = string(&item["text"]);
            let t = if t.is_empty() {
                string(&item["transcript"])
            } else {
                t
            }
            .trim();
            if !t.is_empty() && b > a {
                lines.push(line(a, b, t))
            }
        }
    }
    if lines.is_empty() {
        if let Some(items) = [&p["words"], &p["word_timestamps"], &p["result"]["words"]]
            .into_iter()
            .filter_map(V::as_array)
            .find(|a| !a.is_empty())
        {
            lines = words(items)
        } else {
            let text = p.as_str().unwrap_or_else(|| string(&p["text"])).trim();
            if !text.contains("-->") {
                return Err(bad(if p.is_string() {
                    "在线 ASR 接口只返回了纯文本，没有可用于字幕的时间戳"
                } else {
                    "在线 ASR 返回结果没有 segment 或 word 时间戳，无法生成字幕"
                }));
            }
            lines = subtitles::parse(
                text,
                if text.to_ascii_uppercase().starts_with("WEBVTT") {
                    "vtt"
                } else {
                    "srt"
                },
            )
            .unwrap()
            .as_array()
            .unwrap()
            .clone();
        }
    }
    for v in &mut lines {
        for k in ["start", "end"] {
            v[k] = json!(number(&v[k]).unwrap() + offset)
        }
    }
    Ok(lines)
}
fn merge(mut lines: Vec<V>) -> V {
    let start = |v: &V| number(&v["start"]).unwrap();
    lines.sort_by(|a, b| {
        start(a)
            .total_cmp(&start(b))
            .then_with(|| number(&a["end"]).partial_cmp(&number(&b["end"])).unwrap())
    });
    let mut seen = HashSet::new();
    let mut result = Vec::new();
    for v in lines {
        if seen.insert((start(&v).round_ties_even() as i64, v["text"].clone()))
            && !result
                .last()
                .is_some_and(|p| (start(&v) - start(p)).abs() <= 0.5 && p["text"] == v["text"])
        {
            result.push(v)
        }
    }
    V::Array(result)
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn timestamps() {
        assert_eq!(ranges(21, 20, 100.), [(0., 55.), (45., 100.)]);
        let a=segments(&json!({"words":[{"word":"你","start":0,"end":1},{"word":"好","start_time":1,"end_time":2}]}),45.).unwrap();
        assert_eq!(a, [line(45., 47., "你好")]);
        let b = segments(
            &json!({"segments":[{"text":"你好","start":"45.1","end":47}]}),
            0.,
        )
        .unwrap();
        assert_eq!(merge([a, b].concat()), json!([line(45., 47., "你好")]));
        assert_eq!(
            segments(&json!("00:00.000 --> 00:01.000\nok"), 2.).unwrap(),
            [line(2., 3., "ok")]
        );
        assert!(segments(&json!("plain"), 0.).is_err());
    }
    #[test]
    fn provider_forms() {
        for lang in ["auto", "zh-CN"] {
            assert!(fields("xai", "", lang).is_empty())
        }
        assert_eq!(
            fields("xai", "", "en-US"),
            [("language", "en".into()), ("format", "true".into())]
        );
        assert_eq!(fields("custom", "m", "zh-Hans")[3].1, "zh");
        assert_eq!(detail(&json!({"error":{"message":"bad"}})), Some("bad"));
    }
}

#[cfg(test)]
mod http_tests {
    use super::*;
    use axum::{
        body::Bytes,
        http::{HeaderMap, StatusCode},
        routing::post,
        Json, Router,
    };
    async fn fixture() -> (tempfile::TempDir, V, tokio::task::JoinHandle<()>) {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join("sample.mp3"), "mock mp3").unwrap();
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = format!("http://{}", listener.local_addr().unwrap());
        let route = post(|h: HeaderMap, b: Bytes| async move {
            let content = String::from_utf8_lossy(&b);
            assert_eq!(h["authorization"], "Bearer fixture");
            for token in [
                "mock mp3",
                "audio/mpeg",
                "timestamp_granularities[]",
                "fixture-model",
                "verbose_json",
                "name=\"language\"",
            ] {
                assert!(content.contains(token))
            }
            (
                StatusCode::TOO_MANY_REQUESTS,
                Json(json!({"error":{"message":"fixture limit"}})),
            )
        });
        let handle = tokio::spawn(async move {
            axum::serve(
                listener,
                Router::new().route("/audio/transcriptions", route),
            )
            .await
            .unwrap()
        });
        (
            dir,
            json!({"provider":"custom","custom":{"base_url":address,"api_key":"fixture","model":"fixture-model"}}),
            handle,
        )
    }
    #[tokio::test]
    async fn keyless_endpoint_omits_authorization() {
        let d = tempfile::tempdir().unwrap();
        let file = d.path().join("sample.mp3");
        std::fs::write(&file, b"synthetic audio").unwrap();
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = listener.local_addr().unwrap();
        let handler = post(|h: HeaderMap, b: Bytes| async move {
            assert!(!h.contains_key("authorization"));
            assert!(String::from_utf8_lossy(&b).contains("\r\n\r\nzh\r\n"));
            Json(json!({"segments":[{"start":0,"end":1.0,"text":"测试"}]}))
        });
        let serve = tokio::spawn(async move {
            axum::serve(
                listener,
                Router::new().route("/v1/audio/transcriptions", handler),
            )
            .await
            .unwrap()
        });
        let settings = json!({"provider":"custom","custom":{"base_url":format!("http://{address}/v1"),"model":"test"}});
        configured(&settings).unwrap();
        assert!(configured(&json!({"provider":"openai","openai":{}})).is_err());
        let result = request(&settings, &file, "zh-CN", &Default::default())
            .await
            .unwrap();
        assert_eq!(result["segments"][0]["text"], "测试");
        serve.abort();
    }

    #[tokio::test]
    async fn multipart_and_http_error() {
        let (dir, mut settings, task) = fixture().await;
        for _ in 0..2 {
            let err = request(
                &settings,
                &dir.path().join("sample.mp3"),
                "zh-Hans",
                &Default::default(),
            )
            .await
            .unwrap_err();
            assert_eq!(err.1, "自定义 在线 ASR 请求失败（HTTP 429）：fixture limit");
            settings["custom"]["base_url"] = json!(format!(
                "{}/audio/transcriptions",
                string(&settings["custom"]["base_url"])
            ))
        }
        task.abort();
        let _ = task.await;
    }
    #[tokio::test]
    async fn cancelled_before_media() {
        let (dir, settings, task) = fixture().await;
        let ctx = Run {
            environment: Default::default(),
            job: None,
            desktop_progress: None,
            token: Default::default(),
            pin: None,
            data: dir.path().into(),
        };
        ctx.token.cancel();
        assert!(
            transcribe(&ctx, &json!({}), dir.path(), "x", None, &settings)
                .await
                .is_err()
        );
        assert_eq!(dir.path().read_dir().unwrap().count(), 1);
        task.abort();
    }
}
