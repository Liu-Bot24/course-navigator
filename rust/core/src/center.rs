//! Optional desktop-to-share synchronization. One catalog is published atomically;
//! revisions and video objects are immutable, so readers never see half a copy.
use crate::{
    courses,
    library::{private_text, safe_id},
    models::Models,
    now, string,
};
use serde_json::{json, Value as V};
use sha2::{Digest, Sha256};
use std::{
    collections::{BTreeMap, BTreeSet},
    fs::{self, File},
    io::{self, Read, Write},
    path::{Component, Path, PathBuf},
    time::UNIX_EPOCH,
};

type Result<T> = std::result::Result<T, String>;
const PARTS: [&str; 5] = ["info", "captions", "translation", "study", "video"];
const ORDER: &str = "@library";
const RELOAD: &str = "资料已发生变化，请重新检查同步内容。";
const OFFLINE: &str = "无法连接 NAS 中心库。请确认共享目录已挂载，本地课程仍可使用。";
const INVALID: &str = "中心库格式或校验不正确，未覆盖现有资料。";

fn hash(data: &[u8]) -> String {
    format!("{:x}", Sha256::digest(data))
}
fn digest(v: &V) -> String {
    hash(&serde_json::to_vec(v).unwrap())
}
fn select(v: &V, keys: &[&str]) -> V {
    V::Object(
        keys.iter()
            .filter_map(|&k| v.get(k).map(|x| (k.to_owned(), x.clone())))
            .collect(),
    )
}
fn json_file(path: &Path) -> Result<V> {
    let meta = path.symlink_metadata().map_err(|_| OFFLINE)?;
    if !meta.is_file() || meta.len() > 64 * 1024 * 1024 {
        return Err(INVALID.into());
    }
    serde_json::from_slice(&fs::read(path).map_err(|_| OFFLINE)?).map_err(|_| INVALID.into())
}
fn optional(path: &Path, default: V) -> Result<V> {
    match path.symlink_metadata() {
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(default),
        _ => json_file(path),
    }
}
fn flush(file: &File) -> io::Result<()> {
    let result = file.sync_all();
    // macOS uses F_FULLFSYNC even for sync_data(). SMB volumes can return
    // ENOTSUP while supporting the ordinary POSIX fsync request.
    #[cfg(target_os = "macos")]
    if matches!(&result, Err(e) if e.raw_os_error()==Some(45)) {
        use std::os::fd::AsRawFd;
        unsafe extern "C" {
            fn fsync(fd: std::ffi::c_int) -> std::ffi::c_int;
        }
        // SAFETY: the borrowed file owns its descriptor for this whole call.
        return if unsafe { fsync(file.as_raw_fd()) } == 0 {
            Ok(())
        } else {
            Err(io::Error::last_os_error())
        };
    }
    result
}
fn save(path: &Path, value: &V) -> Result<()> {
    let parent = path.parent().ok_or(INVALID)?;
    let mut tmp =
        tempfile::NamedTempFile::new_in(parent).map_err(|e| format!("无法创建临时文件：{e}"))?;
    tmp.write_all(value.to_string().as_bytes())
        .map_err(|e| format!("无法写入资料：{e}"))?;
    flush(tmp.as_file()).map_err(|e| format!("无法确认写盘：{e}"))?;
    tmp.persist(path)
        .map_err(|e| format!("无法更新资料：{}", e.error))?;
    Ok(())
}
fn lock(path: &Path) -> Result<File> {
    if path.is_symlink() {
        return Err(INVALID.into());
    }
    let f = File::options()
        .read(true)
        .write(true)
        .create(true)
        .truncate(false)
        .open(path)
        .map_err(|_| OFFLINE)?;
    f.try_lock()
        .map_err(|_| "另一个客户端正在更新资料，请稍后再试。")?;
    Ok(f)
}
fn child(parent: &Path, name: &str) -> Result<PathBuf> {
    let dir = parent.join(name);
    if !dir.exists() {
        fs::create_dir(&dir).map_err(|_| OFFLINE)?;
    }
    if dir.is_symlink() || !dir.is_dir() {
        return Err(INVALID.into());
    }
    Ok(dir)
}
fn relative(s: &str) -> Result<&str> {
    if s.is_empty()
        || s.contains(['\\', ':', '\0'])
        || s.split('/')
            .any(|x| x.is_empty() || x.ends_with('.') || x.ends_with(' '))
        || !Path::new(s)
            .components()
            .all(|x| matches!(x, Component::Normal(_)))
    {
        return Err(INVALID.into());
    }
    Ok(s)
}
fn valid_movie(path: &Path) -> bool {
    matches!(
        path.extension()
            .unwrap_or_default()
            .to_string_lossy()
            .to_ascii_lowercase()
            .as_str(),
        "mp4" | "m4v" | "mkv" | "webm" | "mov" | "avi" | "wmv"
    )
}
fn part_hashes(v: &V) -> V {
    let mut h = json!({});
    for k in PARTS {
        if !v[k].is_null() {
            h[k] = json!(digest(&v[k]));
        }
    }
    h
}

