//! One read-only Windows UI Automation snapshot. No keystrokes, focus changes,
//! browser debugging, login data, or scripts injected into pages.
use super::{clock, same_page, Browser, Target, Transcript};
use windows::{
    core::{Interface, PWSTR},
    Win32::{
        Foundation::CloseHandle,
        System::{
            Com::{
                CoCreateInstance, CoInitializeEx, CoUninitialize, CLSCTX_INPROC_SERVER,
                COINIT_MULTITHREADED,
            },
            Threading::{
                OpenProcess, QueryFullProcessImageNameW, PROCESS_NAME_WIN32,
                PROCESS_QUERY_LIMITED_INFORMATION,
            },
            Variant::VARIANT,
        },
        UI::Accessibility::*,
    },
};

type Node = IUIAutomationElement;
const ROW: &str = "ytwTranscriptSegmentViewModelHost";

struct Apartment;
impl Drop for Apartment {
    fn drop(&mut self) {
        // SAFETY: created only after successful CoInitializeEx on this thread.
        unsafe { CoUninitialize() }
    }
}

pub(super) fn read(target: &Target) -> Option<Transcript> {
    // SAFETY: all UIA objects stay on this MTA worker, and are dropped before
    // its COM apartment. Only owned strings and numbers leave this module.
    unsafe {
        CoInitializeEx(None, COINIT_MULTITHREADED).ok().ok()?;
        let _apartment = Apartment;
        let ui: IUIAutomation =
            CoCreateInstance(&CUIAutomation8, None, CLSCTX_INPROC_SERVER).ok()?;
        if let Ok(u) = ui.cast::<IUIAutomation2>() {
            let _ = u.SetConnectionTimeout(900);
            let _ = u.SetTransactionTimeout(2000);
        }
        let window = ui
            .CreatePropertyCondition(
                UIA_ClassNamePropertyId,
                &VARIANT::from(if target.browser == Browser::Firefox {
                    "MozillaWindowClass"
                } else {
                    "Chrome_WidgetWin_1"
                }),
            )
            .ok()?;
        let windows = ui
            .GetRootElement()
            .ok()?
            .FindAll(TreeScope_Children, &window)
            .ok()?;
        for i in 0..windows.Length().ok()? {
            let Ok(w) = windows.GetElement(i) else {
                continue;
            };
            if !selected_process(&w, target.browser)
                || !w
                    .CurrentName()
                    .is_ok_and(|s| s.display().to_string().contains(" - YouTube"))
            {
                continue;
            }
            if let Some(result) = from_window(&ui, &w, &target.id) {
                return Some(result);
            }
        }
        None
    }
}

unsafe fn selected_process(w: &Node, browser: Browser) -> bool {
    let Ok(pid) = w.CurrentProcessId() else {
        return false;
    };
    let Ok(handle) = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid as u32) else {
        return false;
    };
    let mut buf = [0u16; 2048];
    let mut len = buf.len() as u32;
    let ok = QueryFullProcessImageNameW(
        handle,
        PROCESS_NAME_WIN32,
        PWSTR(buf.as_mut_ptr()),
        &mut len,
    );
    let _ = CloseHandle(handle);
    ok.is_ok() && matches_executable(browser, &String::from_utf16_lossy(&buf[..len as usize]))
}

fn matches_executable(browser: Browser, path: &str) -> bool {
    let path = path.to_ascii_lowercase();
    let exe = path.rsplit('\\').next().unwrap_or_default();
    // Chrome and Chromium can both use chrome.exe. Do not guess when the
    // installation directory does not identify which one owns the window.
    match browser {
        Browser::Chrome => path.ends_with(r"\google\chrome\application\chrome.exe"),
        Browser::Chromium => {
            exe == "chromium.exe" || path.ends_with(r"\chromium\application\chrome.exe")
        }
        Browser::Edge => exe == "msedge.exe",
        Browser::Firefox => exe == "firefox.exe",
        Browser::Brave => exe == "brave.exe",
        Browser::Opera => exe == "opera.exe",
        Browser::Vivaldi => exe == "vivaldi.exe",
    }
}

