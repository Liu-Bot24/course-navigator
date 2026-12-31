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
    subtitleSourceAsr:"电脑转写",
    subtitleSourceOnlineAsr:"ASR 接口",
    onlineAsrSettingsHelp:"原字幕缺失时默认由电脑转写。选「ASR 接口」后，NAS 会把音频发送到你配置的服务。",
    onlineAsrPresetHelp:"在「字幕来源」选择「ASR 接口」即可使用，不需要电脑参与。",
    onlineAsrSettingsTitle:"ASR 接口",
    onlineAsrProvider:"转写服务",
    onlineAsrProviderCustom:"自定义 · 局域网或在线",
    onlineAsrCustomHelp:"填写 NAS 能访问的 /v1 或完整 /audio/transcriptions 地址。不需要认证时可留空密钥。响应须含时间戳、SRT 或 VTT。",
    onlineAsrNotConfigured:"请在模型设置的「ASR 接口」中选择并保存转写服务。",
    onlineAsrProviderHelp:"可以使用在线服务，也可以连接局域网中的 OpenAI 兼容转写接口。",
    modeBrowser:"本机浏览器",
    cookieSource:"浏览器",
    browserCookieHint:"YouTube 和哔哩哔哩由本机获取字幕和视频，再保存到 NAS。登录信息只在电脑上使用。其他网站使用公开访问。",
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
    subtitleSourceAsr:"Computer",
    subtitleSourceOnlineAsr:"ASR API",
    onlineAsrSettingsHelp:"When source captions are missing, your computer transcribes by default. Selecting ASR API sends audio to the configured service.",
    onlineAsrPresetHelp:"Select ASR API as the subtitle source to use it without a computer.",
    onlineAsrSettingsTitle:"ASR API",
    onlineAsrProvider:"Transcription service",
    onlineAsrProviderCustom:"Custom · LAN or online",
    onlineAsrCustomHelp:"Use /v1 or the full /audio/transcriptions URL accessible from the NAS. Leave the key empty if no authentication is needed. Timestamps, SRT or VTT are required.",
    onlineAsrNotConfigured:"Choose a transcription service in Model Settings or upload subtitles.",
    onlineAsrProviderHelp:"Choose a hosted service or an OpenAI-compatible transcription endpoint on your LAN.",
    modeBrowser:"This computer",
    cookieSource:"Browser",
    browserCookieHint:"Fetch YouTube and Bilibili subtitles and videos on this computer, then save them to the NAS. Browser credentials stay on this computer. Other sites use public access.",
    modeCookies:"Imported cookies",
    cookieTextHelp:"These cookies will be used by this NAS service. Paste cookies.txt, a browser JSON export or a Cookie header.",
  }
};

export function launcherBrowser(userAgent:string) {
  if (/Edg\//.test(userAgent)) return "edge";
  if (/Firefox\//.test(userAgent)) return "firefox";
  if (/OPR\//.test(userAgent)) return "opera";
  if (/Vivaldi\//.test(userAgent)) return "vivaldi";
  if (/Macintosh/.test(userAgent) && /Safari\//.test(userAgent) && !/Chrome\//.test(userAgent)) return "safari";
  return "chrome";
}

// Check only the local relay. An unavailable NAS must not be mistaken for
// a closed launcher. Direct HTTPS tabs work with the API independently.
export function LauncherNotice({language,onDesktopMedia}:{language:UiLanguage;onDesktopMedia?:(enabled:boolean)=>void}) {
  const [offline,setOffline]=useState(false);
  const [origin,setOrigin]=useState("");
  useEffect(()=>{
    if (location.hostname!=="127.0.0.1" || location.protocol!=="http:") return;
    let closed=false;
    let timer:number;
    const check=async()=>{
      try {
        const response=await fetch("/_launcher/connection",{cache:"no-store",signal:AbortSignal.timeout(3500)});
        if(!response.ok)throw new Error();
        const info=await response.json();
        const url=new URL(info.origin);
        if(url.protocol!=="https:" || url.username || url.password)throw new Error();
        if(!closed){setOrigin(url.origin);setOffline(false);onDesktopMedia?.(info.desktop_media===1)}
      }catch{if(!closed)setOffline(true)}
      if(!closed)timer=window.setTimeout(check,5000);
    };
    void check();
    return ()=>{closed=true;window.clearTimeout(timer)};
  },[onDesktopMedia]);
  if(!offline)return null;
  return <div className="error-strip" role="alert">
    {language==="en"?"Please start Course Navigator and reopen the NAS library.":"请启动课程导航客户端，重新打开 NAS 课程库。"}
    {origin && <a className="asr-switch" href={origin} rel="noreferrer" target="_blank">
      {language==="en"?"Open NAS directly to use ASR API":"直接打开 NAS 使用 ASR 接口"}
    </a>}
  </div>;
}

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
