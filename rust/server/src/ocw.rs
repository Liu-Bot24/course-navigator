//! OCW publishes its own timed captions and an anonymous archive.org download.
//! Don't treat a changed YouTube embed as evidence that captions are absent.
use crate::ytdlp::Run;
use navigator_core::{bad, models::Models, string, subtitles, Result};
use regex::Regex;
use reqwest::{Client, Url};
use serde_json::{json, Value as V};
use std::{path::Path, time::Duration};
pub fn matches(url: &str) -> bool {
    Url::parse(url).is_ok_and(|u| {
        u.scheme() == "https"
            && u.host_str() == Some("ocw.mit.edu")
            && u.port().is_none()
            && u.path().starts_with("/courses/")
            && u.path().contains("/resources/")
    })
}
pub struct Lesson {
    pub metadata: V,
    track: Url,
}
fn parse(url: &str, body: &str) -> Option<Lesson> {
    let capture = |pattern: &str| {
        Regex::new(pattern)
            .ok()?
            .captures(body)?
            .get(1)
            .map(|m| m.as_str())
    };
    let title = capture(r"(?i)<title>([^<]+)</title>")?
        .replace("&amp;", "&")
        .replace("&#39;", "'")
        .replace("&#34;", "\"");
    let mut names = title.split('|').map(str::trim);
    let id = capture(r#"id="video-player-([a-zA-Z0-9_-]+)-[0-9a-f]{32}""#)?;
    let file = capture(r#"data-downloadlink\s*=\s*"(https://archive\.org/download/[^"]+\.mp4)""#)?;
    let src = capture(r#"<track\s+kind="captions"\s+src="(/courses/[^"]+\.vtt)"\s+srclang="en""#)?;
    let track = Url::parse(url).ok()?.join(src).ok()?;
    if !matches(url) || track.host_str() != Some("ocw.mit.edu") {
        return None;
    }
    let metadata=Models::default().validate("VideoMetadata",&json!({"id":id,"title":names.next()?,"playlist_title":names.next(),"webpage_url":url,"stream_url":file,"extractor":"ocw.mit.edu","subtitles":["en"],"automatic_captions":[],"language":"en"})).ok()?;
    Some(Lesson { metadata, track })
}
async fn get(ctx: &Run, url: &str) -> Result<String> {
    let err = |_| bad("MIT OpenCourseWare 请求失败，请检查网络连接后重试");
    let request = Client::builder()
        .timeout(Duration::from_secs(30))
        .redirect(reqwest::redirect::Policy::none())
        .build()
        .map_err(err)?
        .get(url);
    tokio::select! {
    _=ctx.token.cancelled()=>Err(bad("Operation was cancelled")),
    result=async{request.send().await?.error_for_status()?.text().await}=>result.map_err(err)
    }
}
pub async fn lesson(ctx: &Run, url: &str) -> Result<Lesson> {
    parse(url, &get(ctx, url).await?)
        .ok_or_else(|| bad("MIT OpenCourseWare 未提供可识别的视频和英文字幕"))
}
pub async fn captions(ctx: &Run, url: &str, dir: &Path, lang: &str) -> Result<(V, V)> {
    if lang.split('-').next() != Some("en") {
        return Err(bad(
            "站方字幕存在，但当前访问方式没有下载到字幕；请使用浏览器模式或 cookies 重新提取。",
        ));
    }
    let selected = lesson(ctx, url).await?;
    let raw = get(ctx, selected.track.as_str()).await?;
    let lines = subtitles::parse(&raw, "vtt").map_err(|s| bad(&s))?;
    if lines == json!([]) {
        return Err(bad("MIT OpenCourseWare 字幕为空"));
    }
    std::fs::write(
        dir.join(format!("{}.en.vtt", string(&selected.metadata["id"]))),
        raw,
    )?;
    Ok((lines, json!("en")))
}
#[test]
fn course_page() {
    let url = "https://ocw.mit.edu/courses/test/resources/lesson/";
    let body = r#"<title>Lecture | Course</title><video id="video-player-test-0123456789abcdef0123456789abcdef" data-downloadlink = "https://archive.org/download/test/x.mp4"><track kind="captions" src="/courses/test/test.vtt" srclang="en">"#;
    assert_eq!(parse(url, body).unwrap().metadata["title"], "Lecture");
    assert!(parse(&url.replace("ocw.", "notocw."), body).is_none());
    assert!(parse(url, &body.replace("archive.org", "other.test")).is_none());
}
