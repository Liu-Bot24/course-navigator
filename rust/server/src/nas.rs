//! HTTPS and authentication for a server running on the NAS itself.
//! No credential on the command line, in the static website or in a URL.
use super::*;
use axum::{
    extract::Request, http::HeaderValue, middleware::Next, response::Html, serve::Listener, Form,
};
use sha2::{Digest, Sha256};
use std::{
    collections::HashMap,
    fs, io,
    net::SocketAddr,
    path::Path as FsPath,
    time::{Duration, Instant},
};
use tokio::{net::TcpStream, task::JoinSet};
use tokio_native_tls::{
    native_tls::{Identity, Protocol},
    TlsAcceptor, TlsStream,
};

type Stream = (TlsStream<TcpStream>, SocketAddr);
pub struct Https {
    listener: TcpListener,
    acceptor: TlsAcceptor,
    private: PathBuf,
    last_check: Option<Instant>,
    handshakes: JoinSet<Option<Stream>>,
}
impl Https {
    fn read_identity(private: &FsPath) -> io::Result<TlsAcceptor> {
        if private.join("ca.key").is_file() && FsPath::new("/app/renew.sh").is_file() {
            let status = std::process::Command::new("/bin/sh")
                .arg("/app/renew.sh")
                .arg(private)
                .env_clear()
                .env("PATH", "/usr/bin:/bin")
                .stdin(std::process::Stdio::null())
                .status()?;
            if !status.success() {
                return Err(io::Error::other("NAS certificate renewal failed"));
            }
        }
        let id = Identity::from_pkcs8(
            &fs::read(private.join("server.crt"))?,
            &fs::read(private.join("server.key"))?,
        )
        .map_err(io::Error::other)?;
        let mut tls = tokio_native_tls::native_tls::TlsAcceptor::builder(id);
        tls.min_protocol_version(Some(Protocol::Tlsv12));
        Ok(tls.build().map_err(io::Error::other)?.into())
    }
    pub fn new(listener: TcpListener, private: &FsPath) -> io::Result<Self> {
        Ok(Self {
            listener,
            acceptor: Self::read_identity(private)?,
            private: private.into(),
            last_check: private.join("ca.key").is_file().then(Instant::now),
            handshakes: JoinSet::new(),
        })
    }
}
impl Listener for Https {
    type Io = TlsStream<TcpStream>;
    type Addr = SocketAddr;
    async fn accept(&mut self) -> Stream {
        loop {
            tokio::select! {
                pending = self.listener.accept(), if self.handshakes.len()<32 => {
                    let Ok((socket,addr))=pending else {tokio::time::sleep(Duration::from_millis(200)).await;continue;};
                    // Refresh on the first connection of the day. A failed
                    // renewal leaves the currently loaded identity available.
                    if self.last_check.is_some_and(|at|at.elapsed()>=Duration::from_secs(86400)){
                        let dir=self.private.clone();
                        self.last_check=Some(Instant::now());
                        match tokio::task::spawn_blocking(move||Self::read_identity(&dir)).await {
                           Ok(Ok(tls))=>self.acceptor=tls,
                           _=>eprintln!("NAS certificate refresh failed; retaining current certificate"),
                        }
                    }
                    let tls=self.acceptor.clone();
                    self.handshakes.spawn(async move{
                        let conn=tokio::time::timeout(Duration::from_secs(6),tls.accept(socket)).await.ok()?.ok()?;
                        Some((conn,addr))
                    });
                }
                result=self.handshakes.join_next(), if !self.handshakes.is_empty()=>{
                    if let Some(Ok(Some(stream)))=result{return stream;}
                }
            }
        }
    }
    fn local_addr(&self) -> io::Result<Self::Addr> {
        self.listener.local_addr()
    }
}

