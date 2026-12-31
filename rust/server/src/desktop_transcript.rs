//! Read an already expanded YouTube transcript as part of an explicit desktop
//! browser subtitle request. The page stays under user control. A failed read
//! leaves the normal extractor available.
use navigator_core::string;
use regex::Regex;
use serde_json::{json, Value};
use std::sync::LazyLock;

#[cfg(target_os = "macos")]
mod mac;
#[cfg(target_os = "macos")]
pub(crate) use mac::can_scope;
#[cfg(windows)]
mod win;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
enum Browser {
    Chrome,
    Chromium,
    Edge,
    Firefox,
    Brave,
    Opera,
    Vivaldi,
    #[cfg(target_os = "macos")]
    Safari,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Target {
    pub id: String,
    browser: Browser,
}

pub(crate) struct Transcript {
    pub title: String,
    pub duration: f64,
    pub lines: Value,
    pub language: Option<String>,
}

pub(crate) fn target(req: &Value) -> Option<Target> {
    if req["_read_panel"] != true
        || req["mode"] != "browser"
        || req["subtitle_source"] != "subtitles"
        || !matches!(string(&req["language"]), "" | "auto")
        || !string(&req["cookies_path"]).is_empty()
    {
        return None;
    }
    // A browser-qualified profile cannot be identified from a visible page.
    // Never expand it to all profiles, or use another browser as a fallback.
    let browser = match string(&req["browser"]).trim() {
        "chrome" => Browser::Chrome,
        "chromium" => Browser::Chromium,
        "edge" => Browser::Edge,
        "firefox" => Browser::Firefox,
        "brave" => Browser::Brave,
        "opera" => Browser::Opera,
        "vivaldi" => Browser::Vivaldi,
        #[cfg(target_os = "macos")]
        "safari" => Browser::Safari,
        _ => return None,
    };
    let id = crate::sources::youtube_id(&reqwest::Url::parse(string(&req["url"])).ok()?)?;
    Some(Target { id, browser })
}

pub(crate) fn same_page(url: &str, id: &str) -> bool {
    reqwest::Url::parse(url).is_ok_and(|u| {
        u.scheme() == "https"
            && matches!(u.host_str(), Some("www.youtube.com" | "youtube.com"))
            && u.path() == "/watch"
            && crate::sources::youtube_id(&u).as_deref() == Some(id)
    })
}

pub(crate) fn access_problem(message: &str) -> bool {
    use crate::auth;
    auth::denied(message)
        || auth::rate_limited(message)
        || auth::login(message)
        || message.starts_with("无法读取浏览器 Cookie。")
        || message.starts_with("YouTube 要求登录验证。")
        || message.to_ascii_lowercase().contains("http error 403")
}

#[cfg(desktop_panel)]
pub(crate) fn permitted(target: &Target, prompt: bool) -> bool {
    #[cfg(target_os = "macos")]
    return !cfg!(test) && mac::permitted(target.browser, prompt);
    #[cfg(windows)]
    {
        let _ = (target, prompt);
        true
    }
}

#[cfg(desktop_panel)]
pub(crate) async fn read(target: &Target) -> Option<Transcript> {
    use tokio::{
        sync::Semaphore,
        time::{timeout, Duration},
    };
    // Bound even a non-responsive third-party accessibility provider to one
    // outstanding worker. Never hold a library lock or block the UI thread.
    static READER: Semaphore = Semaphore::const_new(1);
    if cfg!(test) || !permitted(target, false) {
        return None;
    }
    let permit = READER.try_acquire().ok()?;
    let target = target.clone();
    timeout(
        Duration::from_secs(9),
        tokio::task::spawn_blocking(move || {
            let _permit = permit;
            #[cfg(windows)]
            return win::read(&target);
            #[cfg(target_os = "macos")]
            return mac::read(&target);
        }),
    )
    .await
    .ok()?
    .ok()?
}

// Newer players expose both clocks as Text children of a single button.
// A lone clock may be elapsed time. Never use it as the total duration.
fn player_duration(text: &str) -> Option<f64> {
    let mut times = text
        .split(|c: char| c.is_whitespace() || c == '/')
        .filter(|s| s.contains(':'))
        .map(clock);
    let current = times.next()??;
    let end = times.next()??;
    (times.next().is_none() && end > 0 && current <= end).then(|| f64::from(end))
}

fn clock(label: &str) -> Option<u32> {
    let label = label.trim();
    if label.contains(':') {
        let parts = label
            .split(':')
            .map(|s| s.parse::<u32>().ok())
            .collect::<Option<Vec<_>>>()?;
        let (h, m, s) = match parts.as_slice() {
            [m, s] => (0, *m, *s),
            [h, m, s] if *m < 60 => (*h, *m, *s),
            _ => return None,
        };
        return (s < 60 && h < 1000 && m < 60000).then(|| h * 3600 + m * 60 + s);
    }
    // YouTube exposes the timestamp as a localized accessible label, e.g.
    // "1分钟12秒钟" when Chrome is in Chinese, even for an English transcript.
    static LABEL: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(
            r"(?ix)^(?:([0-9]{1,3})\s*(?:hours?|小时|小時|時間|시간|h)[\s,，、]*)?
        (?:([0-9]{1,4})\s*(?:minutes?|分钟|分鐘|分|분|min)[\s,，、]*)?
        (?:and\s+)?(?:([0-9]{1,2})\s*(?:seconds?|秒钟|秒鐘|秒|초|s))?$",
        )
        .unwrap()
    });
    let v = LABEL.captures(label)?;
    let n = |i| {
        v.get(i)
            .and_then(|s| s.as_str().parse::<u32>().ok())
            .unwrap_or(0)
    };
    if (1..=3).all(|i| v.get(i).is_none()) || n(3) >= 60 || (v.get(1).is_some() && n(2) >= 60) {
        return None;
    }
    Some(n(1) * 3600 + n(2) * 60 + n(3))
}

