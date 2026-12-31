use crate::center::MovieProof;
use crate::courses::*;
use crate::{bad, conflict, id, inputs, missing, models::Models, now, string, Error, Result};
use serde_json::{json, Value as V};
use std::{
    collections::{BTreeMap, HashMap, HashSet},
    fs,
    io::Write,
    path::{Path, PathBuf},
    sync::{Arc, Weak},
    time::SystemTime,
};

use uuid::Uuid;

// Apply a protected ACL to the empty temporary file *before* writing secrets.
// On Unix tempfile already uses 0600. On Windows OW denotes this file's owner.
#[cfg(windows)]
pub fn restrict_access(path: &Path) -> std::io::Result<()> {
    use std::{os::windows::ffi::OsStrExt, ptr};
    use windows_sys::Win32::{
        Foundation::LocalFree,
        Security::{
            Authorization::{
                ConvertStringSecurityDescriptorToSecurityDescriptorW, SDDL_REVISION_1,
            },
            SetFileSecurityW, DACL_SECURITY_INFORMATION, PROTECTED_DACL_SECURITY_INFORMATION,
        },
    };
    let name: Vec<u16> = path.as_os_str().encode_wide().chain([0]).collect();
    let acl: Vec<u16> = "D:P(A;;FA;;;OW)".encode_utf16().chain([0]).collect();
    let mut descriptor = ptr::null_mut();
    // SAFETY: both strings are NUL-terminated and live through the calls.
    // The descriptor is owned by LocalAlloc and freed once on either result.
    unsafe {
        if ConvertStringSecurityDescriptorToSecurityDescriptorW(
            acl.as_ptr(),
            SDDL_REVISION_1,
            &mut descriptor,
            ptr::null_mut(),
        ) == 0
        {
            return Err(std::io::Error::last_os_error());
        }
        let ok = SetFileSecurityW(
            name.as_ptr(),
            DACL_SECURITY_INFORMATION | PROTECTED_DACL_SECURITY_INFORMATION,
            descriptor,
        );
        let result = if ok == 0 {
            Err(std::io::Error::last_os_error())
        } else {
            Ok(())
        };
        LocalFree(descriptor);
        result
    }
}
/// Copy the exact bytes, including line endings. A failed or interrupted
/// migration must never leave a partial file that looks authoritative.
pub fn migrate_private_file(old: &Path, new: &Path) -> std::io::Result<bool> {
    use std::io::ErrorKind;
    match fs::symlink_metadata(new) {
        Ok(m) if m.is_file() => return Ok(false),
        Ok(_) => return Err(std::io::Error::other("Invalid settings destination")),
        Err(e) if e.kind() == ErrorKind::NotFound => (),
        Err(e) => return Err(e),
    }
    let bytes = match fs::read(old) {
        Ok(b) => b,
        Err(e) if e.kind() == ErrorKind::NotFound => return Ok(false),
        Err(e) => return Err(e),
    };
    let parent = new.parent().unwrap_or(Path::new("."));
    fs::create_dir_all(parent)?;
    let mut tmp = tempfile::NamedTempFile::new_in(parent)?;
    #[cfg(windows)]
    restrict_access(tmp.path())?;
    tmp.write_all(&bytes)?;
    tmp.as_file().sync_all()?;
    if fs::read(tmp.path())? != bytes || fs::read(old)? != bytes {
        return Err(std::io::Error::other("Settings verification failed"));
    }
    tmp.persist_noclobber(new).map_err(|e| e.error)?;
    Ok(true)
}

pub fn private_text(path: &Path, text: &str) -> Result<()> {
    write_text(path, text, true)
}
fn atomic(path: &Path, text: &str) -> Result<()> {
    write_text(path, text, false)
}
fn write_text(path: &Path, text: &str, _private: bool) -> Result<()> {
    let parent = path.parent().unwrap_or(Path::new("."));
    fs::create_dir_all(parent)?;
    let mut tmp = tempfile::Builder::new()
        .prefix(&format!(
            ".{}.",
            path.file_name().unwrap_or_default().to_string_lossy()
        ))
        .suffix(".tmp")
        .tempfile_in(parent)?;
    #[cfg(windows)]
    if _private {
        restrict_access(tmp.path())?;
    }
    #[cfg(windows)]
    let text = text.replace('\n', "\r\n");
    tmp.write_all(text.as_bytes())?;
    tmp.as_file().sync_all()?;
    tmp.persist(path).map_err(|e| e.error)?;
    Ok(())
}

