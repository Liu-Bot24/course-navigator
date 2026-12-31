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

mod caption;
pub(crate) enum Caption {
    Track(caption::Caption),
    #[cfg(desktop_panel)]
    Panel(V, V),
}

pub(crate) enum Extractor {
    Local(Pin),
    #[cfg(feature = "nas")]
    Desktop(crate::acquire::hub::Ticket),
}
pub struct Run {
    pub token: CancellationToken,
    pub environment: navigator_core::settings::Environment,
    pub job: Option<Context>,
    pub desktop_progress: Option<std::sync::Arc<std::sync::atomic::AtomicU8>>,
    pub(crate) pin: Option<Extractor>,
    pub data: PathBuf,
}
impl Run {
    pub fn progress(&self, phase: &str, n: u8, msg: &str) {
        if let Some(p) = &self.desktop_progress {
            p.store(n, std::sync::atomic::Ordering::Relaxed)
        }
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
    Preview,
    Subs,
    Video,
    Audio,
    Online,
}
impl Action {
    fn args(self, r: &V, path: &str, lang: &str, runtime: &str) -> Result<Vec<String>> {
        let runtime = auth::runtime(runtime)?;
        let mut args: Vec<String> = match self {
            Self::Info | Self::Preview => vec![
                "--skip-download",
                "--dump-json",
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
        if matches!(self, Self::Info | Self::Subs | Self::Preview)
            && r["subtitle_source"] == "subtitles"
            && matches!(string(&r["language"]), "" | "auto")
            && reqwest::Url::parse(string(&r["url"]))
                .ok()
                .and_then(|u| crate::sources::youtube_id(&u))
                .is_some()
        {
            args.extend([
                "--extractor-args".into(),
                "youtube:skip=translated_subs".into(),
            ]);
        }
        if matches!(self, Self::Info | Self::Preview) {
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
            Self::Info | Self::Preview => "yt-dlp metadata extraction failed",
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
        let snapshot = (r["_on_desktop"] != true)
            .then(|| auth::snapshot(r))
            .flatten();
        #[cfg(windows)]
        let r = snapshot.as_ref().map_or(r, |(_, request)| request);
        let mut args = action.args(
            r,
            template,
            lang,
            &self
                .environment
                .var("COURSE_NAVIGATOR_JS_RUNTIME")
                .unwrap_or_default(),
        )?;
        if r["_on_desktop"] == true {
            args.splice(0..0, ["--ignore-config".into(), "--no-cache-dir".into()]);
        }
        let Some(Extractor::Local(pin)) = &self.pin else {
            return Err(bad("本次操作未启用本地提取器。"));
        };
        let timeout = if matches!(action, Action::Info | Action::Preview | Action::Subs) {
            180
        } else {
            0
        };
        let mut out = processes::run(
            &self.environment,
            &pin.path,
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
        // --ignore-no-formats-error can report success with just a title. Keep
        // that for previews, but don't retry a rate limit with other profiles
        // or mistake a blocked download for a video without captions.
        let limited = auth::rate_limited(&out.stderr);
        if limited || auth::login(&out.stderr) {
            let blocked = !out.success
                || match action {
                    Action::Info => !has_media(&out.stdout),
                    Action::Subs => Path::new(template)
                        .parent()
                        .is_none_or(|dir| newest(dir, "", &["srt", "vtt"]).is_none()),
                    _ => false,
                };
            if blocked && limited {
                return Err(bad(auth::LIMITED));
            }
            // Keep the selected mode's existing error handling, including the
            // desktop relay's redaction. A title alone is a valid preview.
            if blocked {
                out.success = false;
            }
        }
        Ok(out)
    }
    async fn call(
        &self,
        action: Action,
        req: &V,
        template: &Path,
        lang: &str,
    ) -> Result<(String, V)> {
        self.check()?;
        let path = template.to_string_lossy();
        // A desktop acquisition is transient. Never export cookies, try other
        // profiles or consult the library's persistent cookie cache.
        if req["_on_desktop"] == true {
            let result = self.attempt(action, req, &path, lang).await?;
            if result.success {
                return Ok((result.stdout, req.clone()));
            }
            return Err(bad(if result.stderr.is_empty() {
                action.error()
            } else {
                &result.stderr
            }));
        }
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
                            return Ok((out.stdout, profile));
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
                                return Ok((out.stdout, r));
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
            return Ok((result.stdout, active));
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
        self.metadata_for(r, false).await.map(|(m, _)| m)
    }
    #[cfg(desktop_panel)]
    pub(crate) async fn panel_metadata(
        &self,
        r: &V,
        preview: bool,
    ) -> Option<(V, Option<Caption>)> {
        let target = crate::desktop_transcript::target(r)?;
        let page = tokio::select! {
            _=self.token.cancelled()=>return None,
            page=crate::desktop_transcript::read(&target)=>page?,
        };
        Self::panel_result(r, page, preview)
    }
    #[cfg(desktop_panel)]
    pub(crate) fn panel_result(
        r: &V,
        page: crate::desktop_transcript::Transcript,
        preview: bool,
    ) -> Option<(V, Option<Caption>)> {
        let id = crate::desktop_transcript::target(r)?.id;
        let url = format!("https://www.youtube.com/watch?v={id}");
        let meta = metadata(
            &json!({"id":id,"extractor":"youtube","title":page.title,
            "duration":page.duration,"language":page.language}),
            &url,
        )
        .ok()?;
        Some((
            meta,
            (!preview).then(|| Caption::Panel(page.lines, json!(page.language))),
        ))
    }
    #[cfg(desktop_panel)]
    pub(crate) async fn wait_panel(
        &self,
        r: &V,
        phase: crate::acquire::Phase,
        limited: bool,
    ) -> std::result::Result<Option<crate::desktop_transcript::Transcript>, &'static str> {
        use crate::{
            acquire::{PANEL_HINT, PANEL_PERMISSION},
            desktop_transcript as panel,
        };
        let (Some(target), Some(progress)) = (panel::target(r), phase.panel_progress()) else {
            return Ok(None);
        };
        // Cargo tests run without contacting real applications. Exercising
        // the OS reader itself requires an explicit desktop integration run.
        if cfg!(test) || self.token.is_cancelled() {
            return Ok(None);
        }
        if !panel::permitted(&target, true) {
            #[cfg(target_os = "macos")]
            if !panel::can_scope() {
                return Err("panel_unsupported");
            }
            self.progress("browser_permission", progress - 1, PANEL_PERMISSION);
            // Granting access can involve opening Settings. Give the video
            // its full 60 seconds after that, and stay cancellable throughout.
            tokio::select! {
                biased;
                _=self.token.cancelled()=>return Ok(None),
                _=tokio::time::sleep(Duration::from_secs(120))=>return Err("panel_permission"),
                _=async {
                    loop {
                        tokio::time::sleep(Duration::from_secs(2)).await;
                        if panel::permitted(&target, false) {break;}
                    }
                }=>{},
            }
        }
        // The WebUI and video can share a window. Only an explicit, running
        // extraction may wait for the user to select the video. Never switch
        // tabs or continue polling after the job has finished.
        tokio::select! {
            biased;
            _=self.token.cancelled()=>Ok(None),
            _=tokio::time::sleep(Duration::from_secs(60))=>Err(
                if !panel::permitted(&target, false) { "panel_permission" }
                else if limited { "panel_limited" } else { "panel_unavailable" }
            ),
            page=async {
                self.progress("browser_transcript", progress, PANEL_HINT);
                loop {
                    if let Some(page)=panel::read(&target).await {break page;}
                    tokio::time::sleep(Duration::from_millis(1200)).await;
                }
            }=>Ok(Some(page)),
        }
    }
    #[cfg(desktop_panel)]
    async fn local_panel(
        &self,
        request: &V,
        phase: crate::acquire::Phase,
        error: &navigator_core::Error,
    ) -> Result<Option<crate::desktop_transcript::Transcript>> {
        let message = string(&error.1);
        if self.job.is_none() || !crate::desktop_transcript::access_problem(message) {
            return Ok(None);
        }
        self.wait_panel(request, phase, auth::rate_limited(message))
            .await
            .map_err(|code| bad(crate::acquire::panel_problem(code).unwrap_or(message)))
    }
    pub(crate) async fn metadata_for(&self, r: &V, preview: bool) -> Result<(V, Option<Caption>)> {
        #[cfg(feature = "nas")]
        if let Some(Extractor::Desktop(ticket)) = &self.pin {
            return ticket.metadata(self).await.map(|m| (m, None));
        }
        #[cfg(desktop_panel)]
        if !(preview && r["_on_desktop"] == true) {
            if let Some(result) = self.panel_metadata(r, preview).await {
                self.check()?;
                return Ok(result);
            }
        }
        let action = if preview {
            Action::Preview
        } else {
            Action::Info
        };
        let result = self.call(action, r, Path::new(""), "").await;
        #[cfg(desktop_panel)]
        if let (false, Err(error)) = (preview, &result) {
            if let Some(page) = self
                .local_panel(r, crate::acquire::Phase::Info, error)
                .await?
            {
                if let Some(value) = Self::panel_result(r, page, false) {
                    return Ok(value);
                }
            }
            self.check()?;
        }
        let (raw, active) = result?;
        let v: V = serde_json::from_str(&raw).map_err(|_| bad("yt-dlp returned invalid JSON"))?;
        let metadata = metadata(&v, string(&r["url"]))?;
        let track = if preview {
            None
        } else {
            caption::Caption::select(&v, &metadata, active).map(Caption::Track)
        };
        Ok((metadata, track))
    }
    pub async fn video(&self, r: &V, dir: &Path, id: &str) -> Result<PathBuf> {
        self.progress("download", 1, "正在准备缓存视频");
        #[cfg(feature = "nas")]
        if let Some(Extractor::Desktop(ticket)) = &self.pin {
            return ticket
                .file(self, crate::acquire::Phase::Video, dir, id)
                .await;
        }
        self.call(Action::Video, r, &dir.join(format!("{id}.%(ext)s")), "")
            .await?;
        self.progress("download", 98, "正在整理缓存文件");
        newest(dir, &format!("{id}."), &[])
            .ok_or_else(|| bad("yt-dlp did not produce a video file"))
    }
    pub async fn audio(&self, r: &V, dir: &Path, id: &str, online: bool) -> Result<PathBuf> {
        #[cfg(feature = "nas")]
        if let Some(Extractor::Desktop(ticket)) = &self.pin {
            use crate::acquire::Phase;
            return ticket
                .file(
                    self,
                    if online { Phase::Online } else { Phase::Audio },
                    dir,
                    id,
                )
                .await;
        }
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
    pub async fn subtitles(
        &self,
        r: &V,
        m: &V,
        dir: &Path,
        track: Option<&Caption>,
    ) -> Result<(V, V)> {
        #[cfg(feature = "nas")]
        if let Some(Extractor::Desktop(ticket)) = &self.pin {
            return ticket.subtitles(self).await;
        }
        let result = self.site_subtitles(r, m, dir, track).await;
        #[cfg(desktop_panel)]
        if let Err(error) = &result {
            if let Some(page) = self
                .local_panel(r, crate::acquire::Phase::Subs, error)
                .await?
            {
                return Ok((page.lines, json!(page.language)));
            }
            self.check()?;
        }
        result
    }
    async fn site_subtitles(
        &self,
        r: &V,
        m: &V,
        dir: &Path,
        track: Option<&Caption>,
    ) -> Result<(V, V)> {
        match track {
            #[cfg(desktop_panel)]
            Some(Caption::Panel(lines, language)) => {
                self.check()?;
                return Ok((lines.clone(), language.clone()));
            }
            Some(Caption::Track(track)) => {
                if let Some(done) = track.fetch(self, dir).await? {
                    return Ok(done);
                }
            }
            None => {}
        }
        let lang = subtitles::choose(m, string(&r["language"]));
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
        self.call(Action::Subs, r, &template, lang).await?;
        if let Some(path) = newest(dir, "", &["srt", "vtt"]) {
            let stem = path.file_stem().unwrap().to_string_lossy();
            let tag = if stem == string(&m["id"]) {
                None
            } else {
                stem.rsplit_once('.')
                    .and_then(|(_, s)| caption::source_language(m, s))
            };
            let lines = subtitles::parse(
                &String::from_utf8_lossy(&fs::read(&path)?),
                &path.extension().unwrap().to_string_lossy(),
            )
            .map_err(|e| bad(&e))?;
            if lines.as_array().is_some_and(Vec::is_empty) {
                return Err(bad("yt-dlp did not produce a subtitle file"));
            }
            return Ok((lines, json!(tag)));
        }
        tokio::select! {
        _=self.token.cancelled()=>Err(bad("Operation was cancelled")),
        out=hls(&self.environment,m,dir,lang)=>out.ok_or_else(||bad("yt-dlp did not produce a subtitle file"))
        }
    }
}
fn has_media(raw: &str) -> bool {
    let Ok(v) = serde_json::from_str::<V>(raw) else {
        return false;
    };
    ["subtitles", "automatic_captions"].iter().any(|key| {
        v[key].as_object().is_some_and(|tracks| {
            tracks.iter().any(|(name, rows)| {
                subtitles::is_caption_track(name)
                    && rows.as_array().is_some_and(|rows| !rows.is_empty())
            })
        })
    }) || v["formats"]
        .as_array()
        .into_iter()
        .flatten()
        .chain([&v])
        .any(|f| {
            (http(&f["url"]) || http(&f["manifest_url"]))
                && (codec(&f["vcodec"]) || codec(&f["acodec"]))
        })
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
async fn hls(
    environment: &navigator_core::settings::Environment,
    m: &V,
    dir: &Path,
    lang: &str,
) -> Option<(V, V)> {
    let url = m["hls_manifest_url"]
        .as_str()
        .or_else(|| m["stream_url"].as_str())?;
    if !url.contains(".m3u8") {
        return None;
    }
    let client = crate::network::client(environment)
        .ok()?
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
    fn original_youtube_subtitles_only_ask_for_source_tracks() {
        let mut req = json!({"url":"https://youtu.be/VideoTest01","mode":"normal","language":"auto","subtitle_source":"subtitles"});
        let has_option =
            |args: Vec<String>| args.iter().any(|s| s == "youtube:skip=translated_subs");
        assert!(has_option(Action::Info.args(&req, "", "", "").unwrap()));
        assert!(has_option(Action::Subs.args(&req, "p", "en", "").unwrap()));
        assert!(!has_option(Action::Video.args(&req, "p", "", "").unwrap()));
        req["language"] = json!("es");
        assert!(!has_option(Action::Info.args(&req, "", "", "").unwrap()));
        req["language"] = json!("auto");
        req["url"] = json!("https://example.test/watch?v=VideoTest01");
        assert!(!has_option(Action::Info.args(&req, "", "", "").unwrap()));
    }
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
            let args = action.args(&r, "path", "en", "").unwrap();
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