const COOKIE: &str = "__Host-cn_session";
const SIGN_IN: &str = include_str!("signin.html");
#[derive(Clone)]
pub(crate) struct Access {
    endpoint: String,
    key: [u8; 32],
    sessions: Arc<Mutex<HashMap<String, Instant>>>,
}
impl Access {
    pub(crate) fn load(data: &FsPath, host: &str, port: u16) -> Result<Self> {
        let key = fs::read_to_string(data.join("access.key"))?;
        let key = key.trim();
        if key.len() != 64
            || !key.bytes().all(|b| b.is_ascii_hexdigit())
            || host.is_empty()
            || host.contains(['/', '@', '#', '?', ' '])
            || matches!(host, "0.0.0.0" | "::")
        {
            return Err(bad("Invalid NAS identity"));
        }
        Ok(Self {
            endpoint: if port == 443 {
                host.to_lowercase()
            } else {
                format!("{host}:{port}").to_lowercase()
            },
            key: Sha256::digest(key).into(),
            sessions: Default::default(),
        })
    }
    fn matches(&self, secret: &str) -> bool {
        secret.len() == 64 && self.key == <[u8; 32]>::from(Sha256::digest(secret))
    }
    fn allowed(&self, h: &HeaderMap) -> bool {
        if header(h, "authorization")
            .strip_prefix("Bearer ")
            .is_some_and(|k| self.matches(k))
        {
            return true;
        }
        let now = Instant::now();
        let mut sessions = self.sessions.lock().unwrap();
        sessions.retain(|_, until| *until > now);
        header(h, "cookie")
            .split(';')
            .filter_map(|field| field.trim().split_once('='))
            .any(|(name, key)| name == COOKIE && sessions.contains_key(key))
    }
}

#[derive(serde::Deserialize)]
struct Login {
    key: String,
}
async fn sign_in(access: Access, req: Request) -> Response {
    use axum::extract::FromRequest;
    if req.method() != Method::POST {
        return StatusCode::METHOD_NOT_ALLOWED.into_response();
    }
    let Ok(Form(form)) = Form::<Login>::from_request(req, &()).await else {
        return StatusCode::BAD_REQUEST.into_response();
    };
    if !access.matches(form.key.trim()) {
        tokio::time::sleep(Duration::from_millis(400)).await;
        return (
            StatusCode::UNAUTHORIZED,
            Html(SIGN_IN.replace(
                "<!--error-->",
                "<p role=\"alert\">访问密钥不正确，请重试。</p>",
            )),
        )
            .into_response();
    }
    let key = navigator_core::id() + &navigator_core::id();
    let mut sessions = access.sessions.lock().unwrap();
    sessions.retain(|_, until| *until > Instant::now());
    if sessions.len() >= 100 {
        return StatusCode::TOO_MANY_REQUESTS.into_response();
    }
    sessions.insert(
        key.clone(),
        Instant::now() + Duration::from_secs(86400 * 14),
    );
    let mut resp = axum::response::Redirect::to("/").into_response();
    let cookie =
        format!("{COOKIE}={key}; Path=/; Max-Age=1209600; HttpOnly; Secure; SameSite=Strict");
    resp.headers_mut()
        .insert("set-cookie", HeaderValue::from_str(&cookie).unwrap());
    resp
}
/// Reserved transport for the launcher. Browser sessions cannot call model
/// tools or invent per-agent grants, even through the desktop web proxy.
pub(crate) async fn agent(
    State(server): State<Service>,
    headers: HeaderMap,
    Json(body): Json<V>,
) -> Response {
    if headers.contains_key("origin")
        || header(&headers, "x-cn-agent") != "1"
        || !header(&headers, "authorization")
            .strip_prefix("Bearer ")
            .is_some_and(|s| server.access.as_ref().is_some_and(|a| a.matches(s)))
    {
        return StatusCode::FORBIDDEN.into_response();
    }
    match server
        .agent_tool(
            string(&body["owner"]),
            body["allow_replace"] == true,
            string(&body["name"]),
            body["args"].clone(),
        )
        .await
    {
        Ok(v) => Json(v).into_response(),
        Err(e) => failure(e),
    }
}

