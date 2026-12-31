import { invoke } from "@tauri-apps/api/core";
import { createContext, useEffect, useRef, useState, type ReactNode } from "react";
import { ArrowUpRight, CheckCircle2, HardDrive, Laptop, Settings2, Server, ShieldCheck, AudioLines, X } from "lucide-react";
import { CenterSync } from "./CenterSync";
import { AgentPairing } from "./AgentPairing";
import "./source.css";

type Source = {enabled:boolean; nas:boolean; address:string; configured:boolean; pinned:boolean};
const local:Source = {enabled:false,nas:false,address:"",configured:false,pinned:false};
export const NasEnabled = createContext(false);
const desktop = () => typeof window!=="undefined" && "__TAURI_INTERNALS__" in window;
const message = (e:unknown) => typeof e==="string"?e:"无法连接，请检查 NAS 地址和访问权限。";

export function SourceSelector({children}:{children:ReactNode}) {
  const [source,setSource]=useState<Source|null>(()=>desktop()?null:local);
  const [error,setError]=useState("");
  const [busy,setBusy]=useState(false);
  const settings=useRef<HTMLDialogElement>(null);
  useEffect(()=>{
    let mounted=true;
    if(desktop())void invoke<Source>("get_source").then(s=>{if(mounted)setSource(s)}).catch(e=>{if(mounted)setError(message(e))});
    return ()=>{mounted=false};
  },[]);
  async function select(nas:boolean, enabled?:boolean){
    if((enabled===undefined && source?.nas===nas)||busy)return;
    setBusy(true);setError("");
    try{
      const next=await invoke<Source>("save_source",{nas,enabled});
      setSource(next);
      if(settings.current?.open) settings.current.close();
    }
    catch(e){setError(message(e))}
    finally{setBusy(false)}
  }
  if(!source)return <main className="launcher-shell"><p role="status">{error||"正在读取课程来源…"}</p>
    {error&&<button className="chip-action" onClick={()=>void select(false)}>使用本机</button>}</main>;
  return <NasEnabled.Provider value={source.enabled}>
    <div className="source-header">
      {source.enabled && <div className="source-switch" role="group" aria-label="课程来源">
        <span>课程来源</span>
        <button disabled={busy} aria-pressed={!source.nas} onClick={()=>void select(false)}><Laptop size={16}/>本机</button>
        <button disabled={busy} aria-pressed={source.nas} onClick={()=>void select(true)}><Server size={16}/>NAS</button>
      </div>}
      {error&&<span role="alert">{error}</span>}
      {desktop() && <AgentPairing nas={source.nas}/>}
      <button type="button" className="source-preferences" disabled={busy} onClick={()=>{setError("");settings.current?.showModal()}}>
        <Settings2 size={16}/>启动器设置
      </button>
    </div>
    <dialog className="source-options" ref={settings} aria-labelledby="source-options-title">
      <header><h2 id="source-options-title">启动器设置</h2>
        <button type="button" className="icon-button" aria-label="关闭设置" onClick={()=>settings.current?.close()}><X size={18}/></button>
      </header>
      <div className="source-option">
        <div>
          <strong>启用 NAS</strong>
          <p id="nas-help">{source.enabled
            ? "关闭后将切回本机并断开 NAS，保留连接设置和同步选择。"
            : "开启后可切换到 NAS 中心库，也可以在本机选择要同步的课程。"}</p>
        </div>
        <button type="button" role="switch" aria-label="启用 NAS" aria-describedby="nas-help" aria-checked={source.enabled}
          disabled={busy} onClick={()=>void select(false,!source.enabled)}><span/></button>
      </div>
      {error&&<p role="alert">{error}</p>}
    </dialog>
    {source.enabled && source.nas?<ConnectionPanel source={source} update={setSource}/>:children}
  </NasEnabled.Provider>;
}

