import { useEffect, useRef, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { FolderOpen, RefreshCw, X } from "lucide-react";
import { chooseWorkspaceDirectory } from "./api";
import "./center.css";

type Location = {share:string; directory:string};
type Action = "up" | "down" | "same" | "removed" | "conflict";
type Part = { action: Action; muted:boolean; known:boolean; local:boolean; remote:boolean };
export type Row = {id:string; title:string; album:string; parts:Record<string,Part>; changed:boolean; ask:boolean; skipped:boolean; bytes:number; revision:string};
type Stats = {uploaded:number; downloaded:number};
type Plan = {rows: Row[]; workspace:string; center:string; disabled:boolean; empty:boolean; completed?:Stats};
type Direction = "ignore" | "up" | "down" | "same" | "decide";
type Selection = Record<string,Direction>;
type Choices = Record<string,Selection>;
const labels: Record<string,string> = {info:"课程信息",captions:"字幕",translation:"译文",study:"学习资料",video:"视频"};
const directions = {up:"上传",down:"下载",same:"一致",conflict:"两端有改动",removed:"一侧已移除"};
const resultText = (r:Stats) => '已上传 ' + r.uploaded + ' 项，下载 ' + r.downloaded + ' 项';
const description = (error:unknown) => typeof error==="string" ? error : "中心库暂不可用，本地课程不受影响。";

export function defaults(row:Row, restore=false):Selection {
  return Object.fromEntries(Object.entries(row.parts).map(([name,p])=>[
    name, !restore && (row.skipped || p.muted) ? "ignore" :
    p.action==="conflict" || p.action==="removed" ? "decide" : p.action,
  ]));
}

export function pick(row:Row, state:Selection, key:string, value:Direction):Selection {
  const next = {...state,[key]:value};
  const info = row.parts.info;
  if (!info.local || !info.remote) {
    if (key==="info" && value==="ignore") return Object.fromEntries(Object.keys(next).map(k=>[k,"ignore"]));
    if (value!=="ignore" && key!=="info") next.info = info.local?"up":"down";
  }
  return next;
}

export function requestChoices(rows:Row[], choices:Choices){
  return Object.fromEntries(rows.map(r=>{
    const parts=choices[r.id]??defaults(r);
    return [r.id,{parts, revision:r.revision, skip:Object.values(parts).every(v=>v==="ignore")}];
  }));
}

function SelectRow({ row, value, change }:{row:Row;value:Selection;change:(sel:Selection)=>void}){
  const enabled=Object.values(value).some(v=>v!=="ignore");
  return <div className={"cn-row"+(enabled?"":" cn-muted")}>
    <label className="cn-title">
      <input type="checkbox" checked={enabled} onChange={e=>change(e.target.checked?defaults(row,true):Object.fromEntries(Object.keys(row.parts).map(k=>[k,"ignore"])))} />
      <span><strong>{row.title}</strong><small>{[row.album,row.skipped?"已忽略":!row.changed?"已一致":null].filter(Boolean).join(" · ")}</small></span>
    </label>
    <div className="cn-parts">
      {Object.entries(row.parts).map(([k,p])=>{
        const special=p.action==="conflict"||p.action==="removed";
        const label=row.id==="@library"?"排序":labels[k];
        return <label key={k} className={special && value[k]!=="ignore"?"cn-conflict":""}>
          <span>{label}{k==="video" && row.bytes>0 && p.action!=="same" ? ' '+(row.bytes/1048576).toFixed(0)+' MB':""}</span>
          <select aria-label={row.title+" · "+label} value={value[k]} onChange={e=>change(pick(row,value,k,e.target.value as Direction))}>
            {special && <option value="decide">{directions[p.action]}</option>}
            {p.action==="same" ? <option value="same">跟随变化</option>:<>
              {p.local && <option value="up">{special?"保留本机":"↑ 上传"}</option>}
              {p.remote && <option value="down">{special?"保留中心":"↓ 下载"}</option>}
            </>}
            <option value="ignore">不同步</option>
          </select>
        </label>;
      })}
    </div>
  </div>;
}

export function CenterSync({ running, workspace, manualOnly=false }:{ running:boolean; workspace:string; manualOnly?:boolean }) {
  const [open,setOpen]=useState(false);
  const [manual,setManual]=useState(false);
  const [location,setLocation]=useState<Location|null>(null);
  const [edit,setEdit]=useState(false);
  const [draft,setDraft]=useState<Location>({share:"",directory:"Course Navigator"});
  const [plan,setPlan]=useState<Plan|null>(null);
  const [busy,setBusy]=useState("");
  const [message,setMessage]=useState("");
  const [choices,setChoices]=useState<Choices>({});
  const [query,setQuery]=useState("");
  const [filter,setFilter]=useState("changes");
  const [page,setPage]=useState(0);
  const [muted,setMuted]=useState(false);
  const dialog=useRef<HTMLDialogElement>(null);
  const working=useRef(false);
  const visible=useRef(false);
  const previous=useRef("");
  const isDesktop=typeof window!=="undefined" && "__TAURI_INTERNALS__" in window;
  const show=(value:boolean)=>{visible.current=value;setOpen(value)};
  useEffect(()=>{
    const d=dialog.current;
    if (open && d && !d.open) d.showModal();
    if (!open && d?.open) d.close();
  },[open]);
  useEffect(()=>{
    if(!isDesktop)return;
    const sub=listen<{done:number;total:number}>("center-progress",e=>{
      if(working.current)setBusy('正在同步 '+e.payload.done+' / '+e.payload.total);
    });
    return ()=>{void sub.then(f=>f())};
  },[isDesktop]);

  async function check(byHand:boolean){
    if(working.current || (!byHand&&visible.current))return;
    working.current=true;
    setManual(byHand);setMessage("");setBusy("正在比较课程…");setPlan(null);
    if(byHand)show(true);
    try{
      const current=await invoke<{location:Location;disabled:boolean}|null>("center_location");
      setLocation(current?.location??null);
      setMuted(!!current?.disabled);
      if(current)setDraft(current.location);
      setEdit(!current);
      if(!current || (!byHand&&current.disabled))return;
      const data=await invoke<Plan|null>("center_plan",{manual:byHand});
      if(!data)return;
      setMessage(data.completed?resultText(data.completed):"");
      if(!byHand&&!data.rows.length)return;
      setPlan(data);setChoices({});setQuery("");setPage(0);
      setFilter(data.rows.some(r=>r.changed)?"changes":"all");
      show(true);
    }catch(error){
      setMessage(description(error));
    }finally{
      working.current=false;setBusy("");
    }
  }

  useEffect(()=>{
    if(manualOnly||!isDesktop||!workspace)return;
    const key=workspace+(running?"|running":"|idle");
    if(previous.current===key)return;
    const shouldCheck=previous.current==="" || running || !previous.current.startsWith(workspace+"|");
    previous.current=key;
    if(shouldCheck)void check(false);
  },[workspace,running,isDesktop,manualOnly]);

  async function configure(value:Location|null){
    if(working.current)return;
    setBusy("正在检查共享目录…");working.current=true;
    try{
      await invoke("center_configure",{location:value});
      setLocation(value);setPlan(null);setMessage("");setEdit(false);
      if(!value){show(false);setMuted(false);return}
      working.current=false;
      await check(true);
    }catch(e){setMessage(description(e))}
    finally{setBusy("");working.current=false}
  }

  async function disable(){
    if(busy)return;
    try{
      await invoke("center_disable");
      setMuted(true);setMessage("本机仅手动同步");show(false);
    }catch(e){setMessage(description(e))}
  }
  const rows=plan?.rows??[];
  const visibleRows=rows.filter(r=>(filter==="all" || (filter==="changes"?r.changed:filter==="muted"?(r.skipped||Object.values(r.parts).some(p=>p.muted)):Object.values(r.parts).some(p=>p.action==="removed"||p.action==="conflict"))) && (r.title+" "+r.album).toLocaleLowerCase().includes(query.toLocaleLowerCase()));
  const pageSize=16;
  const last=Math.max(0,Math.ceil(visibleRows.length/pageSize)-1);
  const pageRows=visibleRows.slice(page*pageSize,page*pageSize+pageSize);
  const submitRows=rows.filter(r=>r.changed||!!choices[r.id]);
  const pending=submitRows.filter(r=>Object.values(choices[r.id]??defaults(r)).includes("decide")).length;
  const selected=submitRows.filter(r=>Object.values(choices[r.id]??defaults(r)).some(v=>v==="up"||v==="down")).length;
  async function apply(){
    if(!plan||pending||busy)return;
    working.current=true;setBusy("正在校验…");
    try{
      const done=await invoke<Stats>("center_apply",{manual,workspace:plan.workspace,center:plan.center,choices:requestChoices(submitRows,choices)});
      setMessage(selected?resultText(done):"已记住本机选择");
      if(selected)setMuted(false);
      show(false);
    }catch(e){setMessage(description(e))}
    finally{working.current=false;setBusy("")}
  }
  function mark(all:boolean){
    const edited={...choices};
    for(const r of visibleRows)edited[r.id]=all?defaults(r,true):Object.fromEntries(Object.keys(r.parts).map(k=>[k,"ignore"]));
    setChoices(edited);
  }
  return <>
    <button type="button" className="center-trigger" onClick={()=>void check(true)} disabled={(!manualOnly&&!workspace)||!!busy} title={message||busy||"手动检查本地与中心库的差异"}>
      <RefreshCw size={17}/>{busy&&!open?"检查中…":manualOnly?"手动同步":"同步"}
    </button>
    {!open && message && location && <span className="sync-feedback" role="status">{message}</span>}
    <dialog className="cn-dialog" ref={dialog} onCancel={e=>{e.preventDefault();if(!busy)show(false)}}>
      <header><div><h2>{edit?"连接 NAS 中心库":manual?"手动同步":"有新的同步选择"}</h2>
        <p>{edit?"选择已挂载的 SMB 共享根目录，再填写中心库在共享内的位置。":plan?.center||"本地工作区保持独立"}</p>
      </div><button aria-label="关闭同步" disabled={!!busy} onClick={()=>show(false)}><X size={20}/></button></header>
      {edit?<div className="cn-edit">
        <label>共享根目录</label><div><input aria-label="共享根目录" value={draft.share} placeholder="选择已挂载的共享" onChange={e=>setDraft({...draft,share:e.target.value})}/><button onClick={async()=>{const dir=await chooseWorkspaceDirectory();if(dir)setDraft({...draft,share:dir})}}><FolderOpen size={16}/>选择</button></div>
        <label>中心库相对路径<input aria-label="中心库相对路径" value={draft.directory} onChange={e=>setDraft({...draft,directory:e.target.value.replaceAll("\\","/")})}/></label>
        <p>不连接 NAS 时，所有本地功能照常可用。连接后先预览差异，确认后才同步。</p>
        <div>{location&&<button disabled={!!busy} onClick={()=>void configure(null)}>断开连接</button>}<button className="cn-go" disabled={!draft.share||!draft.directory||!!busy} onClick={()=>void configure(draft)}>检查目录</button></div>
      </div>:<>
        {manual&&<div className="cn-tools"><button disabled={!!busy} onClick={()=>{setEdit(true);setMessage("")}}>更改位置</button><button disabled={!!busy} onClick={()=>void check(true)}>重新检查</button>
          {muted&&<span>本机已关闭启动同步，手动同步可恢复</span>}
        </div>}
        {plan&&<>
          <div className="cn-tools">
            <input aria-label="查找课程" type="search" placeholder="查找课程或专辑" value={query} onChange={e=>{setQuery(e.target.value);setPage(0)}}/>
            <select aria-label="筛选课程" value={filter} onChange={e=>{setFilter(e.target.value);setPage(0)}}>
              <option value="changes">有变化</option><option value="all">全部</option><option value="muted">已忽略</option><option value="conflict">需决定</option>
            </select>
            <button onClick={()=>mark(true)}>全选筛选结果</button><button onClick={()=>mark(false)}>取消筛选结果</button>
          </div>
          <div className="cn-rows" key={page+"-"+filter}>
            {!pageRows.length&&<p>{rows.length?"没有符合条件的课程。":"当前没有课程。"}</p>}
            {pageRows.map(r=><SelectRow key={r.id} row={r} value={choices[r.id]??defaults(r)} change={sel=>setChoices({...choices,[r.id]:sel})}/>)}
          </div>
          <div className="cn-pager"><span>{visibleRows.length} 项 · 已选 {selected} 项{pending?' · '+pending+' 项需决定方向':""}</span>
          {last>0&&<><button disabled={!page} onClick={()=>setPage(page-1)}>上一页</button>{page+1} / {last+1}<button disabled={page>=last} onClick={()=>setPage(page+1)}>下一页</button></>}</div>
          <p>确认后记住选择。已选内容下次有单侧变化时自动同步，忽略的内容不再询问。删除不会自动同步，冲突会保留旧版本。</p>
        </>}
      </>}
      {(message||busy)&&<p role="status" className="cn-status">{busy||message}</p>}
      {!edit&&location&&<footer>
        {!muted&&<button onClick={()=>void disable()} disabled={!!busy}>本机不再询问</button>}
        <button onClick={()=>show(false)} disabled={!!busy}>稍后</button>
        <button className="cn-go" onClick={()=>void apply()} disabled={!plan||!!busy||!!pending||!submitRows.length}>{selected?'同步 '+selected+' 项':"保存选择"}</button>
      </footer>}
    </dialog>
  </>;
}
