use crate::{
    auth,
    extractor::Pin,
    jobs::Context,
    processes::{self, Output},
};
use navigator_core::{bad, models::Models, string, subtitles, Result};
use regex::Regex;
use serde_json::{json, Value as V};
use std::{
    fs,
    path::{Path, PathBuf},
    sync::LazyLock,
    time::Duration,
};
use tokio_util::sync::CancellationToken;

pub struct Run {
    pub token: CancellationToken,
    pub job: Option<Context>,
    pub pin: Option<Pin>,
    pub data: PathBuf,
}
impl Run {
    pub fn progress(&self, phase: &str, n: u8, msg: &str) {
        if let Some(c) = &self.job {
            c.progress(n, phase, msg)
        }
    }
    pub fn check(&self) -> Result<()> {
        if self.token.is_cancelled() {
            return Err(bad("Operation was cancelled"));
        }
        Ok(())
    }
}
#[derive(Clone, Copy, PartialEq)]
enum Action {
    Info,
    Subs,
    Video,
    Audio,
    Online,
}
impl Action {
    fn args(self, r: &V, path: &str, lang: &str) -> Result<Vec<String>> {
        let runtime =
            auth::runtime(&std::env::var("COURSE_NAVIGATOR_JS_RUNTIME").unwrap_or_default())?;
        let mut args: Vec<String> = match self {
            Self::Info => vec![
                "--skip-download",
                "--dump-json",
                "--no-warnings",
                "--ignore-no-formats-error",
            ],
            Self::Subs => vec![
                "--skip-download",
                "--ignore-no-formats-error",
                "--write-subs",
                "--write-auto-subs",
                "--sub-langs",
                lang,
                "--sub-format",
                "vtt/srt/best",
                "--convert-subs",
                "vtt",
                "--output",
                path,
            ],
            Self::Video => vec![
                "--newline",
                "--format",
                "bv*+ba/b",
                "--merge-output-format",
                "mp4",
                "--output",
                path,
            ],
            Self::Audio => vec![
                "--extract-audio",
                "--audio-format",
                "best",
                "--output",
                path,
            ],
            Self::Online => vec!["--format", "bestaudio/best", "--output", path],
        }
        .into_iter()
        .map(String::from)
        .collect();
        args.extend(runtime);
        if self == Self::Info {
            args.extend(
                [
                    "--format",
                    "best/bestvideo*+bestaudio/best",
                    "--write-subs",
                    "--write-auto-subs",
                    "--sub-langs",
                    "all",
                    "--sub-format",
                    "vtt/srt/best",
                ]
                .map(String::from),
            )
        }
        args.extend(auth::args(r)?);
        args.push("--".into());
        args.push(string(&r["url"]).into());
        Ok(args)
    }
    fn error(self) -> &'static str {
        match self {
            Self::Info => "yt-dlp metadata extraction failed",
            Self::Subs => "yt-dlp subtitle extraction failed",
            Self::Video => "yt-dlp video download failed",
            _ => "yt-dlp audio extraction failed",
        }
    }
}
fn percent(line: &str) -> Option<u8> {
    static P: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(\d+(?:\.\d+)?)%").unwrap());
    Some(P.captures(line)?[1].parse::<f64>().ok()? as u8)
}
impl Run {
    async fn attempt(&self, action: Action, r: &V, template: &str, lang: &str) -> Result<Output> {
        #[cfg(windows)]
        let snapshot = auth::snapshot(r);
        #[cfg(windows)]
        let r = snapshot.as_ref().map_or(r, |(_, request)| request);
        let args = action.args(r, template, lang)?;
        let timeout = if matches!(action, Action::Info | Action::Subs) {
            180
        } else {
            0
        };
        let mut out = processes::run(
            &self.pin.as_ref().unwrap().path,
            &args.iter().map(String::as_str).collect::<Vec<_>>(),
            &self.token,
            timeout,
            |line| {
                if action == Action::Video {
                    if let Some(p) = percent(line) {
                        self.progress("download", p.clamp(1, 95), "正在缓存视频")
                    }
                }
            },
        )
        .await
        .map_err(|e| {
            if e.1 == "Media command timed out" {
                bad("yt-dlp 在 180 秒内没有响应，请检查网络连接后重试")
            } else {
                e
            }
        })?;
        if action == Action::Video && !out.success {
            out.stderr = format!("{}\n{}", out.stdout, out.stderr).trim().into()
        }
        Ok(out)
    }
    async fn call(&self, action: Action, req: &V, template: &Path, lang: &str) -> Result<String> {
        self.check()?;
        let mut direct;
        let req = if matches!(action, Action::Video | Action::Audio | Action::Online)
            && crate::ocw::matches(string(&req["url"]))
        {
            let lesson = crate::ocw::lesson(self, string(&req["url"])).await?;
            direct = req.clone();
            direct["url"] = lesson.metadata["stream_url"].clone();
            direct["mode"] = json!("normal");
            &direct
        } else {
            req
        };
        let path = template.to_string_lossy();
        let cookies = self.data.join("cookies");
        let cache =
            (!matches!(action, Action::Video | Action::Online)).then_some(cookies.as_path());
        let mut active = auth::cached(req, cache)?;
        let mut result = self.attempt(action, &active, &path, lang).await?;
        if !result.success && req["mode"] == "browser" {
            if action != Action::Video {
                let profiles = auth::profiles(req);
                if auth::login(&result.stderr) {
                    let mut found = false;
                    for p in &profiles {
                        let profile = auth::cached(p, cache)?;
                        let out = self.attempt(action, &profile, &path, lang).await?;
                        if out.success {
                            return Ok(out.stdout);
                        }
                        if !found && auth::denied(&out.stderr) {
                            result = out;
                            active = profile;
                            found = true
                        }
                    }
                }
                if let Some(dir) = cache {
                    for p in std::iter::once(req).chain(&profiles) {
                        if let Some(r) = auth::from_cache(dir, p) {
                            let out = self.attempt(action, &r, &path, lang).await?;
                            if out.success {
                                return Ok(out.stdout);
                            }
                        }
                    }
                }
            }
            if auth::denied(&result.stderr) {
                if action == Action::Video {
                    // Each download owns a fresh directory. No other instance's files are here.
                    for file in fs::read_dir(template.parent().unwrap())? {
                        let file = file?;
                        if file.file_type()?.is_file() {
                            fs::remove_file(file.path())?
                        }
                    }
                }
                let mut public = req.clone();
                public["mode"] = json!("normal");
                let out = self.attempt(action, &public, &path, lang).await?;
                if out.success || action == Action::Video {
                    result = out;
                    active = public
                }
            }
        }
        if result.success {
            return Ok(result.stdout);
        }
        Err(bad(&auth::friendly(
            if result.stderr.is_empty() {
                action.error()
            } else {
                &result.stderr
            },
            &active,
        )))
    }
    pub async fn metadata(&self, r: &V) -> Result<V> {
        #[cfg(feature = "test-runner")]
        if let Some(f) = crate::fake::runner() {
            return f.metadata(self, r).await;
        }
        let url = string(&r["url"]);
        if crate::ocw::matches(url) {
            if let Ok(lesson) = crate::ocw::lesson(self, url).await {
                return Ok(lesson.metadata);
            }
        }
        let raw = self.call(Action::Info, r, Path::new(""), "").await?;
        let v: V = serde_json::from_str(&raw).map_err(|_| bad("yt-dlp returned invalid JSON"))?;
        metadata(&v, string(&r["url"]))
    }
    pub async fn video(&self, r: &V, dir: &Path, id: &str) -> Result<PathBuf> {
        #[cfg(feature = "test-runner")]
        if let Some(f) = crate::fake::runner() {
            return f.download(self, dir, id).await;
        }
        self.progress("download", 1, "正在准备缓存视频");
        self.call(Action::Video, r, &dir.join(format!("{id}.%(ext)s")), "")
            .await?;
        self.progress("download", 98, "正在整理缓存文件");
        newest(dir, &format!("{id}."), &[])
            .ok_or_else(|| bad("yt-dlp did not produce a video file"))
    }
    pub async fn audio(&self, r: &V, dir: &Path, id: &str, online: bool) -> Result<PathBuf> {
        let prefix = if online {
            format!("{id}.online-source.")
        } else {
            format!("{id}.")
        };
        self.call(
            if online {
                Action::Online
            } else {
                Action::Audio
            },
            r,
            &dir.join(format!("{prefix}%(ext)s")),
            "",
        )
        .await?;
        let audio = &[
            "aac", "aiff", "alac", "flac", "m4a", "mka", "mp3", "ogg", "opus", "wav", "webm", "wma",
        ];
        newest(dir, &prefix, if online { &[] } else { audio }).ok_or_else(|| {
            bad(if online {
                "yt-dlp did not produce an audio file for online ASR"
            } else {
                "yt-dlp did not produce an audio file for ASR"
            })
        })
    }
    pub async fn subtitles(&self, r: &V, m: &V, dir: &Path) -> Result<(V, V)> {
        let lang = subtitles::choose(m, string(&r["language"]));
        if m["extractor"] == "ocw.mit.edu" && crate::ocw::matches(string(&r["url"])) {
            return crate::ocw::captions(self, string(&r["url"]), dir, lang).await;
        }
        // A retry may reuse this operation, but not captions from an older attempt.
        for entry in fs::read_dir(dir)? {
            let file = entry?;
            if file.file_type()?.is_file()
                && file
                    .path()
                    .extension()
                    .and_then(|s| s.to_str())
                    .is_some_and(|s| matches!(s.to_lowercase().as_str(), "srt" | "vtt"))
            {
                fs::remove_file(file.path())?
            }
        }
        let template = dir.join("%(id)s.%(ext)s");
        let actual = self.call(Action::Subs, r, &template, lang);
        #[cfg(feature = "test-runner")]
        if let Some(f) = crate::fake::runner() {
            if let Some(result) = f.subtitle(self, dir, m, lang).await? {
                return Ok(result);
            }
        } else {
            actual.await?;
        }
        #[cfg(not(feature = "test-runner"))]
        actual.await?;
        if let Some(path) = newest(dir, "", &["srt", "vtt"]) {
            let stem = path.file_stem().unwrap().to_string_lossy();
            let tag = if stem == string(&m["id"]) {
                None
            } else {
                stem.rsplit_once('.')
                    .and_then(|(_, s)| subtitles::language(s))
            };
            let lines = subtitles::parse(
                &String::from_utf8_lossy(&fs::read(&path)?),
                &path.extension().unwrap().to_string_lossy(),
            )
            .map_err(|e| bad(&e))?;
            return Ok((lines, json!(tag)));
        }
        tokio::select! {
        _=self.token.cancelled()=>Err(bad("Operation was cancelled")),
        out=hls(m,dir,lang)=>out.ok_or_else(||bad("yt-dlp did not produce a subtitle file"))
        }
    }
}
fn newest(dir: &Path, prefix: &str, extensions: &[&str]) -> Option<PathBuf> {
    fs::read_dir(dir)
        .ok()?
        .flatten()
        .map(|e| e.path())
        .filter(|p| {
            let ext = p
                .extension()
                .unwrap_or_default()
                .to_string_lossy()
                .to_ascii_lowercase();
            p.is_file()
                && !p.is_symlink()
                && p.file_name().unwrap().to_string_lossy().starts_with(prefix)
                && !matches!(ext.as_str(), "part" | "ytdl")
                && (extensions.is_empty() || extensions.contains(&ext.as_str()))
        })
        .max_by_key(|p| p.metadata().and_then(|f| f.modified()).ok())
}
fn http(v: &V) -> bool {
    let s = string(v);
    s.starts_with("http://") || s.starts_with("https://")
}
fn codec(v: &V) -> bool {
    !matches!(string(v), "" | "none")
}
fn metadata(p: &V, url: &str) -> Result<V> {
    let formats = p["formats"].as_array().into_iter().flatten();
    let stream = if http(&p["url"])
        && !p["requested_formats"].is_array()
        && !(codec(&p["vcodec"]) && p["acodec"] == "none")
    {
        Some(&p["url"])
    } else {
        formats
            .clone()
            .rev()
            .find(|f| http(&f["url"]) && codec(&f["vcodec"]) && codec(&f["acodec"]))
            .map(|f| &f["url"])
    };
    let manifest = formats
        .chain([p])
        .map(|f| &f["manifest_url"])
        .find(|u| http(u));
    let keys = |k: &str| {
        let mut list: Vec<_> = p[k]
            .as_object()
            .into_iter()
            .flat_map(|v| v.keys())
            .collect();
        list.sort();
        list
    };
    let get = |k: &str, default: &str| match &p[k] {
        V::Null => default.to_string(),
        V::String(s) if s.is_empty() => default.to_string(),
        V::String(s) => s.clone(),
        x => x.to_string(),
    };
    let mut m = json!({"id":get("id","unknown"),"title":get("title","Untitled"),"duration":p["duration"],"extractor":get("extractor","unknown"),"webpage_url":get("webpage_url",url),"stream_url":stream,"hls_manifest_url":manifest,"language":if string(&p["language"]).is_empty(){&p["original_language"]}else{&p["language"]},"subtitles":keys("subtitles"),"automatic_captions":keys("automatic_captions"),"playlist_index":get("playlist_index","").parse::<i64>().ok()});
    for k in [
        "uploader",
        "channel",
        "creator",
        "description",
        "playlist_title",
    ] {
        let value = get(
            k,
            if k == "playlist_title" {
                string(&p["playlist"])
            } else {
                ""
            },
        );
        if !value.trim().is_empty() {
            m[k] = json!(value.trim())
        }
    }
    Models::default().validate("VideoMetadata", &m)
}
fn track(manifest: &str, url: &reqwest::Url, lang: &str) -> Option<(reqwest::Url, Option<String>)> {
    let re = Regex::new(r#"([A-Z0-9-]+)=("[^"]*"|[^,]*)"#).unwrap();
    let base = lang.split([',', '-']).next()?.to_lowercase();
    let mut first = None;
    for line in manifest.lines().filter(|s| s.starts_with("#EXT-X-MEDIA:")) {
        let attrs: std::collections::HashMap<_, _> = re
            .captures_iter(line)
            .map(|m| {
                (
                    m.get(1).unwrap().as_str(),
                    m.get(2).unwrap().as_str().trim().trim_matches('"'),
                )
            })
            .collect();
        if attrs.get("TYPE") != Some(&"SUBTITLES") {
            continue;
        }
        let Some(uri) = attrs.get("URI").and_then(|v| url.join(v).ok()) else {
            continue;
        };
        let tag = attrs.get("LANGUAGE");
        let name = tag.or_else(|| attrs.get("NAME")).copied().unwrap_or("");
        let pair = (uri, tag.and_then(|s| subtitles::language(s)));
        if !matches!(base.as_str(), "auto" | "" | "*")
            && name.split('-').next()?.eq_ignore_ascii_case(&base)
        {
            return Some(pair);
        }
        first.get_or_insert(pair);
    }
    first
}
async fn hls(m: &V, dir: &Path, lang: &str) -> Option<(V, V)> {
    let url = m["hls_manifest_url"]
        .as_str()
        .or_else(|| m["stream_url"].as_str())?;
    if !url.contains(".m3u8") {
        return None;
    }
    let client = reqwest::Client::builder()
        .user_agent("CourseNavigator/0.1 yt-dlp-fallback")
        .timeout(Duration::from_secs(15))
        .build()
        .ok()?;
    let get = async |url: reqwest::Url| {
        client
            .get(url)
            .send()
            .await
            .ok()?
            .error_for_status()
            .ok()?
            .text()
            .await
            .ok()
    };
    let url = reqwest::Url::parse(url).ok()?;
    let (uri, tag) = track(&get(url.clone()).await?, &url, lang)?;
    let mut text = get(uri.clone()).await?;
    if !text.trim_start().starts_with("WEBVTT") {
        let mut parts = vec![];
        for line in text
            .lines()
            .map(str::trim)
            .filter(|s| !s.is_empty() && !s.starts_with('#'))
        {
            parts.push(get(uri.join(line).ok()?).await?)
        }
        text = parts.join("\n\n")
    }
    let parsed = subtitles::parse(&text, "vtt").ok()?;
    if parsed == json!([]) {
        return None;
    }
    let id = Regex::new("[^a-zA-Z0-9_.-]+")
        .unwrap()
        .replace_all(string(&m["id"]), "_");
    fs::write(
        dir.join(format!(
            "{}.{}.hls.vtt",
            id.trim_matches('_'),
            tag.as_deref().unwrap_or("und")
        )),
        text,
    )
    .ok()?;
    Some((parsed, json!(tag)))
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn formats() {
        let r = json!({"url":"--option","mode":"normal"});
        for action in [
            Action::Info,
            Action::Subs,
            Action::Video,
            Action::Audio,
            Action::Online,
        ] {
            let args = action.args(&r, "path", "en").unwrap();
            assert!(args.ends_with(&["--".into(), "--option".into()]));
            assert!(args.contains(&"--no-playlist".into()))
        }
        assert_eq!(percent(" [download] 42.6%"), Some(42));
        assert_eq!(percent("ETA"), None);
    }
    #[test]
    fn missing_subtitle_directory() {
        let d = tempfile::tempdir().unwrap();
        assert!(newest(&d.path().join("gone"), "", &["vtt"]).is_none());
    }
    #[test]
    fn split() {
        let m=metadata(&json!({"url":"https://v","vcodec":"av1","acodec":"none","subtitles":{"danmaku":[],"ai-zh":[]}}),"https://test").unwrap();
        assert_eq!(m["stream_url"], V::Null);
        assert_eq!(m["subtitles"], json!(["ai-zh", "danmaku"]));
        let m=metadata(&json!({"url":"https://v","requested_formats":[],"formats":[{"url":"https://mux","acodec":"a","vcodec":"v"}]}),"https://test").unwrap();
        assert_eq!(m["stream_url"], "https://mux");
    }
    #[test]
    fn playlist() {
        let (url, lang) = track(
            "#EXT-X-MEDIA:TYPE=SUBTITLES,LANGUAGE=\"en\",URI=\"../en.m3u8\"",
            &"https://test/hls/m.m3u8".parse().unwrap(),
            "en-US",
        )
        .unwrap();
        assert_eq!(url.as_str(), "https://test/en.m3u8");
        assert_eq!(lang.unwrap(), "en")
    }
}
