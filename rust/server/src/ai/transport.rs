use super::*;
use reqwest::{Client, RequestBuilder, StatusCode};
use std::{io::Read, time::Duration};
use tokio::time::sleep;

fn client(timeout: u64, environment: &Environment) -> Result<Client> {
    let read = Duration::from_secs(timeout);
    #[cfg(feature = "test-runner")]
    let read = if fake::runner().is_some_and(|f| f.values["short_read"] == true) {
        Duration::from_millis(250)
    } else {
        read
    };
    crate::network::client(environment)?
        .redirect(reqwest::redirect::Policy::none())
        .user_agent("python-httpx/0.28.1")
        .connect_timeout(Duration::from_secs(timeout.min(30)))
        .read_timeout(read)
        .retry(reqwest::retry::never())
        .build()
        .map_err(network)
}
fn auth(mut r: RequestBuilder, anthropic: bool, key: &str) -> RequestBuilder {
    r = r
        .header("accept-encoding", "gzip, deflate")
        .header("connection", "keep-alive");
    if anthropic {
        r = r.header("anthropic-version", "2023-06-01");
        if !key.is_empty() {
            r = r.header("x-api-key", key)
        }
    } else if !key.is_empty() {
        r = r.bearer_auth(key)
    }
    r
}
fn network(e: reqwest::Error) -> Error {
    if e.is_builder() {
        bad("Invalid request URL or headers")
    } else {
        Error(
            503,
            json!(if e.is_timeout() {
                "timed out"
            } else if e.is_connect() {
                "All connection attempts failed"
            } else {
                "Server disconnected without sending a response."
            }),
        )
    }
}
fn status_error(status: StatusCode, url: &str) -> Error {
    let kind = if status.is_client_error() {
        "Client error"
    } else if status.is_server_error() {
        "Server error"
    } else {
        "Redirect response"
    };
    let code = status.as_u16();
    let msg=format!("{kind} '{status}' for url '{url}'\nFor more information check: https://developer.mozilla.org/en-US/docs/Web/HTTP/Status/{code}");
    Error(
        if matches!(code, 408 | 409 | 425 | 429 | 500 | 502 | 503 | 504) {
            503
        } else {
            500
        },
        json!(msg),
    )
}
// Each call owns its client, so it cannot queue behind a pooled request.
// reqwest exposes connect and read deadlines. For large uploads, also bound
// stalls between body polls without capping the total generation time.
async fn post_json(request: RequestBuilder, data: Bytes, after: &mut Option<f64>) -> Result<V> {
    let (tx, mut rx) = tokio::sync::watch::channel(false);
    let size = data.len();
    let chunks = stream::unfold((data, tx), |(mut bytes, tx)| async move {
        if bytes.is_empty() {
            return None;
        }
        let next = bytes.split_to(bytes.len().min(16 * 1024));
        tx.send_replace(bytes.is_empty());
        Some((Ok::<_, std::io::Error>(next), (bytes, tx)))
    });
    let request = request
        .header("content-type", "application/json")
        .header("content-length", size)
        .body(reqwest::Body::wrap_stream(chunks));
    let wait = async {
        if rx.changed().await.is_ok() {
            while !*rx.borrow_and_update() {
                match tokio::time::timeout(Duration::from_secs(30), rx.changed()).await {
                    Err(_) => return Err(Error(503, json!("timed out"))),
                    Ok(Ok(())) => continue,
                    Ok(Err(_)) => break,
                }
            }
        }
        std::future::pending::<Result<V>>().await
    };
    tokio::select! {result=send(request,after)=>result,err=wait=>err}
}
async fn send(request: RequestBuilder, retry: &mut Option<f64>) -> Result<V> {
    #[cfg(feature = "test-runner")]
    let request = if let Some(mock) = fake::runner() {
        // Contract tests with fake credentials must never leave loopback.
        let (client, built) = request.build_split();
        let mut r = built.map_err(network)?;
        let original = r.url().to_string();
        if let Some(port) = mock.values["http_port"].as_u64() {
            r.headers_mut()
                .insert("x-fixture-url", original.parse().unwrap());
            *r.url_mut() = format!("http://127.0.0.1:{port}/fixture").parse().unwrap();
        } else if original == "https://api.tavily.com/search"
            && mock.values["search_port"].is_number()
        {
            *r.url_mut() = format!("http://127.0.0.1:{}/search", mock.values["search_port"])
                .parse()
                .unwrap();
        } else if r.url().host_str() != Some("127.0.0.1") {
            return Err(bad("No loopback fixture"));
        }
        RequestBuilder::from_parts(client, r)
    } else {
        request
    };
    let r = request.send().await.map_err(network)?;
    let status = r.status();
    let url = r.url().to_string();
    let encodings: Vec<_> = r
        .headers()
        .get_all("content-encoding")
        .iter()
        .filter_map(|value| value.to_str().ok())
        .flat_map(|value| value.split(','))
        .map(|value| value.trim().to_ascii_lowercase())
        .collect();
    let location_header = r
        .headers()
        .get("location")
        .and_then(|v| v.to_str().ok())
        .map(str::to_owned);
    let after = r
        .headers()
        .get("retry-after")
        .and_then(|v| v.to_str().ok()?.trim().parse::<f64>().ok())
        .filter(|v| v.is_finite())
        .map(|v| v.clamp(0., 20.));
    let bytes = r.bytes().await.map_err(network)?;
    if !status.is_success() {
        *retry = after;
        let mut error = status_error(status, &url);
        if status.is_redirection() {
            if let Some(to) = location_header {
                error.1 = json!(string(&error.1).replacen(
                    "\n",
                    &format!("\nRedirect location: '{to}'\n"),
                    1
                ));
            }
        }
        return Err(error);
    }
    let mut raw = bytes;
    for encoding in encodings.iter().rev() {
        let mut decoded = Vec::new();
        match encoding.as_str() {
            "gzip" => {
                flate2::read::GzDecoder::new(&raw[..]).read_to_end(&mut decoded)?;
            }
            "deflate" => {
                if flate2::read::ZlibDecoder::new(&raw[..])
                    .read_to_end(&mut decoded)
                    .is_err()
                {
                    decoded.clear();
                    flate2::read::DeflateDecoder::new(&raw[..]).read_to_end(&mut decoded)?;
                }
            }
            _ => continue,
        }
        raw = decoded.into();
    }
    let text = String::from_utf8_lossy(&raw);
    serde_json::from_str(&text).map_err(|e| {
        let (msg, line, col) = location(&text, &e);
        let (_, pos) = navigator_core::library::json_error(&text, &e);
        bad(&format!("{msg}: line {line} column {col} (char {pos})"))
    })
}
pub async fn models(
    provider: String,
    url: String,
    key: String,
    environment: &Environment,
) -> Result<V> {
    let request = auth(
        client(30, environment)?.get(url),
        provider == "anthropic",
        &key,
    );
    send(request, &mut None)
        .await
        .map_err(|e| bad(&format!("Unable to fetch models: {}", string(&e.1))))
}
fn location(text: &str, e: &serde_json::Error) -> (&'static str, usize, usize) {
    let (msg, pos) = navigator_core::library::json_error(text, e);
    let (mut line, mut col) = (1, 1);
    for c in text.chars().take(pos) {
        if c == '\n' {
            line += 1;
            col = 1
        } else {
            col += 1
        }
    }
    (msg, line, col)
}
fn closing(rest: &str) -> bool {
    let Some(s) = rest.strip_prefix("```") else {
        return false;
    };
    let tag = |c: char| c.is_alphanumeric() || "_+#-".contains(c);
    let first = s.split('\n').next().unwrap_or("").trim_matches([' ', '\t']);
    !s.starts_with(tag) && (first.is_empty() || !first.chars().all(tag))
}
type ParseError = (&'static str, usize, usize);
fn parse(text: &str) -> std::result::Result<V, ParseError> {
    let text = text.trim();
    let err = match serde_json::from_str(text) {
        Ok(v) => return Ok(v),
        Err(e) => location(text, &e),
    };
    let normalized = text.replace("\r\n", "\n").replace('\r', "\n");
    let (_, body) = normalized.split_once("```").ok_or(err)?;
    let body = body.strip_prefix("json").unwrap_or(body).trim_start();
    if !body.match_indices("```").any(|(i, _)| closing(&body[i..])) {
        return Err(err);
    }
    let mut stream = serde_json::Deserializer::from_str(body).into_iter::<V>();
    let value = stream
        .next()
        .ok_or(("Expecting value", 1, 1))?
        .map_err(|e| location(body, &e))?;
    if !closing(body[stream.byte_offset()..].trim_start()) {
        let before = &body[..body.len() - body[stream.byte_offset()..].trim_start().len()];
        return Err((
            "Extra data",
            before.matches('\n').count() + 1,
            before.rsplit('\n').next().unwrap().chars().count() + 1,
        ));
    }
    Ok(value)
}
fn trim_middle(s: &str, n: usize) -> String {
    let len = s.chars().count();
    if len <= n {
        s.into()
    } else {
        format!(
            "{}\n...truncated middle...\n{}",
            cut(s, n / 2),
            s.chars().skip(len - n / 2).collect::<String>()
        )
    }
}
fn truncated(v: &V) -> bool {
    [&v["choices"][0], v, &v["incomplete_details"]]
        .iter()
        .any(|obj| {
            [
                "finish_reason",
                "finishReason",
                "stop_reason",
                "stopReason",
                "reason",
                "status",
            ]
            .iter()
            .any(|key| {
                matches!(
                    string(&obj[*key]).trim().to_ascii_lowercase().as_str(),
                    "length"
                        | "max_tokens"
                        | "max_output_tokens"
                        | "max_completion_tokens"
                        | "model_context_window_exceeded"
                        | "incomplete"
                        | "truncated"
                )
            })
        })
}
fn envelope(text: &str) -> Option<&str> {
    let raw = text.trim();
    let body = if raw.starts_with('{') && raw.ends_with('}') {
        raw
    } else {
        // Match the parser's support for introductory or trailing prose
        // around a fenced reply. Never accept an unclosed fence.
        let (_, inner) = raw.split_once("```")?;
        let inner = inner.strip_prefix("json").unwrap_or(inner).trim_start();
        let (end, _) = inner
            .match_indices("```")
            .find(|(i, _)| closing(&inner[*i..]) && inner[..*i].trim_end().ends_with('}'))?;
        inner[..end].trim_end()
    };
    Some(
        body.strip_prefix('{')?
            .strip_suffix('}')?
            .trim()
            .trim_end_matches(',')
            .trim_end(),
    )
}
// A format repair may escape an inner quote or a literal newline. Keep an
// independent copy of the original string to catch rewrites and omissions,
// including providers that returned no finish reason.
fn story_original(text: &str, field: &str) -> Option<String> {
    let (name, value) = envelope(text)?.split_once(':')?;
    if name.trim().trim_matches('"') != field {
        return None;
    }
    let raw = value.trim().strip_prefix('"')?.strip_suffix('"')?;
    let mut buf = String::from("\"");
    // An inner object's last quote and brace can look like the missing
    // closing delimiters of the outer response. Reject ambiguous cutoffs.
    let mut braces = 0usize;
    let mut literal_path = false;
    let mut chars = raw.char_indices().peekable();
    while let Some((i, c)) = chars.next() {
        if c.is_whitespace() || matches!(c, '"' | '\'' | '”' | '，' | '。') {
            literal_path = false;
        }
        if c == '{' {
            braces += 1;
        }
        if c == '}' {
            braces = braces.saturating_sub(1);
        }
        match c {
            '\\' => {
                let (_, next) = *chars.peek()?;
                // A raw Windows path can contain \n and \t. Decode real
                // JSON escapes elsewhere and keep unknown escapes verbatim.
                if i >= 2
                    && raw.as_bytes()[i - 1] == b':'
                    && raw.as_bytes()[i - 2].is_ascii_alphabetic()
                {
                    literal_path = next != '\\';
                }
                let unicode = next == 'u'
                    && raw
                        .as_bytes()
                        .get(i + 2..i + 6)
                        .is_some_and(|digits| digits.iter().all(u8::is_ascii_hexdigit));
                if !literal_path && (unicode || "\"\\/bfnrt".contains(next)) {
                    buf.push('\\');
                    buf.push(next);
                    chars.next();
                } else {
                    buf.push_str("\\\\");
                }
            }
            '"' => buf.push_str("\\\""),
            '\r' => buf.push_str("\\r"),
            '\n' => buf.push_str("\\n"),
            '\t' => buf.push_str("\\t"),
            _ => buf.push(c),
        }
    }
    if braces != 0 {
        return None;
    }
    buf.push('"');
    serde_json::from_str(&buf).ok()
}
fn story_content(s: &str) -> String {
    s.trim().replace("\r\n", "\n").replace(['“', '”'], "\"")
}
pub fn bounded_env(environment: &Environment, name: &str, default: usize, max: usize) -> usize {
    environment
        .var(name)
        .and_then(|v| v.trim().parse::<i64>().ok())
        .map_or(default, |n| n.clamp(1, max as i64) as usize)
}
#[derive(Clone)]
pub struct Provider {
    pub profile: V,
    tasks: V,
    token: CancellationToken,
    environment: Environment,
}
impl Provider {
    pub fn find(
        model: &V,
        id: &str,
        token: &CancellationToken,
        environment: &Environment,
    ) -> Option<Self> {
        let p = rows(&model["profiles"]).iter().find(|p| {
            p["id"] == id
                && ["api_key", "base_url", "model"]
                    .iter()
                    .all(|k| !string(&p[*k]).is_empty())
        })?;
        Some(Self {
            profile: p.clone(),
            tasks: model["task_parameters"].clone(),
            token: token.clone(),
            environment: environment.clone(),
        })
    }
    pub fn window(&self) -> usize {
        self.profile["context_window"].as_u64().unwrap_or_default() as usize
    }
    pub(super) fn output_limit(&self, task: &str, default: usize) -> u64 {
        let cap = self.profile["max_tokens"].as_u64().unwrap_or(u64::MAX);
        self.tasks[task]["max_tokens"]
            .as_u64()
            .unwrap_or(default as u64)
            .min(cap)
    }
    fn body(&self, system: &str, user: &str, task: &str, temp: V, max: usize) -> V {
        let p = &self.profile;
        let t = &self.tasks[task];
        let temperature = if t["temperature"].is_number() {
            t["temperature"].clone()
        } else {
            temp
        };
        let tokens = self.output_limit(task, max);
        let msg = json!({"role":"user","content":user});
        if p["provider_type"] == "anthropic" {
            json!({"model":p["model"],"system":system,"messages":[msg],"temperature":temperature,"max_tokens":tokens})
        } else {
            json!({"model":p["model"],"messages":[{"role":"system","content":system},msg],"temperature":temperature,"max_tokens":tokens,"response_format":{"type":"json_object"}})
        }
    }
    async fn text(&self, body: V, timeout: u64, task: &str) -> Result<String> {
        let (kind, base) = navigator_core::settings::identity(&self.profile);
        let anthropic = kind == "anthropic";
        let url = format!(
            "{base}/{}",
            if anthropic {
                "messages"
            } else {
                "chat/completions"
            }
        );
        let attempts = bounded_env(
            &self.environment,
            "COURSE_NAVIGATOR_LLM_RETRY_ATTEMPTS",
            3,
            6,
        );
        let data = Bytes::from(compact(&body));
        for attempt in 1..=attempts {
            check(&self.token)?;
            let request = auth(
                client(timeout, &self.environment)?.post(&url),
                anthropic,
                string(&self.profile["api_key"]),
            );
            let mut after = None;
            let result = tokio::select! {biased;_=self.token.cancelled()=>return Err(bad("LLM request was cancelled")),v=post_json(request,data.clone(),&mut after)=>v};
            match result {
                Ok(v) => {
                    check(&self.token)?;
                    if matches!(
                        task,
                        "high_fidelity" | "interpretation" | "outline" | "guide"
                    ) && truncated(&v)
                    {
                        return Err(bad(
                            "模型截断了学习材料，未采用残缺内容。请提高对应任务的输出上限。",
                        ));
                    }
                    if anthropic {
                        return Ok(rows(&v["content"])
                            .iter()
                            .filter(|p| p["type"].is_null() || p["type"] == "text")
                            .map(|p| string(&p["text"]))
                            .collect());
                    }
                    return v["choices"][0]["message"]["content"]
                        .as_str()
                        .map(str::to_owned)
                        .ok_or_else(|| bad("Missing model response content"));
                }
                Err(e) if attempt < attempts && e.0 == 503 => {
                    let delay = after.unwrap_or((attempt as f64 * 1.5).min(6.));
                    tokio::select! {_=self.token.cancelled()=>return Err(bad("AI task was cancelled")),_=sleep(Duration::from_secs_f64(delay))=>()}
                }
                Err(e) => return Err(e),
            }
        }
        unreachable!()
    }
    pub async fn chat(
        &self,
        system: String,
        user: String,
        task: &str,
        temp: V,
        max: usize,
        timeout: u64,
    ) -> Result<V> {
        let text = self
            .text(self.body(&system, &user, task, temp, max), timeout, task)
            .await?;
        let (msg, line, col) = match parse(&text) {
            Ok(v) => return Ok(v),
            Err(e) => e,
        };
        // A missing middle cannot be reconstructed by JSON repair. Never
        // silently save a shortened account in place of a full recap.
        const REPAIR_RESPONSE: usize = 24000;
        const REPAIR_REQUEST: usize = 12000;
        let story = match task {
            "high_fidelity" => Some("high_fidelity_text"),
            "interpretation" if system.contains("\"detailed_notes\"") => Some("detailed_notes"),
            _ => None,
        };
        if matches!(
            task,
            "high_fidelity" | "interpretation" | "outline" | "guide"
        ) && (text.chars().count() > REPAIR_RESPONSE || envelope(&text).is_none())
        {
            return Err(bad(
                "模型回复不完整或过长，无法完整修复 JSON。未采用残缺内容。",
            ));
        }
        let payload = trim_middle(&text, REPAIR_RESPONSE);
        let mut original_story = None;
        let (sys, usr, tokens) = if let Some(key) = story {
            let original = story_original(&text, key)
                .ok_or_else(|| bad("无法确认正文完整，未采用格式错误的学习材料。"))?;
            original_story = Some((key, original));
            (
                prompt!("prose_repair_system"),
                prompt!("prose_repair_user", key, payload),
                max,
            )
        } else if task.starts_with("asr") {
            let all = format!("{system}\n{user}");
            let key = if all.contains("\"background\"") {
                "background"
            } else if all.contains("\"patches\"") {
                "patches"
            } else {
                "candidates"
            };
            (
                prompt!("asr_repair_system"),
                prompt!("asr_repair_user", msg, line, col, key, payload),
                5000,
            )
        } else {
            let request = format!("SYSTEM:\n{system}\n\nUSER:\n{user}");
            let original = trim_middle(&request, REPAIR_REQUEST);
            (
                prompt!("repair_system"),
                prompt!("repair_user", msg, line, col, original, payload),
                self.profile["max_tokens"]
                    .as_u64()
                    .unwrap_or(5000)
                    .clamp(3000, 8000) as usize,
            )
        };
        let mut request = self.body(&sys, &usr, task, json!(0), tokens);
        if matches!(
            task,
            "high_fidelity" | "interpretation" | "outline" | "guide"
        ) {
            // An override for creative generation must not change the
            // deterministic repair request. Keep the original output cap.
            request["temperature"] = json!(0);
        }
        let repaired = self.text(request, timeout, task).await?;
        let fixed = parse(&repaired).map_err(|(m,l,c)|bad(&format!("模型返回了无法解析的 JSON，自动修复也失败；原始错误在 line {line}, column {col}: {msg}; 修复后错误在 line {l}, column {c}: {m}")))?;
        if let Some((field, original)) = original_story {
            if fixed[field]
                .as_str()
                .is_none_or(|s| story_content(s) != story_content(&original))
            {
                return Err(bad("修复 JSON 时正文发生变化，未采用修复结果。"));
            }
        }
        Ok(fixed)
    }
}

pub(super) async fn search(
    url: &str,
    key: &str,
    body: V,
    token: &CancellationToken,
    environment: &Environment,
) -> Result<V> {
    check(token)?;
    let req = auth(client(30, environment)?.post(url), false, key);
    let mut retry = None;
    tokio::select! {biased;_=token.cancelled()=>Err(bad("AI task was cancelled")),v=post_json(req,Bytes::from(compact(&body)),&mut retry)=>v}
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn malformed_story_with_a_path_keeps_literals() {
        for path in [
            r"C:\work\photo",
            r"C:\new\test",
            r"\d+\s+",
            r"C:\users\sample",
        ] {
            let text = format!(r#"{{"high_fidelity_text":"路径"{path}"是示例。"}}"#);
            assert_eq!(
                story_original(&text, "high_fidelity_text"),
                Some(format!("路径\"{path}\"是示例。"))
            );
        }
    }
    #[test]
    fn malformed_story_inside_a_complete_fence_keeps_the_body() {
        let raw = "说明\n```json\n{high_fidelity_text:\"举了\"例子\"。\"}\n```\n以上。";
        assert_eq!(
            story_original(raw, "high_fidelity_text").as_deref(),
            Some("举了\"例子\"。")
        );
        assert!(story_original(raw.split("}\n").next().unwrap(), "high_fidelity_text").is_none());
    }
    #[test]
    fn inner_object_end_cannot_finish_a_truncated_story() {
        let broken = r#"{"high_fidelity_text":"展示 {"key":"value"}"#;
        assert!(story_original(broken, "high_fidelity_text").is_none());
        let whole = r#"{"high_fidelity_text":"展示 {"key":"value"}"}"#;
        assert_eq!(
            story_original(whole, "high_fidelity_text").as_deref(),
            Some(r#"展示 {"key":"value"}"#)
        );
    }
    #[test]
    fn fences() {
        for s in [
            "```json\n{\"s\":\"```py\\nx```\"}\n``` Done.",
            "```{\"s\":1}```\n```python\ncode\n```",
        ] {
            assert!(parse(s).is_ok(), "{s}")
        }
        for s in [
            "```json\n{}",
            "```json\n{}\n```py\nx\n```",
            "```json\n{} ``` text\nx",
        ] {
            assert!(parse(s).is_err())
        }
        assert_eq!(
            parse("{oops").unwrap_err(),
            ("Expecting property name enclosed in double quotes", 1, 2)
        );
    }
    #[test]
    fn fence_matrix() {
        for nl in ["\n", "\r", "\r\n"] {
            for tag in ["text", " text", "c#", "python title=\"x.py\""] {
                for tail in ["", "\ntext", "\ntext\n```"] {
                    for value in [json!({"n":1}), json!(["code ```"])] {
                        let s = format!("```json{nl}{value}{nl}```{tag}{tail}");
                        assert!(parse(&s).is_err(), "{s}")
                    }
                }
                assert_eq!(
                    parse(&format!(
                        "```json{nl}{{\"a\":1}}{nl}```{tag}{nl}ignored{nl}```"
                    ))
                    .unwrap_err(),
                    ("Extra data", 2, 1)
                );
            }
            for note in [
                "a",
                "quoted \"雪\"",
                "before\n```python\nprint(1)\n```\nafter",
                "x```c# y",
            ] {
                for v in [
                    json!(note),
                    json!([note, null]),
                    json!({"notes":note,"steps":[note]}),
                    json!(17),
                    json!(false),
                ] {
                    for open in ["```", "```json"] {
                        for close in ["```", "``` Done.", "```\nNotes:\n```text\nother\n```"] {
                            let s = format!("Result{nl}{open}{nl}{v}{nl}{close}");
                            assert_eq!(parse(&s).unwrap(), v)
                        }
                    }
                }
            }
        }
    }
    #[test]
    fn parameters_and_retry() {
        let p = Provider {
            environment: Environment::default(),
            profile: json!({"max_tokens":1200}),
            tasks: json!({"guide":{"temperature":0.0,"max_tokens":2000}}),
            token: Default::default(),
        };
        let v = p.body("s", "u", "guide", json!(0.2), 300);
        assert_eq!(v["max_tokens"], 1200);
        assert_eq!(v["temperature"], 0.0);
        for code in [408, 409, 425, 429, 500, 502, 503, 504, 400, 403, 404, 501] {
            assert_eq!(
                status_error(StatusCode::from_u16(code).unwrap(), "example").0 == 503,
                !matches!(code, 400 | 403 | 404 | 501)
            )
        }
    }
    #[tokio::test]
    async fn pre_cancel() {
        let token = CancellationToken::new();
        token.cancel();
        let p = Provider {
            environment: Environment::default(),
            profile: V::Null,
            tasks: V::Null,
            token,
        };
        assert!(p.text(V::Null, 60, "high_fidelity").await.is_err())
    }
}
