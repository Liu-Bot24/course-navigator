//! Private NAS ↔ desktop protocol. No course IDs, media URLs, paths or commands.
use serde::{Deserialize, Serialize};
use serde_json::Value;

#[cfg(feature = "nas")]
pub(crate) mod queue;

pub(crate) const MAX_AUDIO: u64 = 512 * 1024 * 1024;
pub(crate) const MAX_RESULT: usize = 8 * 1024 * 1024;
pub(crate) const VERSION: &str = "x-cn-transcriber";
pub(crate) const DESKTOP: &str = "x-cn-desktop";
pub(crate) const LEASE: &str = "x-cn-lease";
pub(crate) const CLAIM: &str = "/api/nas/transcription/claim";
pub(crate) const AUDIO: &str = "/api/nas/transcription/audio";
pub(crate) const PULSE: &str = "/api/nas/transcription/pulse";
pub(crate) const RETURN: &str = "/api/nas/transcription/return";

#[derive(Serialize, Deserialize, Debug)]
pub(crate) struct Assignment {
    pub lease: String,
    pub language: String,
    pub bytes: u64,
}
#[derive(Clone, Copy, Serialize, Deserialize, Debug)]
#[serde(rename_all = "snake_case")]
pub(crate) enum Problem {
    Transfer,
    Model,
    Decode,
    Empty,
    TooLarge,
}

#[derive(Serialize, Deserialize)]
#[serde(tag = "status", rename_all = "snake_case", deny_unknown_fields)]
pub(crate) enum Outcome {
    Done { lines: Value },
    Failed { reason: Problem },
    Release,
}