/// Computed while streaming the upload, or outside the library mutex for
/// downloads. Never accept an HTTP client's claim about a file's checksum.
pub struct MovieProof {
    path: PathBuf,
    stamp: V,
    sha: String,
}
impl MovieProof {
    pub fn streamed(path: &Path, size: u64, hash: Sha256) -> crate::Result<Self> {
        let meta = stamp(path).map_err(|s| crate::bad(&s))?;
        if meta[1] != size {
            return Err(crate::conflict(RELOAD));
        }
        Ok(Self {
            path: canonical(path).map_err(|s| crate::bad(&s))?,
            stamp: meta,
            sha: format!("{:x}", hash.finalize()),
        })
    }
    pub fn downloaded(path: &Path) -> crate::Result<Self> {
        let meta = stamp(path).map_err(|s| crate::bad(&s))?;
        let sha = file_digest(path).map_err(|s| crate::bad(&s))?;
        Ok(Self {
            path: canonical(path).map_err(|s| crate::bad(&s))?,
            stamp: meta,
            sha,
        })
    }
}

pub struct Center {
    pub workspace: PathBuf,
    pub support: PathBuf,
    pub share: PathBuf,
    pub directory: String,
}
struct Local {
    parts: V,
    original: V,
    stamp: V,
    file: Option<PathBuf>,
}
struct Scan {
    locals: BTreeMap<String, Local>,
    catalog: V,
    memory: V,
    view: V,
}
fn diff(a: &V, b: &V, base: &V) -> &'static str {
    if a == b {
        "same"
    } else if !base.is_null() && (a.is_null() || b.is_null()) {
        "removed"
    } else if a == base {
        "down"
    } else if b == base {
        "up"
    } else {
        "conflict"
    }
}
fn canonical(path: &Path) -> Result<PathBuf> {
    dunce::canonicalize(path).map_err(|_| OFFLINE.into())
}
fn stamp(path: &Path) -> Result<V> {
    let meta = path.metadata().map_err(|_| "未找到源视频")?;
    if !meta.is_file() || meta.len() == 0 || !valid_movie(path) {
        return Err("无效的视频文件".into());
    }
    let modified = meta
        .modified()
        .map_err(|_| RELOAD)?
        .duration_since(UNIX_EPOCH)
        .map_err(|_| RELOAD)?;
    Ok(json!([
        hash(canonical(path)?.to_string_lossy().as_bytes()),
        meta.len(),
        modified.as_nanos().to_string()
    ]))
}