#[test]
fn the_window_class_alone_cannot_select_a_browser() {
    let owners = [
        (
            Browser::Chrome,
            r"C:\Program Files\Google\Chrome\Application\chrome.exe",
        ),
        (Browser::Chromium, r"C:\Chromium\Application\chrome.exe"),
        (Browser::Edge, r"C:\Edge\msedge.exe"),
        (Browser::Firefox, r"C:\Mozilla Firefox\firefox.exe"),
        (Browser::Brave, r"C:\Brave\brave.exe"),
        (Browser::Opera, r"C:\Opera\opera.exe"),
        (Browser::Vivaldi, r"C:\Vivaldi\vivaldi.exe"),
    ];
    for (selected, _) in owners {
        for (owner, exe) in owners {
            assert_eq!(matches_executable(selected, exe), owner == selected);
        }
        assert!(!matches_executable(selected, r"C:\unknown\chrome.exe"));
    }
}

unsafe fn matches(doc: &Node, id: &str) -> bool {
    doc.GetCurrentPropertyValue(UIA_ValueValuePropertyId)
        .is_ok_and(|v| same_page(&v.to_string(), id))
}

unsafe fn from_window(ui: &IUIAutomation, w: &Node, id: &str) -> Option<Transcript> {
    let condition = ui
        .CreatePropertyCondition(
            UIA_ControlTypePropertyId,
            &VARIANT::from(UIA_DocumentControlTypeId.0),
        )
        .ok()?;
    // Only consider the top-level document, never a YouTube embed in an unrelated tab.
    let doc = w.FindFirst(TreeScope_Descendants, &condition).ok()?;
    if !matches(&doc, id) {
        return None;
    }
    let name = String::try_from(doc.CurrentName().ok()?).ok()?;
    let title = name.strip_suffix(" - YouTube")?.trim();
    let title = title
        .strip_prefix('(')
        .and_then(|t| t.split_once(") "))
        .filter(|(n, _)| !n.is_empty() && n.bytes().all(|c| c.is_ascii_digit()))
        .map_or(title, |(_, t)| t);
    let duration = duration(ui, &doc)?;
    if filtered(ui, &doc)? {
        return None;
    }
    let rows = elements(ui, &doc, ROW)?;
    let count = rows.Length().ok()?;
    if !(1..=30000).contains(&count) {
        return None;
    }
    let mut output = Vec::with_capacity(count as usize);
    for i in 0..count {
        let row = rows.GetElement(i).ok()?;
        if !row
            .CachedClassName()
            .ok()?
            .display()
            .to_string()
            .split_ascii_whitespace()
            .any(|c| c == ROW)
        {
            return None;
        }
        let children = row.GetCachedChildren().ok()?;
        let label = children.GetElement(0).ok()?;
        if !label
            .CachedClassName()
            .ok()?
            .display()
            .to_string()
            .contains("TranscriptSegmentViewModelTimestamp")
        {
            return None;
        }
        let time = inner_text(&label, 0)?;
        let mut text = Vec::new();
        for j in 1..children.Length().ok()? {
            if let Some(s) = inner_text(&children.GetElement(j).ok()?, 0) {
                text.push(s)
            }
        }
        output.push((time, text.join(" ")));
    }
    if !matches(&doc, id)
        || name != String::try_from(doc.CurrentName().ok()?).ok()?
        || filtered(ui, &doc)?
    {
        return None;
    }
    Transcript::from_rows(title.into(), duration, None, output)
}