impl Transcript {
    fn from_rows(
        title: String,
        duration: f64,
        language: Option<String>,
        rows: Vec<(String, String)>,
    ) -> Option<Self> {
        if title.trim().is_empty()
            || title.len() > 2048
            || rows.is_empty()
            || rows.len() > 30000
            || !duration.is_finite()
            || duration <= 0.0
            || duration > 86400.0
        {
            return None;
        }
        let mut lines: Vec<Value> = Vec::with_capacity(rows.len());
        let mut total = 0;
        let mut last = 0.0;
        for (label, text) in rows {
            let start = f64::from(clock(&label)?);
            let text = text.trim();
            total += text.len();
            if text.is_empty()
                || text.len() > 16384
                || total > 8 * 1024 * 1024
                || start < last
                || start >= duration
            {
                return None;
            }
            if let Some(prev) = lines.last_mut() {
                if start == last {
                    // Separate segments can share the displayed whole second.
                    let joined = format!("{} {}", string(&prev["text"]), text);
                    if joined.len() > 16384 {
                        return None;
                    }
                    prev["text"] = json!(joined);
                    continue;
                }
                prev["end"] = json!(start);
            }
            lines.push(json!({"start":start,"end":duration,"text":text}));
            last = start;
        }
        // A filtered or still loading panel is not a successful download.
        let margin = (duration * 0.05).clamp(25.0, 90.0);
        if lines[0]["start"].as_f64()? > margin
            || duration - last > margin
            || (duration > 60.0 && lines.len() < 3)
        {
            return None;
        }
        Some(Self {
            title,
            duration,
            lines: Value::Array(lines),
            language,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn only_selected_desktop_browser_and_video() {
        let r = json!({"_read_panel":true,"mode":"browser","browser":"chrome","subtitle_source":"subtitles","url":"https://youtu.be/TestMedia01"});
        for (name, expected) in [
            ("chrome", Browser::Chrome),
            ("chromium", Browser::Chromium),
            ("edge", Browser::Edge),
            ("firefox", Browser::Firefox),
            ("brave", Browser::Brave),
            ("opera", Browser::Opera),
            ("vivaldi", Browser::Vivaldi),
            #[cfg(target_os = "macos")]
            ("safari", Browser::Safari),
        ] {
            let mut request = r.clone();
            request["browser"] = json!(name);
            let selection = target(&request).unwrap();
            assert_eq!(selection.id, "TestMedia01");
            assert_eq!(selection.browser, expected);
        }
        for (k, x) in [
            ("mode", "normal"),
            ("mode", "cookies"),
            ("browser", "chrome:Default"),
            ("browser", "firefox:/private"),
            ("browser", "unknown"),
            ("browser", ""),
            #[cfg(not(target_os = "macos"))]
            ("browser", "safari"),
            ("subtitle_source", "online_asr"),
            ("subtitle_source", "asr"),
            ("language", "de"),
            ("cookies_path", "file.txt"),
            ("_read_panel", "true"),
            ("url", "https://youtube.com.invalid/watch?v=TestMedia01"),
        ] {
            let mut r = r.clone();
            r[k] = json!(x);
            assert_eq!(target(&r), None)
        }
        assert!(same_page(
            "https://www.youtube.com/watch?t=90&v=TestMedia01",
            "TestMedia01"
        ));
        for url in [
            "https://www.youtube.com/watch?v=TestMedia02",
            "https://www.youtube.com/watch?v=TestMedia01&v=TestMedia02",
            "https://youtube.com.example/watch?v=TestMedia01",
            "http://www.youtube.com/watch?v=TestMedia01",
            "https://www.youtube.com:8443/watch?v=TestMedia01",
        ] {
            assert!(!same_page(url, "TestMedia01"));
        }
    }
    #[test]
    fn total_duration_requires_both_clocks() {
        assert_eq!(player_duration("0:01 / 17:31"), Some(1051.));
        assert_eq!(player_duration("1:02:03/2:00:00"), Some(7200.));
        for value in [
            "0:01",
            "0:13 / 0:12",
            "0:11 / 0:70",
            "LIVE",
            "1:20 2:21 3:34",
        ] {
            assert!(player_duration(value).is_none());
        }
    }
    #[test]
    fn wait_only_on_access_errors() {
        for msg in [
            "HTTP Error 429: Too Many Requests",
            "YouTube 要求登录验证。",
            "无法读取浏览器 Cookie。",
            "Could not copy cookie database",
            "HTTP Error 403: Forbidden",
        ] {
            assert!(access_problem(msg));
        }
        for msg in [
            "video id x429abc",
            "yt-dlp did not produce a subtitle file",
            "No space left on device",
            "Operation was cancelled",
        ] {
            assert!(!access_problem(msg));
        }
    }
    #[test]
    fn localized_times() {
        for (label, seconds) in [
            ("1秒钟", 1),
            ("17分钟14秒钟", 1034),
            ("1小時2分鐘3秒鐘", 3723),
            ("0 seconds", 0),
            ("1 hour, 2 minutes, and 3 seconds", 3723),
            ("12 minutes", 720),
            ("17:31", 1051),
            ("1:20:05", 4805),
        ] {
            assert_eq!(clock(label), Some(seconds), "{label}");
        }
        for label in [
            "",
            "12",
            "1:60",
            "1:23 comment",
            "1 minute 60 seconds",
            "and ",
            "1 hour 64 minutes",
        ] {
            assert_eq!(clock(label), None)
        }
    }
    #[test]
    fn preserve_complete_transcript_reject_partial_or_unsorted() {
        let read = |rows: &[(&str, &str)]| {
            Transcript::from_rows(
                "Example".into(),
                100.0,
                None,
                rows.iter()
                    .map(|(t, x)| (t.to_string(), x.to_string()))
                    .collect(),
            )
        };
        let all = [
            ("1秒钟", "[music]"),
            ("0:11", "first"),
            ("0:11", "second"),
            ("1:28", "end"),
        ];
        let t = read(&all).unwrap();
        assert_eq!(t.lines[0]["end"], 11.0);
        assert_eq!(t.lines[1]["text"], "first second");
        assert_eq!(t.lines[2]["end"], 100.0);
        for row in [
            ("0:00", "order"),
            ("1:41", "outside"),
            ("1:20", " "),
            ("0:26", "truncated"),
            ("today", "bad"),
        ] {
            let mut r = all;
            r[3] = row;
            assert!(read(&r).is_none());
        }
    }
}