fn file_digest(file: &Path) -> Result<String> {
    let mut f = File::open(file).map_err(|_| OFFLINE)?;
    let mut sha = Sha256::new();
    io::copy(&mut f, &mut sha).map_err(|_| "视频校验失败")?;
    Ok(format!("{:x}", sha.finalize()))
}
fn copy_movie(
    src: &Path,
    dir: &Path,
    expected: &V,
    expected_sha: Option<&str>,
) -> Result<(String, String)> {
    if &stamp(src)? != expected {
        return Err(RELOAD.into());
    }
    let mut temp = tempfile::Builder::new()
        .prefix(".video-")
        .tempfile_in(dir)
        .map_err(|_| OFFLINE)?;
    let mut input = File::open(src).map_err(|_| "无法读取源视频")?;
    let mut sha = Sha256::new();
    let mut buf = vec![0u8; 1024 * 1024];
    loop {
        let n = input.read(&mut buf).map_err(|_| "读取视频中断")?;
        if n == 0 {
            break;
        }
        sha.update(&buf[..n]);
        temp.write_all(&buf[..n])
            .map_err(|_| "视频复制中断，请检查空间和连接。")?;
    }
    flush(temp.as_file()).map_err(|e| format!("无法确认视频写盘：{e}"))?;
    let sha = format!("{:x}", sha.finalize());
    if expected_sha.is_some_and(|h| h != sha)
        || &stamp(src)? != expected
        || file_digest(temp.path())? != sha
    {
        return Err("视频内容不一致，已保留原有文件。".into());
    }
    let name = format!(
        "{}.{}",
        sha,
        src.extension().unwrap().to_string_lossy().to_lowercase()
    );
    let target = dir.join(&name);
    if target.is_symlink() {
        return Err(INVALID.into());
    }
    if target.exists() {
        if file_digest(&target)? != sha {
            return Err(INVALID.into());
        }
    } else {
        temp.persist(&target).map_err(|_| OFFLINE)?;
    }
    Ok((name, sha))
}

