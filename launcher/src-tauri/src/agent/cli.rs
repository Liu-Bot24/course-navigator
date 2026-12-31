use super::*;
use std::{
    ffi::OsString,
    io::{self, BufRead, Read, Write},
};

fn executable(exe: &Path) -> Result<&str, String> {
    exe.to_str()
        .filter(|s| !s.chars().any(char::is_control))
        .ok_or_else(|| "启动器路径无法安全放入邀请。".into())
}
pub(super) fn prompt(exe: &Path, nonce: &str) -> Result<String, String> {
    let exe = executable(exe)?;
    #[cfg(windows)]
    let (shell, cmd) = (
        "PowerShell 7",
        format!(
            "& '{}' --pair-agent {nonce} '你的名称' | Out-String",
            exe.replace('\'', "''")
        ),
    );
    #[cfg(not(windows))]
    let (shell, cmd) = (
        "终端",
        format!(
            "'{}' --pair-agent {nonce} '你的名称'",
            exe.replace('\'', "'\\''")
        ),
    );
    Ok(format!("请将你自己连接到这台电脑的 Course Navigator。用你的真实客户端名称替换“你的名称”，只在本机用 {shell} 执行一次下方命令。\n\n{cmd}\n\n把申请返回的名称和核对码告诉我，等我在课程导航启动器批准。仅为你当前的客户端登记返回的 MCP stdio 配置，保留已有配置。通过 course_connection 确认连接。若你不支持登记 MCP，可用返回的命令行入口。不要查找密钥、修改其他客户端、读取课程或开始生成。"))
}

pub(super) async fn call(dir: &Path, profile: &str, name: &str, args: V) -> Result<V, String> {
    protocol::validate(name, &args)?;
    let key = pairing::credential(dir, profile)?;
    ipc::send(
        dir,
        json!({"op":"tool","profile":profile,"credential":key,"tool":name,"args":args}),
    )
    .await
}

pub(super) async fn pair(dir: &Path, exe: &Path, nonce: &str, name: &str) -> Result<V, String> {
    let command = executable(exe)?;
    if !pairing::valid_id(nonce) {
        return Err("无效邀请，请重新复制。".into());
    }
    let mut v = ipc::send(dir, json!({"op":"pair","invitation":nonce,"name":name})).await?;
    let profile = string(&v["profile"]).to_string();
    v["mcpServers"] = json!({"course-navigator":{"command":command,"args":["--mcp",profile]}});
    v["cli"] = json!({"command":command,"status":["--agent-status",profile],"tools":["--agent-tools"],
        "call":["--agent-tool",profile,"<tool_name>"],"input":"Write one UTF-8 JSON object to stdin, then close stdin."});
    v["next"]=json!("Show the user your name and matching code. Wait for approval in the launcher. Register only this MCP server in the current client and verify course_connection. If MCP is unavailable, use cli. No other action until requested.");
    Ok(v)
}

fn line(out: &mut impl Write, value: &V) -> io::Result<()> {
    serde_json::to_writer(&mut *out, value)?;
    out.write_all(b"\n")?;
    out.flush()
}
async fn serve(
    dir: &Path,
    profile: &str,
    mut input: impl BufRead,
    mut out: impl Write,
) -> io::Result<()> {
    let mut rpc = protocol::Protocol::default();
    let mut buf = vec![];
    loop {
        buf.clear();
        if input
            .by_ref()
            .take((ipc::MAX + 1) as u64)
            .read_until(b'\n', &mut buf)?
            == 0
        {
            return Ok(());
        }
        if buf.len() > ipc::MAX {
            if buf.last() != Some(&b'\n') {
                input.skip_until(b'\n')?;
            }
            line(&mut out, &protocol::parse_error())?;
            continue;
        }
        if buf.iter().all(u8::is_ascii_whitespace) {
            continue;
        }
        let result = match serde_json::from_slice(&buf) {
            Ok(v) => rpc.respond(dir, profile, v).await,
            Err(_) => Some(protocol::parse_error()),
        };
        if let Some(value) = result {
            line(&mut out, &value)?
        }
    }
}

async fn execute(dir: &Path, args: &[&str]) -> Result<Option<V>, String> {
    let result = match args {
        ["--pair-agent", nonce, name] => {
            pair(
                dir,
                &std::env::current_exe().map_err(|_| "无法定位启动器。")?,
                nonce,
                name,
            )
            .await?
        }
        ["--agent-status", profile] => call(dir, profile, "course_connection", json!({})).await?,
        ["--agent-tools"] => protocol::catalog(),
        ["--agent-tool", profile, name] => {
            let mut buf = vec![];
            io::stdin()
                .take((ipc::MAX + 1) as u64)
                .read_to_end(&mut buf)
                .map_err(|_| "无法读取参数。")?;
            if buf.len() > ipc::MAX {
                return Err("输入过长。".into());
            }
            let value = if buf.iter().all(u8::is_ascii_whitespace) {
                json!({})
            } else {
                serde_json::from_slice(&buf)
                    .map_err(|_| "请在标准输入中传入一个 UTF-8 JSON 对象。")?
            };
            call(dir, profile, name, value).await?
        }
        ["--mcp", profile] if pairing::valid_id(profile) => {
            serve(dir, profile, io::stdin().lock(), io::stdout().lock())
                .await
                .map_err(|_| "标准输入输出已断开。")?;
            return Ok(None);
        }
        _ => return Err("请从课程导航启动器复制有效的 Agent 邀请。".into()),
    };
    Ok(Some(result))
}

pub fn command(args: &[OsString]) -> Option<i32> {
    let verb = args.get(1)?.to_str()?;
    if !matches!(
        verb,
        "--mcp" | "--pair-agent" | "--agent-status" | "--agent-tools" | "--agent-tool"
    ) {
        return None;
    }
    let args: Vec<_> = args[1..]
        .iter()
        .map(|s| s.to_str().unwrap_or_default())
        .collect();
    let runtime = match tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
    {
        Ok(rt) => rt,
        Err(_) => return Some(1),
    };
    Some(match runtime.block_on(execute(&directory(), &args)) {
        Ok(Some(value)) => {
            if line(&mut io::stdout().lock(), &value).is_ok() {
                0
            } else {
                1
            }
        }
        Ok(None) => 0,
        Err(message) => {
            if verb != "--mcp" {
                let _ = line(&mut io::stdout().lock(), &json!({"error":message}));
            }
            1
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    #[tokio::test]
    async fn stdio_recovers_from_invalid_input() {
        let dir = tempfile::tempdir().unwrap();
        let mut input = vec![b'a'; ipc::MAX + 10];
        input.extend_from_slice(b"\ninvalid\n{\"jsonrpc\":\"2.0\",\"id\":1,\"method\":\"initialize\",\"params\":{\"protocolVersion\":\"2025-11-25\"}}\n");
        let mut output = vec![];
        serve(dir.path(), &navigator_core::id(), &input[..], &mut output)
            .await
            .unwrap();
        let replies: Vec<V> = String::from_utf8(output)
            .unwrap()
            .lines()
            .map(|s| serde_json::from_str(s).unwrap())
            .collect();
        assert_eq!(replies.len(), 3);
        assert_eq!(replies[2]["result"]["protocolVersion"], "2025-11-25");
    }
}
