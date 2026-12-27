//! Direct access to an existing v1 center. No local items mirror, import,
//! legacy migration, or startup rewrites are allowed on this path.
use super::*;
use crate::{bad, conflict, missing, Error, Result as CoreResult};
use uuid::Uuid;

pub(crate) struct Direct {
    layout: Center,
    media: PathBuf,
    identity: String,
}
fn error(message: String) -> Error {
    if message == RELOAD {
        conflict(RELOAD)
    } else {
        Error(503, json!(message))
    }
}
fn read_catalog(root: &Path) -> CoreResult<V> {
    let v = json_file(&root.join("catalog.json")).map_err(error)?;
    if v["format"] != 1
        || string(&v["center"]).is_empty()
        || !v["entries"].as_object().is_some_and(|entries| {
            entries.iter().all(|(key, entry)| {
                (key == ORDER || (safe_id(key) && !key.starts_with('.')))
                    && entry["id"] == key.as_str()
                    && entry["revision"].is_string()
            })
        })
    {
        return Err(bad(INVALID));
    }
    Ok(v)
}

impl Direct {
    pub(crate) fn open(
        workspace: &Path,
        support: &Path,
        share: &Path,
        media: &Path,
    ) -> CoreResult<Self> {
        let share = dunce::canonicalize(share)?;
        let media = dunce::canonicalize(media)?;
        let directory = workspace
            .strip_prefix(&share)
            .map_err(|_| bad(INVALID))?
            .to_str()
            .ok_or_else(|| bad(INVALID))?
            .replace('\\', "/");
        relative(&directory).map_err(error)?;
        if !media.is_dir()
            || !media.starts_with(&share)
            || media.starts_with(workspace)
            || workspace.starts_with(&media)
            || support.starts_with(&share)
            || share.starts_with(support)
        {
            return Err(bad(INVALID));
        }
        let catalog = read_catalog(workspace)?;
        Ok(Self {
            layout: Center {
                workspace: workspace.to_owned(),
                support: support.to_owned(),
                share,
                directory,
            },
            media,
            identity: string(&catalog["center"]).into(),
        })
    }

    pub(crate) fn catalog(&self) -> CoreResult<V> {
        let c = read_catalog(&self.layout.workspace)?;
        if c["center"] != self.identity {
            return Err(conflict("中心库已更换，请检查挂载后重新连接。"));
        }
        Ok(c)
    }

    pub(crate) fn lock(&self) -> CoreResult<File> {
        lock(&self.layout.workspace.join(".write.lock")).map_err(conflict_owned)
    }

    pub(crate) fn media(&self) -> &Path {
        &self.media
    }

    // Only relative paths under the configured read-only media mount, or
    // managed files inside this center. A missing linked movie does not
    // make the transcript and study notes inaccessible.
    fn resolve(&self, key: &str) -> CoreResult<(PathBuf, bool)> {
        let raw = Path::new(relative(key).map_err(error)?);
        let path = self.layout.share.join(raw);
        let managed = ["videos", "downloads"]
            .iter()
            .any(|name| path.starts_with(self.layout.workspace.join(name)));
        if (!managed && !path.starts_with(&self.media)) || !valid_movie(&path) {
            return Err(bad(INVALID));
        }
        let mut dir = self.layout.share.clone();
        for name in raw.components() {
            dir.push(name);
            match dir.symlink_metadata() {
                Ok(meta) if meta.is_symlink() || (dir == path && !meta.is_file()) => {
                    return Err(bad(INVALID))
                }
                Err(e) if e.kind() != io::ErrorKind::NotFound => return Err(e.into()),
                _ => {}
            }
        }
        Ok((path, managed))
    }

    pub(crate) fn course(&self, models: &Models, key: &str, entry: &V) -> CoreResult<V> {
        let parts = read_revision(&self.layout.workspace, entry).map_err(error)?;
        let mut v = self
            .layout
            .materialize(models, key, &parts, &V::Null, false, &mut V::Null)
            .map_err(error)?;
        let instance = entry["instance_id"]
            .as_str()
            .map(str::to_owned)
            .unwrap_or_else(|| {
                let stable = json!([self.identity, key, v["created_at"]]);
                Uuid::new_v5(&Uuid::NAMESPACE_URL, stable.to_string().as_bytes())
                    .simple()
                    .to_string()
            });
        if !safe_id(&instance) || instance.starts_with('.') {
            return Err(bad(INVALID));
        }
        v["instance_id"] = json!(instance);
        v["media_revision"] = json!(entry["media_revision"].as_u64().unwrap_or(0));
        v["source_identity"] = entry["source_identity"].clone();
        if !parts["video"].is_null() {
            let (path, managed) = self.resolve(string(&parts["video"]["share"]))?;
            if managed {
                v["local_video_path"] = json!(path
                    .strip_prefix(&self.layout.workspace)
                    .map_err(|_| bad(INVALID))?);
                v["video_source_type"] = json!("workspace");
            } else {
                v["local_video_path"] = json!(path);
                v["video_source_type"] = json!("external");
            }
        }
        let mut item = models.validate("CourseItem", &v)?;
        item["nas_revision"] = entry["revision"].clone();
        Ok(item)
    }