impl Center {
    fn root(&self) -> Result<PathBuf> {
        relative(&self.directory)?;
        if !self.share.is_absolute() || !self.workspace.is_absolute() || !self.share.is_dir() {
            return Err(OFFLINE.into());
        }
        let dir = self.share.join(&self.directory);
        let local = canonical(&self.workspace)?;
        let parent = canonical(dir.parent().ok_or(INVALID)?)?;
        if !parent.starts_with(canonical(&self.share)?)
            || dir.is_symlink()
            || dir.starts_with(&local)
            || local.starts_with(&dir)
            || parent.starts_with(&local)
        {
            return Err("中心库必须独立于本地工作区。".into());
        }
        Ok(dir)
    }
    fn memory_path(&self) -> PathBuf {
        let key = digest(&json!([self.workspace, self.share, self.directory]));
        self.support.join(format!("sync-{key}.json"))
    }
    fn save_memory(&self, v: &V) -> Result<()> {
        private_text(&self.memory_path(), &v.to_string())
            .map_err(|_| "不能保存本机同步选择。".into())
    }
    pub fn disabled(&self) -> Result<bool> {
        Ok(optional(&self.memory_path(), json!({}))?["disabled"] == true)
    }
    pub fn disable(&self) -> Result<()> {
        let mut v = optional(&self.memory_path(), json!({}))?;
        v["disabled"] = json!(true);
        self.save_memory(&v)
    }
    fn local(&self, raw: V, model: &Models, previous: &V) -> Result<Local> {
        let v = model
            .validate("CourseItem", &raw)
            .map_err(|_| "本地课程格式异常，请先检查课程库。")?;
        let mut info = select(
            &v,
            &[
                "id",
                "title",
                "custom_title",
                "source_url",
                "collection_group_title",
                "collection_title",
                "course_index",
                "sort_order",
                "duration",
                "created_at",
            ],
        );
        // Never copy profiles, cookies, extractor headers or expiring playback tickets.
        if v["metadata"].is_object() {
            let mut m = select(
                &v["metadata"],
                &[
                    "id",
                    "title",
                    "duration",
                    "uploader",
                    "channel",
                    "creator",
                    "description",
                    "playlist_title",
                    "playlist_index",
                    "webpage_url",
                    "extractor",
                    "language",
                    "subtitles",
                    "automatic_captions",
                ],
            );
            for key in ["stream_url", "hls_manifest_url"] {
                let url = string(&v["metadata"][key]);
                if url.starts_with("https://")
                    && !url.contains(['?', '#', '@'])
                    && (url.ends_with(".m3u8") || url.ends_with(".mp4"))
                {
                    m[key] = json!(url);
                }
            }
            info["metadata"] = m;
        }
        let mut parts = json!({"info":info});
        if v["transcript"].as_array().is_some_and(|a| !a.is_empty()) {
            parts["captions"] = select(
                &v,
                &["transcript", "transcript_language", "transcript_source"],
            );
        }
        if v["study"].is_object() {
            let mut s = v["study"].clone();
            let translation = select(
                &s,
                &[
                    "translated_title",
                    "translated_transcript",
                    "translation_complete",
                    "output_language",
                ],
            );
            if !string(&s["translated_title"]).is_empty()
                || s["translated_transcript"]
                    .as_array()
                    .is_some_and(|a| !a.is_empty())
            {
                parts["translation"] = translation;
            }
            for k in [
                "translated_title",
                "translated_transcript",
                "translation_complete",
            ] {
                s.as_object_mut().unwrap().remove(k);
            }
            if [
                "one_line",
                "context_summary",
                "detailed_notes",
                "high_fidelity_text",
            ]
            .iter()
            .any(|k| !string(&s[*k]).is_empty())
                || [
                    "time_map",
                    "outline",
                    "prerequisites",
                    "thought_prompts",
                    "review_suggestions",
                    "beginner_focus",
                    "experienced_guidance",
                ]
                .iter()
                .any(|k| s[*k].as_array().is_some_and(|a| !a.is_empty()))
            {
                parts["study"] = s;
            }
        }
        let mut signature = V::Null;
        let mut file = None;
        if let Some(path) = v["local_video_path"].as_str().filter(|p| !p.is_empty()) {
            let path = PathBuf::from(path);
            let relative_share = if courses::external(&v) {
                path.strip_prefix(&self.share)
                    .ok()
                    .map(Path::to_owned)
                    .or_else(|| {
                        canonical(&path)
                            .ok()?
                            .strip_prefix(canonical(&self.share).ok()?)
                            .ok()
                            .map(Path::to_owned)
                    })
            } else {
                None
            };
            if let Some(rel) = relative_share {
                let key = rel.to_str().ok_or(INVALID)?.replace('\\', "/");
                if !valid_movie(&rel) {
                    return Err(INVALID.into());
                }
                parts["video"] = json!({"share":relative(&key)?});
            } else if let Some(src) = courses::video_path(&v, &self.workspace) {
                signature = stamp(&src)?;
                if signature == previous["stamp"] && previous["movie"].is_object() {
                    parts["video"] = previous["movie"].clone();
                } else {
                    parts["video"] = json!({"pending":signature});
                }
                file = Some(src);
            }
        }
        Ok(Local {
            parts,
            original: raw,
            stamp: signature,
            file,
        })
    }
    fn scan(&self) -> Result<Scan> {
        let dir = self.root()?;
        let memory = optional(&self.memory_path(), json!({}))?;
        let catalog = optional(&dir.join("catalog.json"), json!({"format":1,"entries":{}}))?;
        if catalog["format"] != 1 || !catalog["entries"].is_object() || !memory.is_object() {
            return Err(INVALID.into());
        }
        if !memory["center"].is_null() && catalog["center"] != memory["center"] {
            return Err("中心库已更换或暂时不可用，为避免误同步，请重新选择。".into());
        }
        let mut locals = BTreeMap::new();
        let mut ids = BTreeSet::new();
        let model = Models::default();
        let folder = self.workspace.join("items");
        if folder.is_symlink() {
            return Err(INVALID.into());
        }
        if folder.exists() {
            for entry in fs::read_dir(&folder).map_err(|_| "无法读取本地工作区。")? {
                let path = entry.map_err(|_| RELOAD)?.path();
                let Some(id) = path.file_stem().and_then(|s| s.to_str()) else {
                    continue;
                };
                if path.extension().and_then(|s| s.to_str()) != Some("json") || id.starts_with('.')
                {
                    continue;
                }
                if !safe_id(id) {
                    return Err(INVALID.into());
                }
                let raw = json_file(&path)?;
                if raw["id"] != id {
                    return Err("本地课程文件名和内容不一致。".into());
                }
                locals.insert(
                    id.to_string(),
                    self.local(raw, &model, &memory["items"][id])?,
                );
                ids.insert(id.to_string());
            }
        }
        if let Ok(state) = fs::read(self.workspace.join("library-state.json")) {
            let raw: V = serde_json::from_slice(&state).map_err(|_| INVALID)?;
            let state = model.validate("LibraryState", &raw).map_err(|_| INVALID)?;
            if state.as_object().unwrap().values().any(|x| {
                x.as_array().is_some_and(|a| !a.is_empty())
                    || x.as_object().is_some_and(|m| !m.is_empty())
            }) {
                locals.insert(
                    ORDER.into(),
                    Local {
                        parts: json!({"info":state}),
                        original: raw,
                        stamp: V::Null,
                        file: None,
                    },
                );
                ids.insert(ORDER.into());
            }
        }
        for k in catalog["entries"].as_object().unwrap().keys() {
            if k != ORDER && (!safe_id(k) || k.starts_with('.')) {
                return Err(INVALID.into());
            }
            ids.insert(k.clone());
        }
        let mut rows = vec![];
        for id in ids {
            let remote = &catalog["entries"][&id];
            let base = &memory["items"][&id];
            let local = locals.get(&id);
            let parts = local.map(|x| &x.parts).unwrap_or(&V::Null);
            let lh = part_hashes(parts);
            let rh = &remote["hashes"];
            let mut sections = json!({});
            let mut changed = false;
            let mut ask = false;
            for k in PARTS {
                if lh[k].is_null() && rh[k].is_null() {
                    continue;
                }
                let action = diff(&lh[k], &rh[k], &base["hashes"][k]);
                let muted = base["skip"] == true || base["choices"][k] == false;
                let known = base["choices"][k] == true && !muted;
                changed |= action != "same";
                ask |= !muted
                    && action != "same"
                    && (!known || matches!(action, "conflict" | "removed"));
                sections[k] = json!({"action":action,"muted":muted,"known":known,"local":!lh[k].is_null(),"remote":!rh[k].is_null()});
            }
            let title = if id == ORDER {
                "专辑分组与排序"
            } else if local.is_some() {
                string(&parts["info"]["title"])
            } else {
                string(&remote["title"])
            };
            let album = if local.is_some() {
                string(&parts["info"]["collection_title"])
            } else {
                string(&remote["collection_title"])
            };
            let bytes = if parts["video"]["pending"].is_array() {
                parts["video"]["pending"][1].as_u64().unwrap_or(0)
            } else {
                remote["bytes"].as_u64().unwrap_or(0)
            };
            rows.push(json!({"id":id,"title":title,"album":album,"parts":sections,"changed":changed,"ask":ask,"skipped":base["skip"]==true,"bytes":bytes,"revision":digest(&json!([lh,rh,remote["revision"]]))}));
        }
        rows.sort_by(|a, b| {
            b["changed"]
                .as_bool()
                .cmp(&a["changed"].as_bool())
                .then_with(|| string(&a["album"]).cmp(string(&b["album"])))
                .then_with(|| string(&a["title"]).cmp(string(&b["title"])))
        });
        let view = json!({"rows":rows,"center":dir,"workspace":self.workspace,"disabled":memory["disabled"]==true,"last":memory["last"],"empty":catalog["center"].is_null()});
        Ok(Scan {
            locals,
            catalog,
            memory,
            view,
        })
    }
    pub fn plan(&self) -> Result<V> {
        Ok(self.scan()?.view)
    }

