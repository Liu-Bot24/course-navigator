//! Optional, launcher-owned browser connection to a single HTTPS origin.
//! It has no workspace, sync loop, model keys or persistent cache. Only explicit
//! desktop media requests start a supervised, short-lived extractor.
mod media;
mod transcription;
use axum::{
    body::Body,
    extract::{Request, State},
    http::{HeaderMap, StatusCode},
    response::{IntoResponse, Response},
    Router,
};
use reqwest::{Client, Url};
use serde_json::Value;
use std::time::Duration;
use tokio::net::TcpListener;
use tokio_util::sync::CancellationToken;
pub use transcription::Transcriber;

#[derive(Clone)]
pub struct Connection {
    #[cfg(test)]
    test_tool: Option<std::path::PathBuf>,
    client: Client,
    origin: Url,
    secret: String,
    desktop: String,
}
impl Connection {
    pub fn new(address: &str, key: &str, ca: &str) -> Result<Self, String> {
        let err = "请填写 NAS 的 HTTPS 地址和端口，不要包含路径或登录信息。";
        let origin = Url::parse(address.trim()).map_err(|_| err)?;
        if origin.scheme() != "https"
            || !origin.has_host()
            || origin.path() != "/"
            || origin.query().is_some()
            || !origin.username().is_empty()
            || origin.password().is_some()
            || origin.fragment().is_some()
        {
            return Err(err.into());
        }
        if key.len() != 64 || !key.bytes().all(|b| b.is_ascii_hexdigit()) {
            return Err("请填写有效的 NAS 访问密钥。".into());
        }
        let mut builder = Client::builder()
            .https_only(true)
            .no_proxy()
            .connect_timeout(Duration::from_secs(5))
            .redirect(reqwest::redirect::Policy::none());
        if !ca.trim().is_empty() {
            let cert = reqwest::Certificate::from_pem(ca.as_bytes())
                .map_err(|_| "NAS 证书格式不正确。")?;
            builder = builder
                .tls_built_in_root_certs(false)
                .add_root_certificate(cert);
        }
        let client = builder
            .build()
            .map_err(|_| "无法初始化安全连接，请检查 NAS 证书。")?;
        Ok(Self {
            #[cfg(test)]
            test_tool: None,
            origin,
            client,
            secret: key.into(),
            desktop: navigator_core::id(),
        })
    }
    pub async fn check(&self) -> Result<(), String> {
        let url = self.origin.join("api/runtime").unwrap();
        let r = self
            .client
            .get(url)
            .timeout(Duration::from_secs(8))
            .bearer_auth(&self.secret)
            .send()
            .await
            .map_err(|_| "连接不到 NAS，请检查网络、服务地址和证书。本机库仍可独立使用。")?;
        if r.status() == StatusCode::UNAUTHORIZED {
            return Err("NAS 访问密钥无效，请重新配置。".into());
        }
        if !r.status().is_success()
            || r.content_length().unwrap_or(0) > 4096
            || !r
                .json::<Value>()
                .await
                .is_ok_and(|v| v["source"] == "nas" && v["version"] == 1)
        {
            return Err("没有找到兼容的课程导航 NAS 服务。".into());
        }
        Ok(())
    }
    pub async fn agent_tool(
        &self,
        owner: &str,
        allow_replace: bool,
        name: &str,
        args: Value,
    ) -> Result<Value, String> {
        let response=self.client.post(self.origin.join("/api/nas/agent").unwrap())
            .timeout(Duration::from_secs(30)).bearer_auth(&self.secret).header("x-cn-agent","1")
            .json(&serde_json::json!({"owner":owner, "allow_replace":allow_replace,"name":name,"args":args}))
            .send().await.map_err(|_| "与 NAS 的连接已中断。请用 course_list 或 course_next 确认进度后再继续。")?;
        let status = response.status();
        let incompatible = "请检查 NAS 连接，确认 NAS 服务已升级到支持 Agent 的版本。";
        let value = response.json::<Value>().await.map_err(|_| incompatible)?;
        if !status.is_success() {
            return Err(value["detail"].as_str().unwrap_or(incompatible).into());
        }
        Ok(value)
    }

    pub async fn listen(self, preferred: u16) -> Result<Browser, String> {
        let listener = match TcpListener::bind(("127.0.0.1", preferred)).await {
            Ok(l) => l,
            Err(_) => TcpListener::bind(("127.0.0.1", 0))
                .await
                .map_err(|_| "无法建立浏览器连接。")?,
        };
        let host = listener
            .local_addr()
            .map_err(|_| "无法读取端口。")?
            .to_string();
        let url = format!("http://{host}/");
        let stop = CancellationToken::new();
        let router = Router::new()
            .fallback(forward)
            .with_state((self, host, stop.clone()));
        let cancel = stop.clone();
        tokio::spawn(async move {
            let _ = axum::serve(listener, router)
                .with_graceful_shutdown(cancel.clone().cancelled_owned())
                .await;
            cancel.cancel();
        });
        Ok(Browser { url, stop })
    }
}
pub struct Browser {
    pub url: String,
    stop: CancellationToken,
}
impl Browser {
    pub fn active(&self) -> bool {
        !self.stop.is_cancelled()
    }
}
impl Drop for Browser {
    fn drop(&mut self) {
        self.stop.cancel();
    }
}

