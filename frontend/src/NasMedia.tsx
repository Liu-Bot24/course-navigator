import { useEffect, useRef, useState } from "react";
import { ArrowUp, FileVideo, Folder, X } from "lucide-react";
import { nasFolder, type MediaEntry } from "./api";
import type { UiLanguage } from "./types";

export const NAS_COPY = {
  "zh-CN":{
    subtitle:"NAS 中心库",
    local:"NAS",
    workspaceVideoSource:"NAS 视频",
    workspaceVideoChangeDisabled:"请先解除缓存视频关联，再更换来源",
    caching:"正在将视频缓存到 NAS",
    importLocalVideo:"导入视频",
    importVideoHelp:"上传电脑里的视频，或直接链接 NAS 上已有的视频。",
    importVideoCopyToWorkspace:"从电脑上传",
    importVideoCopyHelp:"视频和新课程一起保存在 NAS 中心库。",
    importVideoLinkOriginal:"选择 NAS 视频",
    importVideoLinkHelp:"保留原文件位置，直接播放，无需复制。",
    importToWorkspaceTitle:"从电脑上传到 NAS",
    importToWorkspace:"上传",
    importingWorkspaceVideo:"正在上传视频到 NAS",
    chooseLocalOrNasVideo:"选择 NAS 视频",
    videoSourceDialogHelp:"输入在线视频链接，或选择 NAS 资料目录中的视频。",
    localVideoAlreadyCached:"视频已保存在 NAS 中心库",
    removeLocalCache:"解除关联",
    removeLocalCacheConfirm:"解除缓存视频关联并切回在线播放？NAS 上的视频文件和学习资料仍会保留。",
    deleteWorkspaceVideo:"解除关联",
    deleteWorkspaceVideoTitle:"解除课程与已缓存视频的关联",
    deleteWorkspaceVideoConfirm:"解除关联后，NAS 中的视频文件和课程资料仍会保留。确定继续吗？",
    deleteCourseConfirm:"从 NAS 中心库移除这门课？所有直连设备都会看到这个改动，视频原件会保留。",
    subtitleSourceOnlineAsr:"ASR 接口",
    onlineAsrSettingsTitle:"ASR 接口",
    onlineAsrProvider:"转写服务",
    onlineAsrProviderCustom:"自定义 · 局域网或在线",
    onlineAsrCustomHelp:"填写 NAS 能访问的 /v1 或完整 /audio/transcriptions 地址。不需要认证时可留空密钥。响应须含时间戳、SRT 或 VTT。",
    onlineAsrNotConfigured:"请先到模型设置选好转写接口，或上传字幕文件。",
    onlineAsrProviderHelp:"可以使用在线服务，也可以连接局域网中的 OpenAI 兼容转写接口。",
    modeCookies:"已导入的 Cookie",
    cookieTextHelp:"保存后仅在此 NAS 服务上使用。支持 cookies.txt、浏览器导出的 JSON 或 Cookie 请求头。",
  },
  en:{
    subtitle:"NAS library",
    local:"NAS",
    workspaceVideoSource:"NAS video",
    workspaceVideoChangeDisabled:"Detach the cached video before changing the source",
    caching:"Caching video on NAS",
    importLocalVideo:"Import video",
    importVideoHelp:"Upload videos to the NAS or link files already on it.",
    importVideoCopyToWorkspace:"Upload from this computer",
    importVideoCopyHelp:"Store videos with the new courses in the NAS library.",
    importVideoLinkOriginal:"Choose videos on NAS",
    importVideoLinkHelp:"Play the original files without copying them.",
    importToWorkspaceTitle:"Upload to NAS",
    importToWorkspace:"Upload",
    importingWorkspaceVideo:"Uploading video to NAS",
    chooseLocalOrNasVideo:"Select a NAS video",
    videoSourceDialogHelp:"Enter an online video URL or select a file in the NAS media folder.",
    localVideoAlreadyCached:"This video is already stored on the NAS.",
    removeLocalCache:"Detach cache",
    removeLocalCacheConfirm:"Return to online playback? NAS files and learning materials will be kept.",
    deleteWorkspaceVideo:"Detach",
    deleteWorkspaceVideoTitle:"Detach cached video",
    deleteWorkspaceVideoConfirm:"Detach this video? The NAS will retain the original file and learning materials.",
    deleteCourseConfirm:"Remove this course for everyone using the NAS library? The original video will be kept.",
    subtitleSourceOnlineAsr:"ASR API",
    onlineAsrSettingsTitle:"ASR API",
    onlineAsrProvider:"Transcription service",
    onlineAsrProviderCustom:"Custom · LAN or online",
    onlineAsrCustomHelp:"Use /v1 or the full /audio/transcriptions URL accessible from the NAS. Leave the key empty if no authentication is needed. Timestamps, SRT or VTT are required.",
    onlineAsrNotConfigured:"Choose a transcription service in Model Settings or upload subtitles.",
    onlineAsrProviderHelp:"Choose a hosted service or an OpenAI-compatible transcription endpoint on your LAN.",
    modeCookies:"Imported cookies",
    cookieTextHelp:"These cookies will be used by this NAS service. Paste cookies.txt, a browser JSON export or a Cookie header.",
  }
};