    fn materialize(
        &self,
        model: &Models,
        id: &str,
        parts: &V,
        original: &V,
        pull_video: bool,
        mem: &mut V,
    ) -> Result<V> {
        if id == ORDER {
            return model
                .validate("LibraryState", &parts["info"])
                .map_err(|_| INVALID.into());
        }
        let mut v = if original.is_object() {
            original.clone()
        } else {
            json!({"id":id})
        };
        let info = &parts["info"];
        if info["id"] != id {
            return Err(INVALID.into());
        }
        for k in [
            "id",
            "title",
            "source_url",
            "custom_title",
            "collection_title",
            "collection_group_title",
            "created_at",
            "course_index",
            "sort_order",
            "duration",
            "metadata",
        ] {
            if let Some(val) = info.get(k) {
                v[k] = val.clone()
            }
        }
        if original["source_url"] == v["source_url"]
            && original["metadata"].is_object()
            && v["metadata"].is_object()
        {
            for k in ["stream_url", "hls_manifest_url"] {
                if v["metadata"][k].is_null() && original["metadata"][k].is_string() {
                    v["metadata"][k] = original["metadata"][k].clone()
                }
            }
        }
        if let Some(obj) = parts["captions"].as_object() {
            for k in ["transcript", "transcript_source", "transcript_language"] {
                if let Some(value) = obj.get(k) {
                    v[k] = value.clone()
                }
            }
        }
        if parts["study"].is_object() || parts["translation"].is_object() {
            let mut study = if parts["study"].is_object() {
                parts["study"].clone()
            } else {
                json!({"one_line":"","time_map":[],"outline":[],"detailed_notes":"","high_fidelity_text":""})
            };
            for k in [
                "translated_title",
                "translated_transcript",
                "translation_complete",
                "output_language",
            ] {
                if let Some(value) = parts["translation"].get(k) {
                    study[k] = value.clone()
                }
            }
            v["study"] = study;
        }
        if !original.is_object() {
            v["video_source_type"] = json!(if courses::external(&v) {
                "external"
            } else if courses::local(&v) {
                "workspace"
            } else {
                "remote"
            });
        }
        if pull_video {
            let media = &parts["video"];
            let rel = relative(string(&media["share"]))?;
            let src = self.share.join(rel);
            if !valid_movie(&src)
                || src.is_symlink()
                || !canonical(&src)?.starts_with(canonical(&self.share)?)
            {
                return Err(INVALID.into());
            }
            if let Some(expected) = media["sha256"].as_str() {
                let downloads = child(&self.workspace, "downloads")?;
                let dst = child(&downloads, "center")?;
                let (name, _) = copy_movie(&src, &dst, &stamp(&src)?, Some(expected))?;
                v["local_video_path"] = json!(format!("downloads/center/{name}"));
                v["video_source_type"] = json!("workspace");
                mem["stamp"] = stamp(&dst.join(&name))?;
                mem["movie"] = media.clone();
            } else {
                if !src.is_file() {
                    return Err(OFFLINE.into());
                }
                v["local_video_path"] = json!(src);
                v["video_source_type"] = json!("external");
            }
            v["media_revision"] = json!(original["media_revision"].as_u64().unwrap_or(0) + 1);
        }
        model.validate("CourseItem", &v).map_err(|_| INVALID.into())
    }