fn same_origin(headers: &HeaderMap, host: &str) -> bool {
    let text = |key: &str| headers.get(key).and_then(|v| v.to_str().ok()).unwrap_or("");
    text("host") == host
        && matches!(text("sec-fetch-site"), "" | "none" | "same-origin")
        && (!headers.contains_key("origin") || text("origin") == format!("http://{host}"))
}
async fn forward(
    State((link, host, stop)): State<(Connection, String, CancellationToken)>,
    request: Request,
) -> Response {
    if !same_origin(request.headers(), &host)
        || request.uri().authority().is_some()
        || request.uri().path() == "/session"
        || request.uri().path() == "/api/nas/agent"
        || request.uri().path().starts_with("/api/nas/transcription/")
        || request.uri().path().starts_with(crate::acquire::PREFIX)
    {
        return StatusCode::FORBIDDEN.into_response();
    }
    if request.uri().path() == "/_launcher/connection" && request.method() == "GET" {
        return (
            [("cache-control", "no-store")],
            axum::Json(serde_json::json!({"origin":link.origin.as_str(),"desktop_media":1})),
        )
            .into_response();
    }
    let (mut parts, mut body) = request.into_parts();
    let mut local = None;
    if parts.headers.contains_key("x-cn-local-media") {
        let (task, clean) = match media::Task::from_request(&parts, &host, body).await {
            Ok(v) => v,
            Err(message) => {
                return (
                    StatusCode::BAD_REQUEST,
                    axum::Json(serde_json::json!({"detail":message})),
                )
                    .into_response()
            }
        };
        parts.headers.remove("content-length");
        body = Body::from(clean);
        local = Some(task);
    }
    let mut url = link.origin.clone();
    url.set_path(parts.uri.path());
    url.set_query(parts.uri.query());
    let mut upstream = link
        .client
        .request(parts.method, url)
        .header(crate::assist::DESKTOP, &link.desktop)
        .bearer_auth(&link.secret);
    for h in [
        "accept",
        "content-type",
        "content-length",
        "range",
        "if-range",
        "if-match",
        "if-none-match",
        "if-modified-since",
    ] {
        if let Some(value) = parts.headers.get(h) {
            upstream = upstream.header(h, value)
        }
    }
    let worker = local.map(|task| {
        let key = task.key.clone();
        let cancel = stop.child_token();
        let child = cancel.clone();
        tokio::spawn(task.run(link.clone(), child));
        (key, cancel.drop_guard())
    });
    if let Some((key, _)) = &worker {
        upstream = upstream.header(crate::acquire::KEY, key)
    }
    let Ok(remote) = upstream
        .body(reqwest::Body::wrap_stream(body.into_data_stream()))
        .send()
        .await
    else {
        return (
            StatusCode::BAD_GATEWAY,
            axum::Json(serde_json::json!({"detail":"NAS 连接已中断，请检查网络后重试。"})),
        )
            .into_response();
    };
    if remote.status().is_success() {
        if let Some((_, guard)) = worker {
            guard.disarm();
        }
    }
    let mut reply = Response::builder().status(remote.status());
    for h in [
        "content-type",
        "content-length",
        "content-range",
        "content-disposition",
        "accept-ranges",
        "last-modified",
        "etag",
        "cache-control",
        "x-content-type-options",
        "referrer-policy",
        "x-frame-options",
    ] {
        if let Some(value) = remote.headers().get(h) {
            reply = reply.header(h, value)
        }
    }
    reply
        .body(Body::from_stream(remote.bytes_stream()))
        .unwrap()
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn address_stays_bound_to_one_origin() {
        for s in [
            "http://nas",
            "https://host@nas",
            "https://nas/a",
            "https://nas/?id=b",
            "https://nas/#other",
        ] {
            assert!(Connection::new(s, &"f".repeat(64), "").is_err())
        }
        let mut h = HeaderMap::new();
        let host = "127.0.0.1:3000";
        h.insert("host", host.parse().unwrap());
        assert!(same_origin(&h, host));
        assert!(!same_origin(&h, "evil.com"));
        h.insert("origin", "http://127.0.0.1:4000".parse().unwrap());
        assert!(!same_origin(&h, host));
        h.remove("origin");
        h.insert("sec-fetch-site", "cross-site".parse().unwrap());
        assert!(!same_origin(&h, host));
    }
}