// A filtered panel may still have matches at both ends. Ask UIA only whether
// any transcript search field is nonempty. Never retrieve the search text.
unsafe fn filtered(ui: &IUIAutomation, doc: &Node) -> Option<bool> {
    let class = ui
        .CreatePropertyCondition(
            UIA_ClassNamePropertyId,
            &VARIANT::from("ytSearchInputViewModelForm"),
        )
        .ok()?;
    let forms = doc.FindAll(TreeScope_Descendants, &class).ok()?;
    let edit = ui
        .CreatePropertyCondition(
            UIA_ClassNamePropertyId,
            &VARIANT::from("ytStandardsTextareaShapeTextarea"),
        )
        .ok()?;
    let empty = ui
        .CreatePropertyCondition(UIA_ValueValuePropertyId, &VARIANT::from(""))
        .ok()?;
    let nonempty = ui.CreateNotCondition(&empty).ok()?;
    let query = ui.CreateAndCondition(&edit, &nonempty).ok()?;
    for i in 0..forms.Length().ok()? {
        let form = forms.GetElement(i).ok()?;
        if form
            .FindAll(TreeScope_Descendants, &query)
            .ok()?
            .Length()
            .ok()?
            > 0
        {
            return Some(true);
        }
    }
    Some(false)
}

// Only cache the matched control subtrees. Chrome's transcript rows are raw
// groups without a control role. Filtering to the control view loses them.
unsafe fn elements(
    ui: &IUIAutomation,
    doc: &Node,
    class: &str,
) -> Option<IUIAutomationElementArray> {
    let cache = ui.CreateCacheRequest().ok()?;
    cache.SetTreeFilter(&ui.RawViewCondition().ok()?).ok()?;
    cache.SetTreeScope(TreeScope_Subtree).ok()?;
    cache
        .SetAutomationElementMode(AutomationElementMode_None)
        .ok()?;
    cache.AddProperty(UIA_NamePropertyId).ok()?;
    cache.AddProperty(UIA_ClassNamePropertyId).ok()?;
    cache.AddProperty(UIA_ControlTypePropertyId).ok()?;
    let cond = ui
        .CreatePropertyConditionEx(
            UIA_ClassNamePropertyId,
            &VARIANT::from(class),
            PropertyConditionFlags_MatchSubstring,
        )
        .ok()?;
    doc.FindAllBuildCache(TreeScope_Descendants, &cond, &cache)
        .ok()
}

unsafe fn inner_text(element: &Node, level: usize) -> Option<String> {
    if level > 5 {
        return None;
    }
    if element.CachedControlType().ok()? == UIA_TextControlTypeId {
        let s = String::try_from(element.CachedName().ok()?).ok()?;
        return (!s.trim().is_empty()).then_some(s);
    }
    let items = element.GetCachedChildren().ok()?;
    let mut text = Vec::new();
    for i in 0..items.Length().ok()? {
        if let Some(s) = inner_text(&items.GetElement(i).ok()?, level + 1) {
            text.push(s)
        }
    }
    (!text.is_empty()).then(|| text.join(" "))
}

unsafe fn duration(ui: &IUIAutomation, doc: &Node) -> Option<f64> {
    if let Some(times) = elements(ui, doc, "ytp-time-contents") {
        for i in 0..times.Length().ok()? {
            let item = times.GetElement(i).ok()?;
            if let Some(end) = inner_text(&item, 0)
                .as_deref()
                .and_then(super::player_duration)
            {
                return Some(end);
            }
        }
    }
    let el = elements(ui, doc, "ytp-time-duration")?;
    for i in 0..el.Length().ok()? {
        if let Some(seconds) = inner_text(&el.GetElement(i).ok()?, 0)
            .as_deref()
            .and_then(clock)
        {
            if seconds > 0 {
                return Some(f64::from(seconds));
            }
        }
    }
    let cond = ui
        .CreatePropertyConditionEx(
            UIA_ClassNamePropertyId,
            &VARIANT::from("ytp-progress-bar "),
            PropertyConditionFlags_MatchSubstring,
        )
        .ok()?;
    let bar = doc.FindFirst(TreeScope_Descendants, &cond).ok()?;
    let range: IUIAutomationRangeValuePattern =
        bar.GetCurrentPatternAs(UIA_RangeValuePatternId).ok()?;
    let n = range.CurrentMaximum().ok()?;
    (n.is_finite() && n > 0.).then(|| n.ceil())
}