fn migrate(data: &Path, workspace: &Path) -> Result<()> {
    let marker = workspace.join(".legacy-migration-v1.json");
    if marker.exists() || data == workspace {
        return Ok(());
    }
    fn copy_tree(src: &Path, dst: &Path) -> Result<()> {
        for entry in fs::read_dir(src)? {
            let entry = entry?;
            let target = dst.join(entry.file_name());
            let ty = entry.file_type()?;
            if ty.is_dir() {
                fs::create_dir(&target)?;
                copy_tree(&entry.path(), &target)?;
            } else if ty.is_file() {
                fs::copy(entry.path(), target)?;
            }
        }
        Ok(())
    }
    for name in ["items", "downloads"] {
        let src = data.join(name);
        let dst = workspace.join(name);
        if !src.is_dir() || (dst.exists() && fs::read_dir(&dst)?.next().is_some()) {
            continue;
        }
        let stage = tempfile::Builder::new()
            .prefix(".legacy-")
            .tempdir_in(workspace)?;
        copy_tree(&src, stage.path())?;
        if dst.exists() {
            fs::remove_dir(&dst)?;
        }
        fs::rename(stage.path(), dst)?;
    }
    atomic(
        &marker,
        &inputs::dumps(
            &json!({"version":1,"source":data,"completed_at":now()}),
            false,
        ),
    )
}
pub fn safe_id(s: &str) -> bool {
    !s.is_empty()
        && s.bytes()
            .all(|x| x.is_ascii_alphanumeric() || b"_.-".contains(&x))
}

/// Use the UNC spelling that Python's Path.resolve exposes in course records.
pub fn ordinary_unc_path(path: PathBuf) -> PathBuf {
    #[cfg(windows)]
    {
        use std::{
            ffi::OsString,
            os::windows::ffi::{OsStrExt, OsStringExt},
            path::{Component, Prefix},
        };
        if let Some(Component::Prefix(prefix)) = path.components().next() {
            if matches!(prefix.kind(), Prefix::VerbatimUNC(..)) {
                let wide: Vec<_> = path.as_os_str().encode_wide().collect();
                let ordinary: Vec<_> = [u16::from(b'\\'); 2]
                    .into_iter()
                    .chain(wide.into_iter().skip(8))
                    .collect();
                return OsString::from_wide(&ordinary).into();
            }
        }
    }
    path
}

fn legacy_instance_id(resolved: PathBuf, created_at: &str) -> String {
    let key = format!("{}:{created_at}", ordinary_unc_path(resolved).display());
    Uuid::new_v5(&Uuid::NAMESPACE_URL, key.as_bytes())
        .simple()
        .to_string()
}

struct Record {
    stamp: (SystemTime, u64),
    revision: Option<String>,
    // The full transcript can be hundreds of times larger than the summary.
    // Keep validated bytes, and share a parsed snapshot only while callers hold it.
    payload: Vec<u8>,
    snapshot: Weak<V>,
    header: V,
    // A local video's visibility depends on disk, never on the JSON stamp.
    send_verbatim: bool,
    summary: V,
    // A reference issued to an agent only names this exact validated record.
    // A reload, edit, service restart or library change invalidates it.
    study_ref: String,
    missing_sections: Vec<&'static str>,
    learning_started: bool,
    subtitle_count: usize,
    sort: SortKey,
    upgrade: bool,
}
impl Record {
    fn item(&mut self) -> Arc<V> {
        if let Some(v) = self.snapshot.upgrade() {
            return v;
        }
        let item = Arc::new(serde_json::from_slice(&self.payload).expect("validated JSON"));
        self.snapshot = Arc::downgrade(&item);
        item
    }
}

pub struct Library {
    pub root: PathBuf,
    pub data: PathBuf,
    pub models: Models,
    pub artifacts: crate::artifacts::Artifacts,
    pub errors: BTreeMap<String, String>,
    records: HashMap<String, Record>,
    center: Option<crate::center::Direct>,
}
pub type Probe = fn(&Path) -> Option<f64>;
pub type ProbeCallback<'a> = dyn Fn(&Path) -> Option<f64> + 'a;

