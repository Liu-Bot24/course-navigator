//! An acquisition is initiated by a specific desktop for one user request.
//! Responses from the NAS can only select the next phase, never a URL,
//! browser, local path, yt-dlp argument or arbitrary command.
#[cfg(feature = "nas")]
pub(crate) mod hub;

pub(crate) const KEY: &str = "x-cn-acquisition";
pub(crate) const PHASE: &str = "x-cn-phase";
pub(crate) const PROGRESS: &str = "x-cn-progress";
pub(crate) const PROBLEM: &str = "x-cn-problem";
pub(crate) const EXTENSION: &str = "x-cn-extension";
#[cfg(feature = "picker")]
pub(crate) const PREFIX: &str = "/api/nas/acquire/";
pub(crate) const NEXT: &str = "/api/nas/acquire/next";
pub(crate) const SEND: &str = "/api/nas/acquire/result";
pub(crate) const MAX_JSON: usize = 16 * 1024 * 1024;
pub(crate) const MAX_FILE: u64 = 64 * 1024 * 1024 * 1024;

// Only the metadata/subtitles phases use these positions. The existing
// heartbeat carries progress to the NAS without sending browser information.
#[cfg(any(feature = "nas", desktop_panel))]
pub(crate) const PANEL_HINT: &str =
    "请在所选浏览器中切到这条 YouTube 视频，展开「内容转文字」并保持选中，课程导航会自动读取（最多 60 秒）";
#[cfg(any(feature = "nas", desktop_panel))]
pub(crate) const PANEL_PERMISSION: &str =
    "请在 Mac 的「系统设置 → 隐私与安全性 → 系统与 App 保护覆盖」点「＋」，为 Course Navigator 选取当前浏览器，授权后会自动继续。";

#[cfg(any(feature = "nas", desktop_panel))]
pub(crate) fn panel_problem(code: &str) -> Option<&'static str> {
    Some(match code {
        "panel_permission" => "未获得所选浏览器的权限。请在 Mac 的「隐私与安全性 → 系统与 App 保护覆盖」中为 Course Navigator 选取该浏览器，然后重试。",
        "panel_unsupported" => "此 Mac 尚未授权读取文字稿，系统不支持单独授权浏览器。可稍后重试常规提取或上传字幕文件。",
        "panel_limited" => "YouTube 请求受限（HTTP 429），且未从所选浏览器读到完整文字稿。请确认已选中这条视频并展开「内容转文字」，或稍后重试。",
        "panel_unavailable" => "未能从所选浏览器读取这条视频的完整文字稿。请选中视频页，展开「内容转文字」并清空文字稿搜索框。部分浏览器可能不提供正文。",
        _ => return None,
    })
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Phase {
    Info,
    Subs,
    Audio,
    Online,
    Video,
}
impl Phase {
    #[cfg(any(feature = "nas", desktop_panel))]
    pub(crate) fn panel_progress(self) -> Option<u8> {
        match self {
            Self::Info => Some(4),
            Self::Subs => Some(16),
            _ => None,
        }
    }
    pub(crate) fn name(self) -> &'static str {
        match self {
            Self::Info => "metadata",
            Self::Subs => "subtitles",
            Self::Audio => "audio",
            Self::Online => "online_audio",
            Self::Video => "video",
        }
    }
    #[cfg(feature = "picker")]
    pub(crate) fn parse(s: &str) -> Option<Self> {
        [
            Self::Info,
            Self::Subs,
            Self::Audio,
            Self::Online,
            Self::Video,
        ]
        .into_iter()
        .find(|p| p.name() == s)
    }
    pub(crate) fn accepts(self, ext: &str) -> bool {
        match self {
            Self::Video => crate::EXTENSIONS.contains(&ext),
            Self::Audio | Self::Online => matches!(
                ext,
                "aac"
                    | "aiff"
                    | "alac"
                    | "flac"
                    | "m4a"
                    | "mka"
                    | "mp3"
                    | "ogg"
                    | "opus"
                    | "wav"
                    | "webm"
                    | "wma"
                    | "mp4"
                    | "mkv"
                    | "mov"
            ),
            _ => false,
        }
    }
}
