//! Only the selected browser receives accessibility requests. Neither the
//! user-supplied URL nor a bundle identifier from the network is passed to AX.
use super::{clock, player_duration, same_page, Browser, Target, Transcript};
use serde::Deserialize;
use std::ffi::{c_char, CStr, CString};

impl Browser {
    fn bundle(self) -> &'static CStr {
        match self {
            Self::Chrome => c"com.google.Chrome",
            Self::Chromium => c"org.chromium.Chromium",
            Self::Edge => c"com.microsoft.edgemac",
            Self::Firefox => c"org.mozilla.firefox",
            Self::Brave => c"com.brave.Browser",
            Self::Opera => c"com.operasoftware.Opera",
            Self::Vivaldi => c"com.vivaldi.Vivaldi",
            Self::Safari => c"com.apple.Safari",
        }
    }
}

unsafe extern "C" {
    fn cn_panel_can_scope() -> bool;
    fn cn_panel_authorized(bundle: *const c_char, prompt: bool) -> bool;
    fn cn_panel_read(bundle: *const c_char, id: *const c_char) -> *mut c_char;
    fn cn_panel_free(data: *mut c_char);
}

pub(crate) fn can_scope() -> bool {
    // SAFETY: only checks whether the system exports the targeting key.
    unsafe { cn_panel_can_scope() }
}

pub(super) fn permitted(browser: Browser, prompt: bool) -> bool {
    use std::{
        collections::HashSet,
        sync::{LazyLock, Mutex},
    };
    // A denied prompt must not recur on every polling tick or request.
    // Permission itself is live, including changes in System Settings.
    static ASKED: LazyLock<Mutex<HashSet<Browser>>> = LazyLock::new(Default::default);
    let bundle = browser.bundle().as_ptr();
    // SAFETY: bundle points to a static, NUL-terminated allowlisted identifier.
    unsafe {
        if cn_panel_authorized(bundle, false) {
            return true;
        }
        if prompt && ASKED.lock().is_ok_and(|mut seen| seen.insert(browser)) {
            return cn_panel_authorized(bundle, true);
        }
    }
    false
}

#[derive(Deserialize)]
struct Page {
    url: String,
    title: String,
    clocks: Vec<String>,
    durations: Vec<String>,
    rows: Vec<(String, String)>,
    markers: Vec<String>,
}

fn duration_label(label: &str) -> Option<f64> {
    if let Some((elapsed, total)) = label.split_once('/') {
        let end = clock(total)?;
        return (end > 0 && clock(elapsed)? <= end).then(|| f64::from(end));
    }
    player_duration(label)
}

// A flat AX button contains either a localized chapter heading or a time
// followed by the entire caption. Do not accept an unparseable cue as a gap.
fn flat_rows(markers: &[String]) -> Option<Vec<(String, String)>> {
    use std::sync::LazyLock;
    static HEADING: LazyLock<regex::Regex> = LazyLock::new(|| {
        regex::Regex::new(
            r"(?i)^(?:第\s*[0-9]+\s*[章节節]|(?:章节|章節|chapter)\s*[0-9]+)(?:\s|[:：]|$)",
        )
        .unwrap()
    });
    let mut rows = Vec::with_capacity(markers.len());
    for label in markers {
        let label = label.trim();
        if HEADING.is_match(label) {
            continue;
        }
        let end = label
            .match_indices(char::is_whitespace)
            .take_while(|(i, _)| *i <= 128)
            .filter_map(|(i, _)| clock(&label[..i]).map(|_| i))
            .last()?;
        rows.push((
            label[..end].to_owned(),
            label[end..].trim_start().to_owned(),
        ));
    }
    (!rows.is_empty()).then_some(rows)
}

impl Page {
    fn transcript(self, id: &str) -> Option<Transcript> {
        if !same_page(&self.url, id) {
            return None;
        }
        let title = self.title.strip_suffix(" - YouTube")?.trim();
        let title = title
            .strip_prefix('(')
            .and_then(|t| t.split_once(") "))
            .filter(|(n, _)| !n.is_empty() && n.bytes().all(|c| c.is_ascii_digit()))
            .map_or(title, |(_, t)| t);
        let duration = self
            .clocks
            .iter()
            .find_map(|s| duration_label(s))
            .or_else(|| {
                self.durations
                    .iter()
                    .filter_map(|s| clock(s))
                    .find(|s| *s > 0)
                    .map(f64::from)
            })?;
        let rows = if self.rows.is_empty() {
            flat_rows(&self.markers)?
        } else {
            self.rows
        };
        Transcript::from_rows(title.to_owned(), duration, None, rows)
    }
}

pub(super) fn read(target: &Target) -> Option<Transcript> {
    let id = CString::new(target.id.as_str()).ok()?;
    // SAFETY: the synchronous reader borrows both strings for this call. Its
    // only output is an owned, NUL-terminated JSON buffer, or a null pointer.
    let page = unsafe {
        let ptr = cn_panel_read(target.browser.bundle().as_ptr(), id.as_ptr());
        if ptr.is_null() {
            return None;
        }
        let value = serde_json::from_slice::<Page>(CStr::from_ptr(ptr).to_bytes());
        cn_panel_free(ptr);
        value.ok()?
    };
    page.transcript(&target.id)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn scoped_apps_are_distinct() {
        let apps = [
            Browser::Chrome,
            Browser::Chromium,
            Browser::Edge,
            Browser::Firefox,
            Browser::Brave,
            Browser::Opera,
            Browser::Vivaldi,
            Browser::Safari,
        ];
        let bundles = apps
            .map(Browser::bundle)
            .into_iter()
            .collect::<std::collections::HashSet<_>>();
        assert_eq!(bundles.len(), apps.len());
        assert_eq!(Browser::Safari.bundle(), c"com.apple.Safari");
    }
    #[test]
    fn localized_buttons_preserve_words_and_exclude_chapters() {
        assert_eq!(duration_label("0 分钟 0 秒/17 分钟 31 秒"), Some(1051.0));
        assert_eq!(duration_label("3 minutes / 2 minutes"), None);
        let buttons = [
            "第 1 章 Introduction".to_owned(),
            "1秒钟 [music]".to_owned(),
            "Chapter 2: Demo".to_owned(),
            "1 minute 2 seconds Two  words".to_owned(),
            "2分钟3秒钟 2026 年".to_owned(),
        ];
        let cues = flat_rows(&buttons).unwrap();
        assert_eq!(cues.len(), 3);
        assert_eq!(cues[0].1, "[music]");
        assert_eq!(cues[1].1, "Two  words");
        assert_eq!(cues[2].1, "2026 年");
        assert!(flat_rows(&buttons[..1]).is_none());
        assert!(flat_rows(&["2秒钟 ok".into(), "invalid".into()]).is_none());
    }
    #[test]
    fn recheck_identity_and_duration_after_snapshot() {
        let page = || Page {
            url: "https://www.youtube.com/watch?v=TestMedia01".into(),
            title: "(2) Lesson - YouTube".into(),
            clocks: vec!["0:01 / 0:25".into()],
            durations: vec![],
            markers: vec![],
            rows: vec![
                ("2秒钟".into(), "hello".into()),
                ("0:12".into(), "world".into()),
            ],
        };
        let t = page().transcript("TestMedia01").unwrap();
        assert_eq!(t.title, "Lesson");
        assert_eq!(t.duration, 25.);
        assert!(page().transcript("TestMedia02").is_none());
        let mut partial = page();
        partial.clocks = vec!["0:01".into()];
        assert!(partial.transcript("TestMedia01").is_none());
    }
}