impl Library {
    pub fn open(workspace: &Path, data: &Path, probe: Option<Probe>) -> Result<Self> {
        Self::open_with_probe(
            workspace,
            data,
            probe.as_ref().map(|probe| probe as &ProbeCallback<'_>),
        )
    }

    pub fn open_with_probe(
        workspace: &Path,
        data: &Path,
        probe: Option<&ProbeCallback<'_>>,
    ) -> Result<Self> {
        fs::create_dir_all(workspace)?;
        fs::create_dir_all(data)?;
        let mut lib = Self {
            root: dunce::canonicalize(workspace)?,
            data: dunce::canonicalize(data)?,
            models: Models::default(),
            artifacts: Default::default(),
            errors: BTreeMap::new(),
            records: HashMap::new(),
            center: None,
        };
        let _lock = lib.lock()?;
        migrate(&lib.data, &lib.root)?;
        fs::create_dir_all(lib.root.join("items"))?;
        lib.startup(probe)?;
        Ok(lib)
    }
    pub fn open_center(workspace: &Path, data: &Path, share: &Path, media: &Path) -> Result<Self> {
        let root = dunce::canonicalize(workspace)?;
        let data = dunce::canonicalize(data)?;
        let center = crate::center::Direct::open(&root, &data, share, media)?;
        let lib = Self {
            root,
            data,
            center: Some(center),
            models: Models::default(),
            errors: Default::default(),
            artifacts: Default::default(),
            records: Default::default(),
        };
        lib.state()?;
        Ok(lib)
    }
    pub fn media_root(&self) -> Option<&Path> {
        self.center.as_ref().map(|c| c.media())
    }
    pub fn contains(&self, id: &str) -> Result<bool> {
        if let Some(center) = &self.center {
            return Ok(center.catalog()?["entries"].get(id).is_some());
        }
        Ok(self.path(id)?.try_exists()?)
    }
    // Mutators take this advisory lock across revalidation and replacement.
    // The server additionally serializes access to the stamp cache.
    fn lock(&self) -> Result<fs::File> {
        if let Some(center) = &self.center {
            return center.lock();
        }
        let f = fs::File::options()
            .read(true)
            .write(true)
            .create(true)
            .truncate(false)
            .open(self.root.join(".navigator.lock"))?;
        f.lock()?;
        Ok(f)
    }
    fn path(&self, id: &str) -> Result<PathBuf> {
        if !safe_id(id) {
            return Err(missing("Course item not found"));
        }
        Ok(self.root.join("items").join(format!("{id}.json")))
    }
    fn cache(
        &mut self,
        id: &str,
        item: &V,
        stamp: (SystemTime, u64),
        revision: Option<String>,
        upgrade: bool,
    ) {
        let mut summary = summary(item);
        if let Some(rev) = &revision {
            summary["nas_revision"] = json!(rev);
        }
        let mut header = json!({});
        for key in [
            "id",
            "collection_title",
            "course_index",
            "sort_order",
            "duration",
            "local_video_path",
            "source_url",
            "video_source_type",
        ] {
            header[key] = item[key].clone();
        }
        let mut payload = Vec::new();
        serde_json::to_writer(&mut payload, item).unwrap();
        payload.shrink_to_fit();
        self.records.insert(
            id.into(),
            Record {
                stamp,
                revision,
                summary,
                study_ref: crate::id(),
                missing_sections: missing_sections(&item["study"]),
                learning_started: has_learning_content(&item["study"]),
                subtitle_count: item["transcript"].as_array().map_or(0, Vec::len),
                sort: sort_key(item),
                header,
                payload,
                snapshot: Weak::new(),
                send_verbatim: false,
                upgrade,
            },
        );
    }
    fn read_center(&mut self, id: &str, entry: &V) -> Result<&mut Record> {
        if !safe_id(id) || entry.is_null() {
            self.records.remove(id);
            return Err(missing("Course item not found"));
        }
        let rev = string(&entry["revision"]);
        if self
            .records
            .get(id)
            .is_none_or(|r| r.revision.as_deref() != Some(rev))
        {
            let item = self
                .center
                .as_ref()
                .unwrap()
                .course(&self.models, id, entry)?;
            self.cache(
                id,
                &item,
                (SystemTime::UNIX_EPOCH, 0),
                Some(rev.to_owned()),
                false,
            );
        }
        Ok(self.records.get_mut(id).unwrap())
    }
    fn read(&mut self, id: &str, metadata: Option<fs::Metadata>) -> Result<&mut Record> {
        if let Some(center) = &self.center {
            return self.read_center(id, &center.catalog()?["entries"][id]);
        }
        let path = self.path(id)?;
        let meta = match metadata.map_or_else(|| path.symlink_metadata(), Ok) {
            Ok(m) if m.is_file() => m,
            _ => {
                self.records.remove(id);
                return Err(missing("Course item not found"));
            }
        };
        let stamp = (meta.modified()?, meta.len());
        if self.records.get(id).is_none_or(|r| r.stamp != stamp) {
            let raw = fs::read_to_string(&path)?;
            let mut payload: V = serde_json::from_str(&raw).map_err(|e| json_failure(&raw, e))?;
            if !payload.is_object() {
                return Err(bad("ValueError: Course record must be a JSON object"));
            }
            if payload.get("instance_id").is_none() {
                payload["instance_id"] = json!(legacy_instance_id(
                    dunce::canonicalize(&path)?,
                    string(&payload["created_at"]),
                ));
            }
            let upgrade = payload["study"].is_object()
                && ["beginner_focus", "experienced_guidance"]
                    .iter()
                    .any(|k| payload["study"].get(*k).is_none());
            let item = self.models.validate("CourseItem", &payload).map_err(|e| {
                let n = e.1.as_array().map_or(1, Vec::len);
                bad(&format!(
                    "ValidationError: {n} validation error{} for CourseItem",
                    if n == 1 { "" } else { "s" }
                ))
            })?;
            if item["id"] != id {
                return Err(bad("ValueError: Course id does not match its filename"));
            }
            self.cache(id, &item, stamp, None, upgrade);
        }
        Ok(self.records.get_mut(id).unwrap())
    }
    pub fn get(&mut self, id: &str) -> Result<Arc<V>> {
        Ok(self.read(id, None)?.item())
    }
    fn scan(&mut self) -> Result<Vec<String>> {
        let mut ids = vec![];
        let mut errors = BTreeMap::new();
        if let Some(center) = &self.center {
            let catalog = center.catalog()?;
            for (key, entry) in catalog["entries"].as_object().unwrap() {
                if key == "@library" {
                    continue;
                }
                match self.read_center(key, entry) {
                    Ok(_) => ids.push(key.clone()),
                    Err(e) => {
                        errors.insert(key.clone(), string(&e.1).chars().take(200).collect());
                    }
                }
            }
        } else {
            for entry in fs::read_dir(self.root.join("items"))? {
                let entry = entry?;
                let p = entry.path();
                if p.extension().and_then(|x| x.to_str()) != Some("json")
                    || !entry.file_type()?.is_file()
                {
                    continue;
                }
                let Some(id) = p
                    .file_stem()
                    .and_then(|s| s.to_str())
                    .filter(|s| safe_id(s))
                else {
                    continue;
                };
                match self.read(id, entry.metadata().ok()) {
                    Ok(_) => ids.push(id.to_owned()),
                    Err(Error(404, _)) => (),
                    Err(e) => {
                        errors.insert(
                            format!("{id}.json"),
                            string(&e.1).chars().take(200).collect(),
                        );
                    }
                }
            }
        }
        let present: HashSet<_> = ids.iter().collect();
        self.records.retain(|k, _| present.contains(k));
        self.errors = errors;
        ids.sort_by(|a, b| {
            self.records[a]
                .sort
                .partial_cmp(&self.records[b].sort)
                .unwrap()
        });
        Ok(ids)
    }
    /// Inspect cached facts, not the source media or hundreds of parsed transcripts.
    pub fn study_catalog(&mut self) -> Result<Vec<V>> {
        Ok(self.scan()?.into_iter().map(|id| {
            let record = &self.records[&id];
            let s = &record.summary;
            let state = if record.subtitle_count == 0 {
                "needs_subtitles"
            } else if !record.learning_started {
                "ready"
            } else if record.missing_sections.is_empty() {
                "complete"
            } else {
                "partial"
            };
            json!({"id":id, "course_ref":record.study_ref, "title":s["title"],
                "translated_title":s["translated_title"], "collection":s["collection_title"],
                "group":s["collection_group_title"], "created_at":s["created_at"],
                "subtitle_count":record.subtitle_count, "state":state, "missing":record.missing_sections})
        }).collect())
    }

    pub fn study_course(&mut self, reference: &str) -> Result<Arc<V>> {
        let stale = || conflict("课程库或课程已更改，请重新用 course_list 选择课程。");
        let id = self
            .records
            .iter()
            .find(|(_, r)| r.study_ref == reference)
            .map(|(key, _)| key.clone())
            .ok_or_else(stale)?;
        let item = self.get(&id)?;
        if self.records[&id].study_ref != reference {
            return Err(stale());
        }
        Ok(item)
    }

    pub fn summaries(&mut self) -> Result<V> {
        let ids = self.scan()?;
        Ok(V::Array(
            ids.into_iter()
                .map(|id| available(self.records[&id].summary.clone(), &self.root))
                .collect(),
        ))
    }

    // Build the legacy full-list response one record at a time. Only reuse
    // bytes proven equal after title, duration and translation normalization.
    pub fn items_json(&mut self) -> Result<Vec<u8>> {
        self.items_with(|_| None)
    }
    pub fn items_with(&mut self, mut overlay: impl FnMut(&str) -> Option<V>) -> Result<Vec<u8>> {
        let ids = self.scan()?;
        let mut out = Vec::with_capacity(
            2 + ids
                .iter()
                .map(|id| self.records[id].payload.len() + 1)
                .sum::<usize>(),
        );
        out.push(b'[');
        for (index, key) in ids.iter().enumerate() {
            if index > 0 {
                out.push(b',');
            }
            if let Some(v) = overlay(key) {
                serde_json::to_writer(&mut out, &response(&v, &self.root)).unwrap();
                continue;
            }
            let r = self.records.get_mut(key).unwrap();
            if !r.send_verbatim {
                let item = r.item();
                let projected = response(&item, &self.root);
                if item["local_video_path"].is_string() || projected != *item {
                    serde_json::to_writer(&mut out, &projected).unwrap();
                    continue;
                }
                r.send_verbatim = true;
            }
            out.extend_from_slice(&r.payload);
        }
        out.push(b']');
        Ok(out)
    }
    fn startup(&mut self, probe: Option<&ProbeCallback<'_>>) -> Result<()> {
        let ids = self.scan()?;
        let mut next = ids
            .iter()
            .filter_map(|key| {
                let v = &self.records[key].header;
                if string(&v["collection_title"]).trim().is_empty() {
                    v["course_index"].as_f64()
                } else {
                    None
                }
            })
            .reduce(f64::max)
            .unwrap_or(0.)
            + 1.;
        for key in ids {
            let r = &self.records[&key];
            let v = &r.header;
            let mut updates = json!({});
            if !external(v) && v["local_video_path"].is_string() {
                if let Some(path) = recover_path(v, &self.root) {
                    updates["local_video_path"] = json!(path);
                }
            }
            let path = if external(v) {
                None
            } else {
                video_path(v, &self.root)
            };
            updates["video_source_type"] = json!(if external(v) {
                "external"
            } else if local(v) || path.is_some() || updates["local_video_path"].is_string() {
                "workspace"
            } else {
                "remote"
            });
            if local(v) {
                if v["course_index"].is_null() {
                    updates["course_index"] = json!(next);
                    next += 1.;
                }
                if v["sort_order"].is_null() {
                    updates["sort_order"] = v
                        .get("course_index")
                        .filter(|x| !x.is_null())
                        .unwrap_or(&updates["course_index"])
                        .clone();
                }
                if v["duration"].is_null() {
                    if let Some(probe) = probe {
                        let path = path.or_else(|| {
                            updates["local_video_path"]
                                .as_str()
                                .map(|s| self.root.join(s))
                        });
                        if let Some(n) = path.as_deref().and_then(probe) {
                            updates["duration"] = json!(n);
                        }
                    }
                }
            }
            if r.upgrade || updates.as_object().unwrap().iter().any(|(k, x)| v[k] != *x) {
                let mut item = serde_json::from_slice::<V>(&r.payload).expect("validated JSON");
                item.as_object_mut()
                    .unwrap()
                    .extend(updates.as_object().unwrap().clone());
                self.write(&item)?;
            }
        }
        Ok(())
    }
    fn save_course(&mut self, mut item: V, proof: Option<&MovieProof>) -> Result<V> {
        let key = string(&item["id"]);
        if let Some(center) = &self.center {
            let expected = self.records.get(key).and_then(|r| r.revision.as_deref());
            let revision = center.write(&self.models, &item, expected, proof)?;
            self.records.remove(key);
            item["nas_revision"] = json!(revision);
        } else {
            self.write(&item)?;
        }
        Ok(item)
    }
    fn write(&mut self, item: &V) -> Result<()> {
        debug_assert!(self.center.is_none());
        let key = string(&item["id"]);
        let path = self.path(key)?;
        atomic(&path, &inputs::dumps(item, true))?;
        self.records.remove(key);
        Ok(())
    }
    pub fn create(&mut self, value: &V) -> Result<V> {
        self.create_with_movie(value, None)
    }
    pub fn create_with_movie(&mut self, value: &V, proof: Option<&MovieProof>) -> Result<V> {
        let _lock = self.lock()?;
        let item = self.models.validate("CourseItem", value)?;
        if self.contains(string(&item["id"]))? {
            return Err(conflict("Course already exists; reload before updating"));
        }
        self.records.remove(string(&item["id"]));
        self.save_course(item, proof)
    }
    pub fn validate_snapshot(&mut self, expected: &V) -> Result<Arc<V>> {
        let item = self.get(string(&expected["id"]));
        match item {
            Ok(v) if v["instance_id"] == expected["instance_id"] => Ok(v),
            Ok(_) | Err(Error(404, _)) => Err(conflict(
                "Course was deleted or replaced; discard this result",
            )),
            Err(e) => Err(e),
        }
    }
    pub fn update(&mut self, expected: &V, changes: V, guard: Option<fn(&V) -> V>) -> Result<V> {
        self.update_with_movie(expected, changes, guard, None)
    }
    pub fn update_with_movie(
        &mut self,
        expected: &V,
        changes: V,
        guard: Option<fn(&V) -> V>,
        proof: Option<&MovieProof>,
    ) -> Result<V> {
        let _lock = self.lock()?;
        let current = self.validate_snapshot(expected)?;
        if guard.is_some_and(|f| f(&current) != f(expected)) {
            return Err(conflict(
                "Course inputs changed; generate again from the updated course",
            ));
        }
        let mut updated = (*current).clone();
        for (k, x) in changes.as_object().ok_or_else(|| bad("Expected changes"))? {
            if k == "id" || k == "instance_id" {
                return Err(bad("Course identity cannot be changed"));
            }
            if current[k] != expected[k] && current[k] != *x {
                return Err(conflict(&format!(
                    "Course field '{k}' changed; reload before saving"
                )));
            }
            updated[k] = x.clone();
        }
        let item = self.models.validate("CourseItem", &updated)?;
        self.save_course(item, proof)
    }
    pub fn state(&self) -> Result<V> {
        if let Some(center) = &self.center {
            return self.models.validate("LibraryState", &center.state()?);
        }
        let path = self.root.join("library-state.json");
        let value = if path.exists() {
            serde_json::from_slice(&fs::read(path)?).map_err(|_| bad("Invalid library state"))?
        } else {
            json!({})
        };
        self.models.validate("LibraryState", &value)
    }
    pub fn save_state(&self, v: V) -> Result<V> {
        self.save_state_if(v, None)
    }
    pub fn save_state_if(&self, mut v: V, expected: Option<&V>) -> Result<V> {
        let _lock = self.lock()?;
        for (_, val) in v.as_object_mut().unwrap() {
            if let Some(arr) = val.as_array_mut() {
                let mut seen = HashSet::new();
                arr.retain_mut(|x| {
                    let s = string(x).trim().to_owned();
                    *x = json!(s);
                    !s.is_empty() && seen.insert(s)
                });
            } else if let Some(m) = val.as_object_mut() {
                *m = m
                    .iter()
                    .filter_map(|(k, x)| {
                        let k = k.trim();
                        let s = string(x).trim();
                        (!k.is_empty() && !s.is_empty()).then(|| (k.to_owned(), json!(s)))
                    })
                    .collect();
            }
        }
        if let Some(center) = &self.center {
            let old = self.state()?;
            if v == old {
                return Ok(v);
            }
            if expected.is_some_and(|previous| previous != &old) {
                return Err(conflict("另一台设备已修改专辑，请刷新课程库再调整顺序。"));
            }
            center.save_state(&v)?;
            return Ok(v);
        }
        atomic(
            &self.root.join("library-state.json"),
            &inputs::dumps(&v, true),
        )?;
        Ok(v)
    }
    pub fn snapshots(&mut self) -> Result<Vec<Arc<V>>> {
        let ids = self.scan()?;
        Ok(ids
            .into_iter()
            .map(|id| self.records.get_mut(&id).unwrap().item())
            .collect())
    }
    pub fn import_key(&self, preferred: &str) -> Result<String> {
        let safe: String = preferred
            .chars()
            .map(|c| {
                if c.is_ascii_alphanumeric() || c == '-' || c == '_' {
                    c
                } else {
                    '-'
                }
            })
            .collect();
        let base = safe.trim_matches(['-', '_']);
        let base = if base.is_empty() { "course" } else { base };
        let mut key = base.to_owned();
        let mut i = 1;
        while self.contains(&key)? {
            key = match i {
                1 => format!("{base}-imported"),
                2..=9999 => format!("{base}-imported-{i}"),
                _ => format!("{base}-imported-{}", &id()[..8]),
            };
            i += 1;
        }
        Ok(key)
    }
    pub fn import(&mut self, pkg: &V) -> Result<V> {
        if pkg["version"] != 1 {
            return Err(bad("Unsupported course package"));
        }
        let entries = pkg["items"].as_array().unwrap();
        if entries.is_empty() {
            return Err(bad("Course package is empty"));
        }
        let created = now();
        let mut items = vec![];
        for entry in entries {
            let mut v = entry.clone();
            v["transcript"] = transcript(&v["transcript"])?;
            let preferred = [
                &v["id"],
                &v["metadata"]["id"],
                &v["title"],
                &v["source_url"],
            ]
            .into_iter()
            .map(string)
            .find(|s| !s.is_empty())
            .unwrap_or_default();
            let key = self.import_key(preferred)?;
            v["id"] = json!(key);
            let title = string(&v["title"]).trim();
            v["title"] = if title.is_empty() {
                v["metadata"].get("title").unwrap_or(&v["id"]).clone()
            } else {
                json!(title)
            };
            v["custom_title"] = json!(true);
            v["transcript_source"] = json!("imported");
            if string(&v["created_at"]).is_empty() {
                v["created_at"] = json!(created);
            }
            for k in ["collection_group_title", "collection_title"] {
                v[k] = json!(string(&v[k]).trim());
            }
            v["duration"] = duration(&v);
            let saved = self.create(&v)?;
            items.push(response(&saved, &self.root));
        }
        let msg = string(&pkg["message"]).trim();
        Ok(json!({"items":items,"message":(!msg.is_empty()).then_some(msg)}))
    }
    pub fn ensure_current(item: &V, revision: Option<&str>) -> Result<()> {
        if item["nas_revision"].is_string() && revision.is_some_and(|s| item["nas_revision"] != s) {
            return Err(conflict("另一台设备已修改这门课，请刷新后再试。"));
        }
        Ok(())
    }
    pub fn delete(&mut self, key: &str) -> Result<Arc<V>> {
        self.delete_if(key, None)
    }
    pub fn delete_if(&mut self, key: &str, revision: Option<&str>) -> Result<Arc<V>> {
        let _lock = self.lock()?;
        let item = self.get(key)?;
        Self::ensure_current(&item, revision)?;
        if let Some(center) = &self.center {
            let expected = self.records[key].revision.as_deref().unwrap();
            center.delete(key, expected)?;
            self.records.remove(key);
            return Ok(item);
        }
        fs::remove_file(self.path(key)?)?;
        self.records.remove(key);
        if !external(&item) {
            if let Some(p) = video_path(&item, &self.root) {
                fs::remove_file(p)?;
            }
            if let Ok(downloads) = dunce::canonicalize(self.root.join("downloads")) {
                for p in matching_files(&downloads, key) {
                    fs::remove_file(p)?;
                }
                self.remove_child(&downloads, string(&item["instance_id"]))?;
            }
        }
        self.remove_child(&self.data.join("subtitles"), key)?;
        Ok(item)
    }
    pub fn detach(&mut self, v: &V) -> Result<V> {
        if external(v) {
            return Err(bad(
                "Linked video imports must be deleted from the course library",
            ));
        }
        let _lock = self.lock()?;
        let current = self.validate_snapshot(v)?;
        if inputs::media_input(&current) != inputs::media_input(v) {
            return Err(conflict(
                "Video binding changed; reload before deleting the cached video",
            ));
        }
        let mut next = (*current).clone();
        next["local_video_path"] = V::Null;
        next["video_source_type"] = json!(if local(v) { "workspace" } else { "remote" });
        next["media_revision"] = json!(v["media_revision"]
            .as_u64()
            .unwrap_or_default()
            .saturating_add(1));
        if self.center.is_some() {
            return self.save_course(next, None);
        } else {
            self.commit_detach(v, &next, Self::write)?;
        }
        Ok(next)
    }
    fn commit_detach(
        &mut self,
        v: &V,
        next: &V,
        write: impl FnOnce(&mut Self, &V) -> Result<()>,
    ) -> Result<()> {
        if let Some(path) = video_path(v, &self.root) {
            let retired = path.with_file_name(format!(".{}.retired", id()));
            fs::rename(&path, &retired)?;
            if let Err(e) = write(self, next) {
                fs::rename(retired, path)?;
                return Err(e);
            }
            fs::remove_file(retired)?;
        } else {
            write(self, next)?
        }
        Ok(())
    }
    fn remove_child(&self, root: &Path, name: &str) -> Result<()> {
        let p = root.join(name);
        if name != "."
            && name != ".."
            && !root.is_symlink()
            && !p.is_symlink()
            && p.is_dir()
            && dunce::canonicalize(&p)?.parent() == Some(root)
        {
            self.artifacts.remove_tree(&p)?
        }
        Ok(())
    }
}
/// Translate serde's byte column to CPython's Unicode character offset.
pub fn json_error(raw: &str, e: &serde_json::Error) -> (&'static str, usize) {
    let msg = e.to_string();
    let mut pos = raw
        .split_inclusive('\n')
        .take(e.line().saturating_sub(1))
        .map(str::len)
        .sum::<usize>()
        + e.column().saturating_sub(usize::from(!e.is_eof()));
    pos = raw.floor_char_boundary(pos.min(raw.len()));
    let prior = raw[..pos].trim_end();
    let reason = if msg.starts_with("key must be a string")
        || (msg.starts_with("trailing comma") && raw[pos..].starts_with('}'))
        || (msg.contains("parsing an object") && prior.ends_with(['{', ',']))
    {
        "Expecting property name enclosed in double quotes"
    } else if msg.starts_with("expected ':'") || msg.starts_with("expected `:`") {
        "Expecting ':' delimiter"
    } else if msg.starts_with("trailing characters") {
        "Extra data"
    } else if msg.contains("EOF while parsing a string") {
        let mut escaped = false;
        for (index, c) in raw.char_indices() {
            if !escaped && c == '"' {
                pos = index;
            }
            escaped = !escaped && c == '\\';
        }
        "Unterminated string starting at"
    } else if msg.starts_with("expected `,`")
        || (msg.contains("EOF while parsing")
            && !prior.ends_with(['[', ':', ','])
            && !prior.is_empty())
    {
        "Expecting ',' delimiter"
    } else {
        if msg.starts_with("expected ident") {
            pos = prior
                .trim_end_matches(|c: char| c.is_ascii_alphabetic())
                .len();
        }
        "Expecting value"
    };
    (reason, raw[..pos].chars().count())
}

fn json_failure(raw: &str, e: serde_json::Error) -> Error {
    let (reason, pos) = json_error(raw, &e);
    let (mut line, mut col) = (1, 1);
    for c in raw.chars().take(pos) {
        if c == '\n' {
            line += 1;
            col = 1;
        } else {
            col += 1
        }
    }
    bad(&format!(
        "JSONDecodeError: {reason}: line {line} column {col} (char {pos})"
    ))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn failed_detach_restores_video_and_record() {
        let d = tempfile::tempdir().unwrap();
        let p = d.path();
        let mut lib = Library::open(p, p, None).unwrap();
        fs::create_dir(p.join("downloads")).unwrap();
        let path = p.join("downloads/a.mp4");
        fs::write(&path, b"video").unwrap();
        let item=lib.create(&json!({"id":"a","source_url":"local-video://a","created_at":"now","title":"x","local_video_path":"downloads/a.mp4"})).unwrap();
        let mut next = item.clone();
        next["local_video_path"] = V::Null;
        let result = lib.commit_detach(&item, &next, |_, _| {
            assert!(!path.exists());
            Err(bad("disk full"))
        });
        assert!(result.is_err());
        assert_eq!(fs::read(path).unwrap(), b"video");
        assert_eq!(*lib.get("a").unwrap(), item);
    }
}

#[cfg(all(test, windows))]
#[test]
fn legacy_unc_instance_id_matches_python() {
    // uuid5(NAMESPACE_URL, str(Path(...).resolve()) + ":" + created_at)
    let resolved = Path::new(r"\\?\UNC\server\share\Workspace\items\course.json");
    assert_eq!(
        ordinary_unc_path(resolved.into()),
        Path::new(r"\\server\share\Workspace\items\course.json")
    );
    assert_eq!(
        legacy_instance_id(resolved.into(), "2026-01-01T00:00:00Z"),
        "6b20c8548a245320ba3270f8d426df73"
    );
}