    fn store_local(&self, id: &str, old: &V, item: &V) -> Result<()> {
        let file = if id == ORDER {
            self.workspace.join("library-state.json")
        } else {
            child(&self.workspace, "items")?.join(format!("{id}.json"))
        };
        let _guard = lock(&self.workspace.join(".navigator.lock"))?;
        let current = optional(&file, V::Null)?;
        if &current != old {
            return Err(RELOAD.into());
        }
        if !old.is_null() {
            let dir = child(&self.support, "sync-history")?;
            let saved = dir.join(format!("{}.json", digest(old)));
            if !saved.exists() {
                private_text(&saved, &old.to_string()).map_err(|_| "无法备份本地版本")?
            }
        }
        save(&file, item)
    }

    /// A displayed row is an optimistic concurrency token, not a path or source of trusted data.
    /// Every upload/download choice must still match a freshly scanned revision.
    pub fn apply(&self, choices: &V, manual: bool, progress: impl Fn(usize, usize)) -> Result<V> {
        let actions = choices
            .as_object()
            .filter(|m| !m.is_empty())
            .ok_or("尚未选择同步项目。")?;
        let dir = self.root()?;
        if !dir.exists() {
            fs::create_dir(&dir).map_err(|_| OFFLINE)?
        }
        let _guard = lock(&dir.join(".write.lock"))?;
        let Scan {
            mut catalog,
            locals,
            mut memory,
            view,
        } = self.scan()?;
        if !manual && memory["disabled"] == true {
            return Err("已关闭本机启动同步。".into());
        }
        let first = catalog["center"].is_null();
        let before = (!first).then(|| digest(&catalog));
        if first {
            catalog["center"] = json!(crate::id())
        }
        let model = Models::default();
        let mut done = 0;
        let mut uploaded = 0;
        let mut downloaded = 0;
        let mut pending = Vec::new();
        let rows = view["rows"].as_array().unwrap();
        if rows
            .iter()
            .filter(|r| actions.contains_key(string(&r["id"])))
            .count()
            != actions.len()
        {
            return Err(RELOAD.into());
        }
        for row in rows {
            let id = string(&row["id"]);
            let Some(choice) = actions.get(id) else {
                continue;
            };
            if choice["revision"] != row["revision"] {
                return Err(RELOAD.into());
            }
            let decisions = &choice["parts"];
            let local = locals.get(id);
            let entry = &catalog["entries"][id];
            let allow = PARTS
                .iter()
                .any(|k| matches!(string(&decisions[*k]), "up" | "down" | "same"));
            let mem = &mut memory["items"][id];
            if choice["skip"] == true {
                mem["skip"] = json!(true);
                continue;
            }
            if !allow && choice["parts"].as_object().is_none_or(|m| m.is_empty()) {
                continue;
            }
            if manual || !mem["skip"].as_bool().unwrap_or(false) {
                mem["skip"] = json!(false)
            }
            let mut upload = false;
            let mut download = false;
            for k in PARTS {
                let action = string(&decisions[k]);
                if action.is_empty() {
                    continue;
                }
                let spec = &row["parts"][k];
                match action {
                    "ignore" => {
                        mem["choices"][k] = json!(false);
                        continue;
                    }
                    "same" if spec["action"] == "same" => {}
                    "up" if spec["local"] == true && spec["action"] != "same" => upload = true,
                    "down" if spec["remote"] == true && spec["action"] != "same" => download = true,
                    _ => return Err(RELOAD.into()),
                }
                mem["choices"][k] = json!(true);
            }
            let mut local_parts = local.map(|l| l.parts.clone()).unwrap_or(json!({}));
            let mut remote_parts = if entry.is_null() {
                json!({})
            } else if upload || download {
                read_revision(&dir, entry)?
            } else {
                V::Null
            };
            for k in PARTS {
                let action = string(&decisions[k]);
                match action {
                    "up" => {
                        if k == "video" && local_parts[k]["pending"].is_array() {
                            let l = local.ok_or(RELOAD)?;
                            let folder = child(&dir, "videos")?;
                            let (name, sha) = copy_movie(
                                l.file.as_deref().ok_or(RELOAD)?,
                                &folder,
                                &l.stamp,
                                None,
                            )?;
                            local_parts["video"] = json!({"share":format!("{}/videos/{name}",self.directory),"sha256":sha,"bytes":l.stamp[1]});
                            mem["stamp"] = l.stamp.clone();
                            mem["movie"] = local_parts["video"].clone();
                        }
                        remote_parts[k] = local_parts[k].clone();
                    }
                    "down" => local_parts[k] = remote_parts[k].clone(),
                    "same" => {}
                    _ => continue,
                }
                mem["hashes"][k] = json!(digest(&local_parts[k]));
            }
            if upload {
                if !remote_parts["info"].is_object() {
                    return Err("新课程须同时选择课程信息。".into());
                }
                write_revision(&dir, &mut catalog, id, &remote_parts)?;
                uploaded += 1;
            }
            if download {
                let old = local.map(|l| &l.original).unwrap_or(&V::Null);
                let item = self.materialize(
                    &model,
                    id,
                    &local_parts,
                    old,
                    decisions["video"] == "down",
                    mem,
                )?;
                pending.push((id, old, item));
                downloaded += 1;
            }
            done += 1;
            progress(done, actions.len());
        }
        if uploaded > 0 {
            publish(&dir, &mut catalog, before)?;
        }
        for (id, old, item) in pending {
            self.store_local(id, old, &item)?
        }
        if manual
            && (uploaded + downloaded > 0
                || actions.values().any(|c| {
                    c["parts"]
                        .as_object()
                        .is_some_and(|m| m.values().any(|v| v == "same"))
                }))
        {
            memory["disabled"] = json!(false)
        }
        if !first || uploaded > 0 {
            memory["center"] = catalog["center"].clone()
        }
        if uploaded + downloaded > 0 {
            memory["last"] = json!(now())
        }
        self.save_memory(&memory)?;
        Ok(json!({"uploaded":uploaded,"downloaded":downloaded}))
    }
}