function ConnectionPanel({source,update}:{source:Source;update:(v:Source)=>void}){
  const [editing,setEditing]=useState(!source.configured);
  const [address,setAddress]=useState(source.address);
  const [key,setKey]=useState("");
  const [certificate,setCertificate]=useState<string|null>(null);
  const [file,setFile]=useState("");
  const [pending,setPending]=useState(false);
  const [online,setOnline]=useState<boolean|null>(null);
  const [notice,setNotice]=useState("");
  useEffect(()=>{
    let live=true;
    if(source.configured){
      setOnline(null);
      void invoke("connect_nas",{open:false}).then(()=>{if(live)setOnline(true)}).catch(e=>{if(live){setOnline(false);setNotice(message(e))}});
    }
    return ()=>{live=false};
  },[source]);
  function reset(){setEditing(false);setKey("");setFile("");setAddress(source.address);setCertificate(null);setNotice("")}
  async function connect(edit:boolean) {
    setPending(true);setNotice("");
    try{
      if(edit){
        const next=await invoke<Source>("save_source",{nas:true,address,key,certificate});
        update(next);reset();setAddress(next.address);setNotice("连接已验证并保存。");
      }else{
        await invoke("connect_nas",{open:true});setOnline(true);
      }
    }catch(e){setNotice(message(e));if(!edit)setOnline(false)}
    finally{setPending(false)}
  }
  const status=!source.configured?"待配置":online===null?"检查中":online?"已连接":"未连接";
  return <main className="launcher-shell nas-shell" aria-label="Course Navigator">
    <section className="hero-panel">
      <div className="hero-content">
        <p className="brand-line">Course Navigator</p>
        <h1>NAS 中心库</h1>
        <p className="hero-copy">新课程、字幕和学习资料直接保存在 NAS 上。</p>
        <div className="hero-actions">
          <button disabled={!source.configured||pending} onClick={()=>void connect(false)}>
            <ArrowUpRight size={20}/>{pending?"正在连接…":"打开课程库"}
          </button>
          <button onClick={()=>setEditing(true)} disabled={pending||editing}><Settings2 size={18}/>连接设置</button>
        </div>
        {notice&&!editing&&<p className="status-message" role="status">{notice}</p>}
      </div>
      <div className={"status-orb nas-status"+(online?" status-orb-running":"")}>
        <Server size={40}/><span role="status">{status}</span>
      </div>
    </section>
    {editing?<form className="config-panel nas-form" onSubmit={e=>{e.preventDefault();void connect(true)}}>
      <header><h2>连接 NAS</h2>{source.configured&&<button type="button" className="icon-button" aria-label="取消编辑" onClick={reset}><X size={18}/></button>}</header>
      <label>服务地址<input type="url" required placeholder="https://nas.local:15173" value={address} onChange={e=>setAddress(e.target.value)}/></label>
      <label>访问密钥<input type="password" autoComplete="off" required={!source.configured||source.address!==address} placeholder={source.configured?"留空保留已保存的密钥":"NAS 服务的访问密钥"} value={key} onChange={e=>setKey(e.target.value)}/></label>
      <div className="nas-cert">
        <label>信任证书<input type="file" accept=".pem,.crt" onChange={async e=>{
          const f=e.target.files?.[0];if(!f)return;
          if(f.size>65536){setNotice("仅支持 PEM 格式的公开证书。");return}
          const pem=await f.text();
          if(!pem.trim().startsWith("-----BEGIN CERTIFICATE-----")||pem.includes("PRIVATE KEY")){setNotice("仅支持 PEM 格式的公开证书。");return}
          setFile(f.name);setCertificate(pem);setNotice("");
        }}/></label>
        <span>{file||(source.pinned&&source.address===address&&certificate===null?"已保存私有 CA 证书":"使用系统信任的证书")}</span>
        {(file||source.pinned)&&<button type="button" className="chip-action" onClick={()=>{setFile("");setCertificate("")}}>改用系统证书</button>}
      </div>
      <footer><button type="submit" disabled={pending} className="chip-action"><CheckCircle2 size={16}/>{pending?"正在验证…":"验证并保存"}</button><span role="status">{notice}</span></footer>
    </form>:<section className="config-panel nas-info">
      <div><ShieldCheck/><span><strong>{source.address}</strong><small>在课程库内打开设置，可管理 NAS 的模型和转写接口。</small></span></div>
      <div><AudioLines/><span><strong>默认用电脑转写</strong><small>启动器打开时自动连接。首次转写会下载约 148 MB 的模型。想用接口，可在网页的「字幕来源」中选择「ASR 接口」。</small></span></div>
      <div><HardDrive/><span><strong>本机课程保持独立</strong><small>仅在手动同步时比较本机与中心库。切回本机即可离线使用。</small></span>
      <CenterSync running={false} workspace="" manualOnly/></div>
    </section>}
  </main>;
}
