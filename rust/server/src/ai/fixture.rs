//! Test-only bridge to the original tests' injected generator callbacks. No
//! application handler runs on the other end. Drafts, job state and commits
//! stay in the same Rust paths as normal requests.
use super::*;
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
pub(super) fn port() -> Option<u16> {
    fake::runner()?.values["callback_port"]
        .as_u64()
        .and_then(|v| u16::try_from(v).ok())
}
impl Run<'_> {
    pub(super) async fn callback(&self, port: u16, which: &str, draft: &mut V) -> Result<V> {
        let stream = tokio::net::TcpStream::connect((std::net::Ipv4Addr::LOCALHOST, port)).await?;
        let (read, mut write) = stream.into_split();
        let mut lines = BufReader::new(read).lines();
        let mut context = asr::context(&self.item);
        context["user_context"] = json!(string(&self.req["user_context"]).trim());
        let model = Provider::find(
            &self.model,
            string(&self.req["model_id"]),
            &self.token,
            &self.service.environment(),
        )
        .map(|p| p.profile["model"].clone());
        let input = json!({"which":which,"title":self.title(),"metadata":self.item["metadata"],"transcript":if self.req["transcript"].is_null(){&self.item["transcript"]}else{&self.req["transcript"]},"model":model,"context":context,"req":self.req});
        write.write_all(format!("{input}\n").as_bytes()).await?;
        while let Some(line) = lines.next_line().await? {
            let event: V = serde_json::from_str(&line).map_err(|_| bad("Invalid fixture event"))?;
            let v = &event[1];
            match string(&event[0]) {
                "cancel" => {}
                "error" => return Err(bad(string(v))),
                "result" => return Ok(v.clone()),
                "progress" => self.progress(num(&v[1]) as u8, string(&v[0]), string(&v[2]))?,
                "partial_study" => {
                    *draft = study::merge(draft, v.clone());
                    self.publish(draft)?
                }
                field => {
                    draft[field] = v.clone();
                    self.publish(draft)?
                }
            }
            write
                .write_all(if self.token.is_cancelled() {
                    b"1\n"
                } else {
                    b"0\n"
                })
                .await?;
        }
        Err(bad("Fixture closed"))
    }
}
