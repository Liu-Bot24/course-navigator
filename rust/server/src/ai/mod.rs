//! Model-backed generation. Templates use positional format arguments so braces
//! in course data and model output are never interpreted as instructions.
use super::*;
use navigator_core::inputs::{compact, dumps, study_input};
use tokio_util::sync::CancellationToken;
macro_rules! prompt {
    ($name:literal $(,$arg:expr)* $(,)?) => { format!(include_str!(concat!("prompts/",$name,".txt")) $(,$arg)*) };
}
pub(super) mod transport;
use transport::Provider;

fn rows(v: &V) -> &[V] {
    v.as_array().map_or(&[], Vec::as_slice)
}
fn num(v: &V) -> f64 {
    v.as_f64().unwrap_or_default()
}
fn cut(s: &str, len: usize) -> String {
    s.chars().take(len).collect()
}
fn check(token: &CancellationToken) -> Result<()> {
    if token.is_cancelled() {
        Err(bad("AI task was cancelled"))
    } else {
        Ok(())
    }
}