export function chooseUpload():Promise<File|null>{
  return new Promise(resolve=>{
    const input=document.createElement("input");
    input.type="file";input.accept=".mp4,.m4v,.mov,.webm,.mkv,.avi,.wmv";
    input.onchange=()=>resolve(input.files?.[0]??null);
    input.oncancel=()=>resolve(null);
    input.click();
  });
}

type Request = {multiple:boolean; resolve:(value:string[])=>void};
export function useNasMedia(lang:UiLanguage) {
  const [request,setRequest]=useState<Request|null>(null);
  const pick=(multiple:boolean)=>new Promise<string[]>(resolve=>setRequest({multiple,resolve}));
  const dialog=request?<NasMediaDialog english={lang==="en"} multiple={request.multiple} close={paths=>{
    request.resolve(paths);setRequest(null);
  }}/>:null;
  return {pick,dialog};
}

function NasMediaDialog({multiple,english,close}:{multiple:boolean;english:boolean;close:(paths:string[])=>void}){
  const ref=useRef<HTMLDialogElement>(null);
  const [path,setPath]=useState("");
  const [items,setItems]=useState<MediaEntry[]>([]);
  const [filter,setFilter]=useState("");
  const [error,setError]=useState("");
  const [selected,select]=useState<string[]>([]);
  const [loading,setLoading]=useState(true);
  useEffect(()=>{
    const d=ref.current!;
    d.showModal();return ()=>d.close();
  },[]);
  useEffect(()=>{
    let current=true;
    setLoading(true);setFilter("");setItems([]);setError("");
    nasFolder(path).then(rows=>{if(current)setItems(rows)})
      .catch(e=>{if(current)setError(String(e.message))}).finally(()=>{if(current)setLoading(false)});
    return ()=>{current=false};
  },[path]);
  const visible=items.filter(row=>row.name.toLowerCase().includes(filter.trim().toLowerCase()));
  return <dialog ref={ref} className="nas-picker" onCancel={e=>{e.preventDefault();close([])}} aria-labelledby="nas-media-heading">
    <header><h2 id="nas-media-heading">{english?"Videos on NAS":"选择 NAS 视频"}</h2>
      <button type="button" aria-label={english?"Close":"关闭"} onClick={()=>close([])}><X size={18}/></button></header>
    <div className="nas-path">
      <button type="button" disabled={!path} aria-label={english?"Up":"上一级"} onClick={()=>setPath(path.split("/").slice(0,-1).join("/"))}><ArrowUp size={16}/></button>
      <span dir="auto">{path|| (english?"Media folder":"视频目录")}</span>
    </div>
    <input type="search" value={filter} placeholder={english?"Filter current folder":"筛选当前目录"} onChange={e=>setFilter(e.target.value)}/>
    <div className="nas-entries" key={path}>
      {loading?<p>{english?"Loading…":"正在读取…"}</p>:error?<p role="alert">{error}</p>:visible.length===0?<p>{english?"No matching files":"未找到视频或目录"}</p>:null}
      {visible.map(row=>{
        const key=path?path+"/"+row.name:row.name;
        return <button type="button" key={key} aria-pressed={row.folder?undefined:selected.includes(key)} onClick={()=>{
          if(row.folder)setPath(key);
          else if(!multiple)close([key]);
          else select(xs=>xs.includes(key)?xs.filter(x=>x!==key):[...xs,key]);
        }}>{row.folder?<Folder size={18}/>:<FileVideo size={18}/>}<span>{row.name}</span>{selected.includes(key)&&"✓"}</button>;
      })}
    </div>
    {multiple&&<footer><span>{english?"Selected ":"已选 "}{selected.length}</span>
      <button type="button" disabled={!selected.length} onClick={()=>close(selected)}>{english?"Link videos":"链接到课程库"}</button>
    </footer>}
  </dialog>;
}
