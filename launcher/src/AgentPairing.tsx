import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { Check, Copy, Link2, ShieldCheck, X } from "lucide-react";
import { useCallback, useEffect, useRef, useState } from "react";
import "./agent.css";

type Request = { profile: string; name: string; code: string; seconds: number };
type Grant = { profile: string; name: string; replace: boolean; approved: string };
type Panel = { pending: Request[]; paired: Grant[]; inviteSeconds: number };
const message = (e: unknown) => typeof e === "string" ? e : "无法读取连接，请重新打开启动器。";

function Applicant({ request, disabled, onDecision }: {
  request: Request; disabled: boolean; onDecision: (approve: boolean, replace: boolean) => void;
}) {
  const [replace, setReplace] = useState(false);
  return <li className="agent-application">
    <div className="agent-identity">
      <strong dir="auto">{request.name}</strong>
      <span>核对码 <code>{request.code}</code></span>
    </div>
    <label><input type="checkbox" checked={replace} disabled={disabled} onChange={e => setReplace(e.target.checked)}/>
      允许按要求重做已有材料</label>
    <div className="agent-actions">
      <small>约 {Math.max(1, Math.ceil(request.seconds / 60))} 分钟后失效</small>
      <button disabled={disabled} onClick={() => onDecision(false, false)}>拒绝</button>
      <button className="agent-primary" disabled={disabled} onClick={() => onDecision(true, replace)}>批准连接</button>
    </div>
  </li>;
}

export function AgentPairing({ nas }: { nas: boolean }) {
  const dialog = useRef<HTMLDialogElement>(null);
  const promptText = useRef<HTMLTextAreaElement>(null);
  const revision = useRef(0);
  const [panel, setPanel] = useState<Panel>({ pending: [], paired: [], inviteSeconds: 0 });
  const [prompt, setPrompt] = useState("");
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState("");
  const [status, setStatus] = useState("");
  const [confirm, setConfirm] = useState("");
  const refresh = useCallback(async () => {
    const current = ++revision.current;
    try {
      const latest = await invoke<Panel>("agent_panel");
      if (revision.current !== current) return;
      setPanel(latest);
      if (!latest.inviteSeconds) setPrompt("");
    } catch (e) {
      if (revision.current === current) setError(message(e));
    }
  }, []);
  useEffect(() => {
    const unregister = listen("agent-requested", () => {setStatus(""); void refresh()});
    return () => {revision.current++; void unregister.then(unlisten => unlisten())};
  }, [refresh]);
  useEffect(() => {
    if (!panel.inviteSeconds && !panel.pending.length) return;
    const timer = window.setTimeout(() => void refresh(), 10000);
    return () => window.clearTimeout(timer);
  }, [panel, refresh]);

  async function act(task: () => Promise<string>) {
    if (busy) return;
    setBusy(true); setError(""); setStatus("");
    try { setStatus(await task()) }
    catch (e) { setError(message(e)) }
    finally { setBusy(false); await refresh() }
  }

  async function copy() {
    const invitation = prompt ? Promise.resolve(prompt) : invoke<string>("agent_invite");
    // Request the write inside the click gesture, before the native response.
    // WebKit otherwise drops transient activation across the await.
    let write: Promise<boolean> | undefined;
    if (navigator.clipboard?.write && typeof ClipboardItem !== "undefined") {
      try {
        const contents = invitation.then(text => new Blob([text], {type: "text/plain"}));
        write = navigator.clipboard.write([new ClipboardItem({"text/plain": contents})]).then(() => true, () => false);
      } catch { /* Fall back to writeText or user selection. */ }
    }
    const text = await invitation;
    setPrompt(text);
    try {
      if (!(await write)) await navigator.clipboard.writeText(text);
      return "已复制，发给这台电脑上的 Agent。";
    } catch {
      // WebKit can require a new user gesture after a native command.
      requestAnimationFrame(() => promptText.current?.select());
      return "请复制下方的完整提示词，发给这台电脑上的 Agent。";
    }
  }

  const count = panel.pending.length;
  return <>
    <button type="button" className="source-preferences agent-open" aria-haspopup="dialog" onClick={() => {
      setError(""); setStatus(""); setConfirm(""); dialog.current?.showModal(); void refresh();
    }}><Link2 size={17}/>连接 Agent{count > 0 && <b aria-label={count + " 个申请待批准"}>{count}</b>}</button>
    <dialog className="source-options agent-panel" ref={dialog} aria-labelledby="agent-title">
      <header>
        <h2 id="agent-title">连接 Agent</h2>
        <button type="button" className="icon-button" aria-label="关闭连接面板" onClick={() => dialog.current?.close()}><X size={18}/></button>
      </header>
      <p className="agent-description">把邀请发给本机的 AI 助手。它会报上名字，等你批准后就能用自己的模型生成学习地图。</p>
      <div className="agent-permissions">
        <ShieldCheck size={18}/><div>
          <strong>当前为{nas ? " NAS 中心库" : "本机库"}，切换来源后授权随之切换</strong>
          <p>可查看课程目录，读取任务所需的字幕和材料。内容可能发给 Agent 使用的模型。默认只补缺失内容。</p>
        </div>
      </div>
      {count > 0 && <section aria-labelledby="agent-pending">
        <h3 id="agent-pending">待批准</h3>
        <p>名称由 Agent 自报。请核对它返回的六位码，确认一致再批准。</p>
        <ul>{panel.pending.map(r => <Applicant key={r.profile} request={r} disabled={busy}
          onDecision={(approve, replace) => void act(async () => {
            await invoke("agent_decide", {profile: r.profile, approve, replace});
            return approve ? "连接已批准。可以请 Agent 查找尚未生成学习地图的课了。" : "已拒绝申请。";
          })}/>)}</ul>
      </section>}
      <div className="agent-invite">
        <button type="button" className={count ? "" : "agent-primary"} disabled={busy} onClick={() => void act(copy)}>
          <Copy size={16}/>{prompt ? "再次复制" : "复制配对提示词"}
        </button>
        <small>{prompt ? "等待申请，约 " + Math.max(1, Math.ceil(panel.inviteSeconds / 60)) + " 分钟内有效" : "每次邀请仅限一次申请，10 分钟内有效"}</small>
      </div>
      <div role="status" className="agent-feedback">{status && <><Check size={16}/>{status}</>}</div>
      {error && <p role="alert">{error}</p>}
      {prompt && <textarea ref={promptText} readOnly aria-label="配对提示词" value={prompt} onFocus={e => e.currentTarget.select()}/>}
      {panel.paired.length > 0 && <section aria-labelledby="agent-paired">
        <h3 id="agent-paired">已连接</h3>
        <ul>{panel.paired.map(g => <li className="agent-grant" key={g.profile}>
          <div><strong dir="auto">{g.name}</strong>
            <p>{g.replace ? "可重做已有材料" : "只补缺失内容"} · {new Date(g.approved).toLocaleDateString("zh-CN")} 批准</p>
          </div>
          {confirm === g.profile ? <div className="agent-actions">
            <button onClick={() => setConfirm("")}>取消</button>
            <button className="agent-danger" disabled={busy} onClick={() => void act(async () => {
              await invoke("agent_revoke", {profile: g.profile});
              setConfirm("");
              return "已撤销。再次连接需重新申请。";
            })}>确认撤销</button>
          </div> : <button disabled={busy} onClick={() => setConfirm(g.profile)}>撤销连接</button>}
        </li>)}</ul>
      </section>}
    </dialog>
  </>;
}
