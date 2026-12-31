//! Reuse a single VTT track from this job's watch-page response. Never put
//! the signed URL into process arguments, logs, course metadata or NAS traffic.
use super::{newest, Action, Extractor, Run};
use crate::{auth, processes, sources};
use navigator_core::{bad, string, subtitles, Result};
use serde_json::{json, Value as V};
use std::{fs, path::Path, process::Stdio};
use tokio::io::AsyncWriteExt;

pub(super) fn source_language(metadata: &V, track: &str) -> Option<String> {
    let lang = if metadata["extractor"] == "youtube" {
        track.strip_suffix("-orig").unwrap_or(track)
    } else {
        track
    };
    subtitles::language(lang)
}

pub(crate) struct Caption {
    input: Vec<u8>,
    request: V,
    language: String,
    source: String,
}
impl Caption {
    pub(super) fn select(raw: &V, metadata: &V, request: V) -> Option<Self> {
        if request["subtitle_source"] != "subtitles" || raw["extractor"] != "youtube" {
            return None;
        }
        let id = sources::youtube_id(&reqwest::Url::parse(string(&request["url"])).ok()?)?;
        if raw["id"] != id {
            return None;
        }
        let lang = subtitles::choose(metadata, string(&request["language"]));
        let source = source_language(metadata, lang)?;
        let tracks = ["subtitles", "automatic_captions"]
            .iter()
            .find_map(|key| raw[key][lang].as_array().filter(|a| !a.is_empty()))?;
        let row = tracks.iter().find(|row| row["ext"] == "vtt")?;
        let url = reqwest::Url::parse(row["url"].as_str()?).ok()?;
        if url.scheme() != "https"
            || url.host_str() != Some("www.youtube.com")
            || !url.username().is_empty()
            || url.password().is_some()
            || url.port().is_some()
            || url.path() != "/api/timedtext"
            || url.as_str().len() > 32768
            || url.fragment().is_some()
            || !url
                .query_pairs()
                .filter(|(key, _)| key == "v")
                .map(|(_, v)| v)
                .eq([id.as_str()])
        {
            return None;
        }
        let input = serde_json::to_vec(
            &json!({"id":id,"title":id,"extractor":"youtube","formats":[],
            "subtitles":{(lang):[{"url":url.as_str(),"ext":"vtt"}]}}),
        )
        .ok()?;
        let language = lang.to_owned();
        Some(Self {
            input,
            language,
            request,
            source,
        })
    }
    pub(super) async fn fetch(&self, ctx: &Run, dir: &Path) -> Result<Option<(V, V)>> {
        ctx.check()?;
        let Some(Extractor::Local(pin)) = &ctx.pin else {
            return Ok(None);
        };
        let temp = tempfile::tempdir_in(dir)?;
        let path = temp.path().join("%(id)s.%(ext)s");
        let mut args = Action::Subs.args(
            &self.request,
            &path.to_string_lossy(),
            &self.language,
            &ctx.environment
                .var("COURSE_NAVIGATOR_JS_RUNTIME")
                .unwrap_or_default(),
        )?;
        // Do not allow a new watch-page lookup from --load-info-json or a
        // local configuration. A stale URL can use the regular path below.
        args.truncate(args.len() - 2);
        args.extend(
            [
                "--ignore-config",
                "--no-cache-dir",
                "--retries",
                "0",
                "--load-info-json",
                "-",
            ]
            .map(String::from),
        );
        let mut child = processes::spawn(
            &ctx.environment,
            &pin.path,
            &args.iter().map(String::as_str).collect::<Vec<_>>(),
            Stdio::piped(),
            Stdio::piped(),
        )?;
        let mut stdin = child
            .stdin()
            .take()
            .ok_or_else(|| bad("提取器输入不可用"))?;
        let write = async move { stdin.write_all(&self.input).await };
        let (sent, out) = tokio::join!(
            write,
            processes::collect(child.as_mut(), &ctx.token, 180, |_| {})
        );
        let out = out?;
        let file = newest(temp.path(), "", &["vtt"]);
        let Some(file) = file.filter(|_| out.success && sent.is_ok()) else {
            if auth::rate_limited(&out.stderr) {
                return Err(bad(auth::LIMITED));
            }
            if auth::login(&out.stderr) {
                return Err(bad("视频网站要求登录验证，未能下载字幕。"));
            }
            return Ok(None);
        };
        let parsed = subtitles::parse(&String::from_utf8_lossy(&fs::read(file)?), "vtt").ok();
        Ok(parsed
            .filter(|v| v.as_array().is_some_and(|lines| !lines.is_empty()))
            .map(|v| (v, json!(self.source))))
    }
}

#[test]
fn yt_track_suffix_is_not_a_language_subtag() {
    let metadata = json!({"extractor":"youtube"});
    assert_eq!(
        source_language(&metadata, "en-US-orig").as_deref(),
        Some("en-US")
    );
    assert_eq!(source_language(&metadata, "ja-orig").as_deref(), Some("ja"));
    assert_eq!(source_language(&metadata, "live_chat"), None);
    assert_eq!(
        source_language(&V::Null, "ja-orig").as_deref(),
        Some("ja-orig")
    );
}

#[test]
fn selected_caption_must_match_video_origin_and_language() {
    let req =
        json!({"url":"https://youtu.be/TestMedia08","subtitle_source":"subtitles","language":"en"});
    let meta = json!({"id":"TestMedia08","extractor":"youtube","subtitles":["en"],"automatic_captions":["en"]});
    let mut raw = json!({"id":"TestMedia08","extractor":"youtube","subtitles":{"en":[{"ext":"vtt","url":"https://www.youtube.com/api/timedtext?v=TestMedia08"}]},"automatic_captions":{"en":[{"ext":"vtt","url":"https://www.youtube.com/api/timedtext?v=TestMedia08&kind=asr"}]}});
    let picked = Caption::select(&raw, &meta, req.clone()).unwrap();
    assert!(!String::from_utf8(picked.input)
        .unwrap()
        .contains("kind=asr"));
    for url in [
        "https://example.test/api/timedtext?v=TestMedia08",
        "https://www.youtube.com/api/timedtext?v=TestMedia09",
        "https://www.youtube.com/api/timedtext?v=TestMedia08&v=TestMedia09",
        "http://www.youtube.com/api/timedtext?v=TestMedia08",
        "https://www.youtube.com/redirect?v=TestMedia08",
    ] {
        raw["subtitles"]["en"][0]["url"] = json!(url);
        assert!(Caption::select(&raw, &meta, req.clone()).is_none());
    }
}