    fn video(&self, item: &V, old: &V, proof: Option<&MovieProof>) -> CoreResult<V> {
        let Some(raw) = item["local_video_path"].as_str().filter(|s| !s.is_empty()) else {
            return Ok(V::Null);
        };
        let path = self.layout.workspace.join(raw);
        let key = path
            .strip_prefix(&self.layout.share)
            .map_err(|_| bad(INVALID))?
            .to_str()
            .ok_or_else(|| bad(INVALID))?
            .replace('\\', "/");
        let (file, managed) = self.resolve(&key)?;
        if old["share"] == key {
            return Ok(old.clone());
        }
        if !file.is_file() || managed == courses::external(item) {
            return Err(bad("课程视频不在可用的 NAS 目录中。"));
        }
        if !managed {
            return Ok(json!({"share":key}));
        }
        let before = stamp(&file).map_err(error)?;
        let sha = if let Some(proof) = proof {
            if proof.stamp != before || proof.path != canonical(&file).map_err(error)? {
                return Err(conflict(RELOAD));
            }
            proof.sha.clone()
        } else {
            file_digest(&file).map_err(error)?
        };
        if stamp(&file).map_err(error)? != before {
            return Err(conflict(RELOAD));
        }
        Ok(json!({"share":key,"sha256":sha,"bytes":before[1]}))
    }

    pub(crate) fn write(
        &self,
        models: &Models,
        item: &V,
        expected: Option<&str>,
        proof: Option<&MovieProof>,
    ) -> CoreResult<String> {
        let id = string(&item["id"]);
        if !safe_id(id) || id.starts_with('.') {
            return Err(bad(INVALID));
        }
        let mut catalog = self.catalog()?;
        let before = digest(&catalog);
        let entry = &catalog["entries"][id];
        if expected != entry["revision"].as_str() {
            return Err(conflict(RELOAD));
        }
        let old = if entry.is_null() {
            V::Null
        } else {
            read_revision(&self.layout.workspace, entry).map_err(error)?
        };
        // Project exactly the same shareable parts as desktop sync. Never
        // put cookies, temporary playback URLs or model settings in records.
        let mut without_video = item.clone();
        without_video["local_video_path"] = V::Null;
        let mut parts = self
            .layout
            .local(without_video, models, &V::Null)
            .map_err(error)?
            .parts;
        let video = self.video(item, &old["video"], proof)?;
        if !video.is_null() {
            parts["video"] = video;
        }
        write_revision(&self.layout.workspace, &mut catalog, id, &parts).map_err(error)?;
        let summary = &mut catalog["entries"][id];
        for field in ["instance_id", "media_revision", "source_identity"] {
            summary[field] = item[field].clone();
        }
        let revision = string(&summary["revision"]).to_owned();
        publish(&self.layout.workspace, &mut catalog, Some(before)).map_err(error)?;
        Ok(revision)
    }

    pub(crate) fn state(&self) -> CoreResult<V> {
        let catalog = self.catalog()?;
        let entry = &catalog["entries"][ORDER];
        if entry.is_null() {
            return Ok(json!({}));
        }
        let value = read_revision(&self.layout.workspace, entry).map_err(error)?;
        if value["info"] != catalog["library"] {
            return Err(bad(INVALID));
        }
        Ok(value["info"].clone())
    }
    pub(crate) fn save_state(&self, v: &V) -> CoreResult<()> {
        let mut catalog = self.catalog()?;
        let before = digest(&catalog);
        write_revision(
            &self.layout.workspace,
            &mut catalog,
            ORDER,
            &json!({"info":v}),
        )
        .map_err(error)?;
        publish(&self.layout.workspace, &mut catalog, Some(before)).map_err(error)
    }

    // Removal only retires a catalog entry. Both linked and managed movies
    // may be shared by other courses, revisions and offline clients.
    pub(crate) fn delete(&self, id: &str, expected: &str) -> CoreResult<()> {
        let mut catalog = self.catalog()?;
        let before = digest(&catalog);
        if catalog["entries"][id]["revision"] != expected {
            return Err(conflict(RELOAD));
        }
        catalog["entries"]
            .as_object_mut()
            .unwrap()
            .shift_remove(id)
            .ok_or_else(|| missing("Course item not found"))?;
        publish(&self.layout.workspace, &mut catalog, Some(before)).map_err(error)
    }
}
fn conflict_owned(s: String) -> Error {
    conflict(&s)
}