mod direct;
pub(crate) use direct::Direct;

fn write_revision(dir: &Path, catalog: &mut V, id: &str, remote_parts: &V) -> Result<()> {
    let rev = digest(remote_parts);
    let file = child(dir, "records")?.join(format!("{rev}.json"));
    if file.exists() {
        if digest(&json_file(&file)?) != rev {
            return Err(INVALID.into());
        }
    } else {
        save(&file, remote_parts)?;
        if digest(&json_file(&file)?) != rev {
            return Err(INVALID.into());
        }
    }
    let mut summary = select(
        &remote_parts["info"],
        &[
            "title",
            "collection_title",
            "collection_group_title",
            "course_index",
            "sort_order",
            "created_at",
            "duration",
        ],
    );
    summary["id"] = json!(id);
    summary["hashes"] = part_hashes(remote_parts);
    summary["revision"] = json!(rev);
    summary["translated_title"] = remote_parts["translation"]["translated_title"].clone();
    summary["bytes"] = remote_parts["video"]["bytes"].clone();
    summary["online"] = json!(string(&remote_parts["info"]["source_url"]).starts_with("https://"));
    let previous = &catalog["entries"][id];
    if let Some(instance) = previous.get("instance_id") {
        summary["instance_id"] = instance.clone();
        summary["media_revision"] = json!(previous["media_revision"]
            .as_u64()
            .unwrap_or(0)
            .saturating_add(u64::from(
                previous["hashes"]["video"] != summary["hashes"]["video"]
            )));
        if previous["hashes"]["info"] == summary["hashes"]["info"] {
            summary["source_identity"] = previous["source_identity"].clone();
        }
    }
    catalog["entries"][id] = summary;
    if id == ORDER {
        catalog["library"] = remote_parts["info"].clone()
    }
    Ok(())
}
struct Publication(PathBuf);
impl Drop for Publication {
    fn drop(&mut self) {
        let _ = fs::remove_dir(&self.0);
    }
}
fn publish(dir: &Path, catalog: &mut V, before: Option<String>) -> Result<()> {
    catalog["updated"] = json!(now());
    let path = dir.join("catalog.json");
    // SMB and a native mount need not share advisory locks. Serialize the
    // short compare-and-publish section using an exclusive directory create.
    let path_lock = dir.join(".publishing");
    fs::create_dir(&path_lock).map_err(|_| "中心库正在发布，请稍后重试。")?;
    let _publication = Publication(path_lock);
    let first = before.is_none();
    if first && path.try_exists().map_err(|_| OFFLINE)? {
        return Err(RELOAD.into());
    }
    if !first {
        let old = json_file(&path)?;
        if Some(digest(&old)) != before {
            return Err(RELOAD.into());
        }
        let archive = child(dir, "history")?.join(format!("{}.json", digest(&old)));
        if !archive.exists() {
            save(&archive, &old)?
        }
    }
    save(&path, catalog)?;
    if json_file(&path)? != *catalog {
        return Err(INVALID.into());
    }
    Ok(())
}

fn read_revision(root: &Path, entry: &V) -> Result<V> {
    let rev = string(&entry["revision"]);
    if rev.len() != 64 || !rev.bytes().all(|b| b.is_ascii_hexdigit()) {
        return Err(INVALID.into());
    }
    if root.join("records").is_symlink() {
        return Err(INVALID.into());
    }
    let data = json_file(&root.join("records").join(format!("{rev}.json")))?;
    if digest(&data) != rev || part_hashes(&data) != entry["hashes"] {
        return Err(INVALID.into());
    }
    Ok(data)
}

#[cfg(test)]
mod tests;
