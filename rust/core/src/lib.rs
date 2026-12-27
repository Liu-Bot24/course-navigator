pub mod artifacts;
pub mod center;
pub mod inputs;
pub mod models;

use serde_json::{json, Value};
#[derive(Debug)]
pub struct Error(pub u16, pub Value);
pub type Result<T> = std::result::Result<T, Error>;
pub fn bad(msg: &str) -> Error {
    Error(400, json!(msg))
}
pub fn missing(msg: &str) -> Error {
    Error(404, json!(msg))
}
pub fn conflict(msg: &str) -> Error {
    Error(409, json!(msg))
}
impl From<std::io::Error> for Error {
    fn from(_: std::io::Error) -> Self {
        Error(500, json!("File operation failed"))
    }
}
pub fn string(v: &Value) -> &str {
    v.as_str().unwrap_or_default()
}
pub fn now() -> String {
    chrono::Utc::now().to_rfc3339_opts(chrono::SecondsFormat::Micros, false)
}
pub fn id() -> String {
    uuid::Uuid::new_v4().simple().to_string()
}
pub mod cookies;
pub mod courses;
pub mod library;
pub mod settings;
pub mod simplify;
pub mod subtitles;