pub(crate) async fn authorize(State(access): State<Access>, req: Request, next: Next) -> Response {
    let h = req.headers();
    let endpoint = &access.endpoint;
    let host_ok = header(h, "host").eq_ignore_ascii_case(endpoint);
    let origin_ok = !h.contains_key("origin")
        || header(h, "origin").eq_ignore_ascii_case(&format!("https://{endpoint}"));
    let cross = matches!(header(h, "sec-fetch-site"), "cross-site" | "same-site");
    let mut resp = if !host_ok || !origin_ok || (cross && req.method() != Method::GET) {
        StatusCode::FORBIDDEN.into_response()
    } else if req.uri().path() == "/session" {
        sign_in(access, req).await
    } else if !access.allowed(h) {
        if req.uri().path() == "/" && req.method() == Method::GET {
            Html(SIGN_IN).into_response()
        } else {
            failure(Error(401, json!("请重新连接课程导航 NAS。")))
        }
    } else {
        next.run(req).await
    };
    let headers = resp.headers_mut();
    headers.insert(
        "cache-control",
        HeaderValue::from_static("private, no-store"),
    );
    headers.insert("x-frame-options", HeaderValue::from_static("DENY"));
    headers.insert(
        "x-content-type-options",
        HeaderValue::from_static("nosniff"),
    );
    headers.insert("referrer-policy", HeaderValue::from_static("no-referrer"));
    resp
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Config;
    use std::fs;

    #[tokio::test]
    async fn center_api_requires_login_and_checks_stale_edits() {
        let temp = tempfile::tempdir().unwrap();
        let share = temp.path().join("share");
        let root = share.join("Study/Center");
        let media = share.join("Study/Originals");
        let data = temp.path().join("private");
        for dir in [&root, &media, &data] {
            fs::create_dir_all(dir).unwrap()
        }
        let cfg = || Config {
            workspace: root.clone(),
            data: data.clone(),
            env: None,
            dist: None,
            web_host: "nas.test".into(),
            web_port: 15173,
            probe: None,
        };
        assert!(Service::open_center(cfg(), share.clone(), media.clone()).is_err());
        let secret = navigator_core::id() + &navigator_core::id();
        fs::write(data.join("access.key"), &secret).unwrap();
        assert!(Service::open_center(cfg(), share.clone(), media.clone()).is_err());
        assert!(!root.join("items").exists());
        let file = root.join("catalog.json");
        let empty = json!({"format":1,"center":"test","entries":{}}).to_string();
        fs::write(&file, &empty).unwrap();
        let service = Service::open_center(cfg(), share.clone(), media.clone()).unwrap();
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        // Route-only fixture with a random test secret. Production serve()
        // refuses to bind this router without the HTTPS listener.
        let router = service.router();
        let task = tokio::spawn(async move { axum::serve(listener, router).await.unwrap() });
        let client = reqwest::Client::builder()
            .no_proxy()
            .redirect(reqwest::redirect::Policy::none())
            .build()
            .unwrap();
        let call = |method, path: &str| {
            client
                .request(method, format!("http://{addr}{path}"))
                .header("host", "nas.test:15173")
        };
        for url in [
            "/api/library-summary",
            "/api/settings/model",
            "/api/items/missing/video",
            "/api/nas/media",
        ] {
            assert_eq!(call(Method::GET, url).send().await.unwrap().status(), 401);
        }
        let r = call(Method::POST, "/session")
            .form(&[("key", &secret)])
            .send()
            .await
            .unwrap();
        assert_eq!(r.status(), 303);
        let cookie = r.headers()["set-cookie"].to_str().unwrap();
        for token in ["HttpOnly", "SameSite=Strict", "Secure"] {
            assert!(cookie.contains(token))
        }
        assert!(!cookie.contains(&secret));
        assert_eq!(
            call(Method::GET, "/api/runtime")
                .header("cookie", cookie.split(';').next().unwrap())
                .send()
                .await
                .unwrap()
                .status(),
            200
        );
        let auth = |method, path: &str| call(method, path).bearer_auth(&secret);
        let endpoint = "/api/nas/agent";
        let request = json!({"owner": navigator_core::id(),"name":"course_list","args":{}});
        for forbidden in [
            call(Method::POST, endpoint)
                .header("cookie", cookie.split(';').next().unwrap())
                .header("x-cn-agent", "1"),
            auth(Method::POST, endpoint),
            auth(Method::POST, endpoint)
                .header("x-cn-agent", "1")
                .header("origin", "https://nas.test:15173"),
        ] {
            assert_eq!(forbidden.json(&request).send().await.unwrap().status(), 403);
        }
        let listing = auth(Method::POST, endpoint)
            .header("x-cn-agent", "1")
            .json(&request)
            .send()
            .await
            .unwrap()
            .error_for_status()
            .unwrap()
            .json::<V>()
            .await
            .unwrap();
        assert_eq!(listing["total"], 0);
        use crate::assist::{CLAIM, DESKTOP, VERSION};
        assert_eq!(
            call(Method::POST, CLAIM).send().await.unwrap().status(),
            401
        );
        assert_eq!(
            auth(Method::POST, CLAIM).send().await.unwrap().status(),
            403
        );
        assert_eq!(
            call(Method::POST, CLAIM)
                .header("cookie", cookie.split(';').next().unwrap())
                .header(VERSION, "1")
                .header(DESKTOP, navigator_core::id())
                .send()
                .await
                .unwrap()
                .status(),
            403
        );
        assert_eq!(
            auth(Method::POST, CLAIM)
                .header(VERSION, "1")
                .header(DESKTOP, "bad")
                .send()
                .await
                .unwrap()
                .status(),
            400
        );
        assert_eq!(
            auth(Method::GET, "/api/items")
                .header("origin", "https://other.invalid")
                .send()
                .await
                .unwrap()
                .status(),
            403
        );
        assert_eq!(
            auth(Method::POST, "/api/local-video-paths")
                .json(&json!({"paths":["../private/video.mp4"]}))
                .send()
                .await
                .unwrap()
                .status(),
            400
        );
        assert_eq!(fs::read_to_string(&file).unwrap(), empty);
        let payload = json!({"items":[{"id":"sample","title":"Lesson","source_url":"https://example.org/lesson","transcript":[{"start":0,"end":2,"text":"Hello"}]}]});
        let entry = auth(Method::POST, "/api/import")
            .json(&payload)
            .send()
            .await
            .unwrap()
            .json::<V>()
            .await
            .unwrap();
        let rev = entry["items"][0]["nas_revision"].as_str().unwrap();
        let item = auth(Method::PATCH, "/api/items/sample")
            .header("if-match", rev)
            .json(&json!({"title":"Edited"}))
            .send()
            .await
            .unwrap()
            .json::<V>()
            .await
            .unwrap();
        assert_eq!(item["title"], "Edited");
        assert_ne!(item["nas_revision"], rev);
        assert_eq!(
            auth(Method::DELETE, "/api/items/sample")
                .header("if-match", rev)
                .send()
                .await
                .unwrap()
                .status(),
            409
        );
        assert_eq!(
            auth(Method::PUT, "/api/items/sample/transcript")
                .header("if-match", rev)
                .json(&json!({"transcript":[{"start":0,"end":1,"text":"outdated"}]}))
                .send()
                .await
                .unwrap()
                .status(),
            409
        );
        let reopened = Service::open_center(cfg(), share, media).unwrap();
        assert_eq!(
            reopened.lib.lock().unwrap().get("sample").unwrap()["title"],
            "Edited"
        );
        assert!(!root.join("items").exists());
        task.abort();
    }
}
