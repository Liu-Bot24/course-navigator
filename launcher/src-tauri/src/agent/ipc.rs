//! Local IPC between the signed launcher and its on-demand stdio entry point.
//! No HTTP API. No network-facing listener. A stale port by itself cannot
//! elicit a course, an application, or a durable profile credential.
use super::*;
use navigator_core::{id, library::private_text};
use serde::{Deserialize, Serialize};
use std::{io, net::Ipv4Addr, time::Duration};
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    net::{TcpListener, TcpStream},
    time::timeout,
};

const DISCONNECTED: &str = "课程导航启动器未连接。请打开与此 Agent 配对的启动器，然后重试。";
pub(super) const MAX: usize = 1_048_576;
const ENDPOINT: &str = "launcher.json";

#[derive(Clone, Serialize, Deserialize)]
pub(super) struct Endpoint {
    port: u16,
    request: String,
    response: String,
}

pub(super) async fn bind(dir: &Path) -> Result<(TcpListener, Endpoint), String> {
    pairing::directory(dir)?;
    let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0))
        .await
        .map_err(|_| "无法建立本机 Agent 通道。")?;
    let address = Endpoint {
        port: listener.local_addr().map_err(|_| DISCONNECTED)?.port(),
        request: id(),
        response: id(),
    };
    private_text(
        &dir.join(ENDPOINT),
        &serde_json::to_string(&address).unwrap(),
    )
    .map_err(|_| "无法保存本机 Agent 连接信息。")?;
    Ok((listener, address))
}
async fn write_frame(stream: &mut TcpStream, v: &V) -> io::Result<()> {
    let bytes = serde_json::to_vec(v)?;
    if bytes.len() > MAX {
        return Err(io::ErrorKind::InvalidData.into());
    }
    stream.write_u32(bytes.len() as u32).await?;
    stream.write_all(&bytes).await
}
async fn read_frame(stream: &mut TcpStream) -> io::Result<V> {
    let len = stream.read_u32().await? as usize;
    if len > MAX {
        return Err(io::ErrorKind::InvalidData.into());
    }
    let mut frame = vec![0; len];
    stream.read_exact(&mut frame).await?;
    Ok(serde_json::from_slice(&frame)?)
}

pub(super) async fn serve<F, Fut>(
    mut stream: TcpStream,
    ep: Endpoint,
    dispatch: F,
) -> io::Result<()>
where
    F: FnOnce(V) -> Fut,
    Fut: std::future::Future<Output = Result<V, String>>,
{
    let request = timeout(Duration::from_secs(5), async {
        let mut proof = [0; 32];
        stream.read_exact(&mut proof).await?;
        if proof != ep.request.as_bytes() {
            return Err(io::ErrorKind::PermissionDenied.into());
        }
        stream.write_all(ep.response.as_bytes()).await?;
        read_frame(&mut stream).await
    })
    .await??;
    let reply = match dispatch(request).await {
        Ok(value) => json!({"ok":value}),
        Err(e) => json!({"error":e}),
    };
    timeout(Duration::from_secs(5), write_frame(&mut stream, &reply)).await?
}

pub(super) async fn send(dir: &Path, request: V) -> Result<V, String> {
    let ep: Endpoint = std::fs::read(dir.join(ENDPOINT))
        .ok()
        .and_then(|b| serde_json::from_slice(&b).ok())
        .ok_or(DISCONNECTED)?;
    if !pairing::valid_id(&ep.request) || !pairing::valid_id(&ep.response) {
        return Err(DISCONNECTED.into());
    }
    let reply = timeout(Duration::from_secs(38), async {
        let mut stream = TcpStream::connect((Ipv4Addr::LOCALHOST, ep.port)).await?;
        stream.write_all(ep.request.as_bytes()).await?;
        let mut proof = [0; 32];
        stream.read_exact(&mut proof).await?;
        if proof != ep.response.as_bytes() {
            return Err(io::ErrorKind::PermissionDenied.into());
        }
        write_frame(&mut stream, &request).await?;
        read_frame(&mut stream).await
    })
    .await
    .map_err(|_| "连接超时，请查看任务状态后再继续。")?
    .map_err(|_| DISCONNECTED)?;
    if let Some(v) = reply.get("ok") {
        Ok(v.clone())
    } else {
        Err(reply["error"].as_str().unwrap_or(DISCONNECTED).to_owned())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[tokio::test]
    async fn untrusted_listener_never_gets_payload() {
        let dir = tempfile::tempdir().unwrap();
        let (listener, _) = bind(dir.path()).await.unwrap();
        let task = tokio::spawn(async move {
            let (mut socket, _) = listener.accept().await.unwrap();
            let mut buf = [0u8; 32];
            socket.read_exact(&mut buf).await.unwrap();
            socket.write_all(&[0; 32]).await.unwrap();
            assert_eq!(socket.read(&mut buf).await.unwrap(), 0);
        });
        assert!(send(dir.path(), json!({"name":"fixture"})).await.is_err());
        task.await.unwrap();
    }
}
