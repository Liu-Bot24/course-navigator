use super::{failure, header};
use axum::{
    extract::{Request, State},
    http::{HeaderMap, HeaderValue, StatusCode},
    middleware::Next,
    response::{IntoResponse, Response},
};
use navigator_core::Error;
use serde_json::json;
#[derive(Clone)]
pub struct Guard {
    bind: String,
    origins: Vec<String>,
    machine: String,
}
impl Guard {
    pub fn new(bind: &str, port: u16) -> Self {
        let mut origins = vec![format!("http://{bind}:{port}")];
        if bind == "127.0.0.1" {
            origins.push(format!("http://localhost:{port}"))
        }
        if bind == "localhost" {
            origins.push(format!("http://127.0.0.1:{port}"))
        }
        Self {
            bind: bind.trim_matches(['[', ']']).to_lowercase(),
            origins,
            machine: hostname::get()
                .unwrap_or_default()
                .to_string_lossy()
                .to_lowercase(),
        }
    }
    fn reject(&self, h: &HeaderMap, method: &str) -> Option<&'static str> {
        let raw = header(h, "host").trim().to_lowercase();
        let host = if let Some(s) = raw.strip_prefix('[') {
            s.split(']').next().unwrap()
        } else if raw.matches(':').count() == 1 {
            raw.split(':').next().unwrap()
        } else {
            &raw
        };
        let allowed = matches!(host, "127.0.0.1" | "localhost" | "::1")
            || if matches!(self.bind.as_str(), "" | "0.0.0.0" | "::") {
                host.parse::<std::net::IpAddr>().is_ok()
                    || host == self.machine
                    || host == format!("{}.local", self.machine)
            } else {
                host == self.bind
            };
        if !allowed {
            return Some("Request host is not allowed.");
        }
        if matches!(method, "GET" | "HEAD" | "OPTIONS") {
            return None;
        }
        if header(h, "sec-fetch-site").eq_ignore_ascii_case("cross-site") {
            return Some("Cross-site requests are not allowed.");
        }
        if !h.contains_key("origin") {
            return None;
        }
        let origin = header(h, "origin")
            .trim()
            .trim_end_matches('/')
            .to_lowercase();
        if origin == format!("http://{raw}")
            || origin == format!("https://{raw}")
            || self.origins.iter().any(|s| s.eq_ignore_ascii_case(&origin))
        {
            None
        } else {
            Some("Request origin is not allowed.")
        }
    }
}
pub async fn guard(State(g): State<Guard>, req: Request, next: Next) -> Response {
    let h = req.headers();
    if let Some(msg) = g.reject(h, req.method().as_str()) {
        return failure(Error(403, json!(msg)));
    }
    let origin = h
        .get("origin")
        .filter(|o| g.origins.iter().any(|s| s == *o))
        .cloned();
    let mut resp = if req.method() == "OPTIONS"
        && h.contains_key("origin")
        && h.contains_key("access-control-request-method")
    {
        const METHODS: &str = "DELETE, GET, HEAD, OPTIONS, PATCH, POST, PUT";
        let mut failures = vec![];
        if origin.is_none() {
            failures.push("origin")
        }
        if !METHODS
            .split(", ")
            .any(|s| s == header(h, "access-control-request-method"))
        {
            failures.push("method")
        }
        let mut reply = if failures.is_empty() {
            "OK".into_response()
        } else {
            (
                StatusCode::BAD_REQUEST,
                format!("Disallowed CORS {}", failures.join(", ")),
            )
                .into_response()
        };
        let headers = reply.headers_mut();
        headers.insert(
            "access-control-allow-methods",
            HeaderValue::from_static(METHODS),
        );
        headers.insert("access-control-max-age", HeaderValue::from_static("600"));
        headers.insert("vary", HeaderValue::from_static("Origin"));
        if let Some(v) = h.get("access-control-request-headers") {
            headers.insert("access-control-allow-headers", v.clone());
        }
        reply
    } else {
        next.run(req).await
    };
    if resp.status() == StatusCode::METHOD_NOT_ALLOWED
        && header(resp.headers(), "allow")
            .split(',')
            .any(|m| m.trim() == "GET")
    {
        resp.headers_mut()
            .insert("allow", HeaderValue::from_static("GET"));
    }
    if let Some(origin) = origin {
        resp.headers_mut()
            .insert("access-control-allow-origin", origin);
        resp.headers_mut()
            .insert("vary", HeaderValue::from_static("Origin"));
    }
    resp
}
