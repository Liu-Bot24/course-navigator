use crate::{processes as proc, sources, Service};
use axum::{
    extract::{Multipart, State},
    response::{IntoResponse, Response},
    Json,
};
use navigator_core::{
    artifacts::Operation, bad, courses, inputs::media_input, models::source_error, string, Error,
    Result,
};
use serde_json::{json, Value as V};
use std::path::{Path, PathBuf};
use tokio::io::AsyncWriteExt;

pub const EXTENSIONS: &[&str] = &["avi", "m4v", "mkv", "mov", "mp4", "webm", "wmv"];
fn extension(path: &Path) -> Result<String> {
    let ext = path
        .extension()
        .unwrap_or_default()
        .to_string_lossy()
        .to_lowercase();
    if !EXTENSIONS.contains(&ext.as_str()) {
        return Err(bad("Unsupported local video file type"));
    }
    Ok(ext)
}
fn validate(path: &Path) -> Result<PathBuf> {
    if !path.is_file() {
        return Err(bad("Local video file not found"));
    }
    extension(path)?;
    Ok(dunce::canonicalize(path)?)
}
pub fn prepare(s: &Service, item: &V) -> Result<Operation> {
    let lib = s.lib.lock().unwrap();
    let downloads = lib.root.join("downloads");
    std::fs::create_dir_all(&downloads)?;
    Ok(lib
        .artifacts
        .prepare(&downloads, &[string(&item["instance_id"])])?)
}
pub fn relative(s: &Service, op: &Operation, path: &Path) -> Result<V> {
    let file = dunce::canonicalize(path)?;
    if !file.is_file() || !file.starts_with(op.path()) {
        return Err(bad(
            "Downloaded video is outside its task directory or is missing",
        ));
    }
    let lib = s.lib.lock().unwrap();
    let downloads = dunce::canonicalize(lib.root.join("downloads"))?;
    if !file.starts_with(downloads) {
        return Err(bad("Invalid video path"));
    }
    Ok(match file.strip_prefix(&lib.root) {
        Ok(relative) => json!(relative),
        Err(_) => json!(navigator_core::library::ordinary_unc_path(file)),
    })
}
async fn duration(s: &Service, path: &Path) -> V {
    #[cfg(feature = "test-runner")]
    if let Some(f) = crate::fake::runner() {
        return f.values["duration"].clone();
    }
    json!(proc::probe(&s.environment(), path, &s.stop).await)
}
fn new_item(s: &Service, path: &Path, external: bool) -> Result<V> {
    let stem = path.file_stem().unwrap_or_default().to_string_lossy();
    let mut lib = s.lib.lock().unwrap();
    let key = lib.import_key(&stem)?;
    let index = sources::next(&lib.snapshots()?, &V::Null);
    let scheme = if external { "external" } else { "local" };
    lib.models.validate("CourseItem",&json!({
 "id":key,"source_url":format!("{scheme}-video://{key}"),"title":if stem.trim().is_empty(){"Local video"}else{stem.trim()},
 "custom_title":true,"collection_title":"","course_index":index,"sort_order":index,
 "created_at":navigator_core::now(),"video_source_type":if external{"external"}else{"workspace"}
 }))
}
fn save(s: &Service, item: &V, op: Option<Operation>) -> Result<V> {
    let mut lib = s.lib.lock().unwrap();
    let saved = lib.create(item)?;
    if let Some(op) = op {
        op.commit()
    }
    Ok(courses::response(&saved, &lib.root))
}
async fn upload_file(s: Service, mut multipart: Multipart) -> Result<V> {
    let _guard = s.imports.lock().await;
    let malformed = || bad("There was an error parsing the body");
    while let Some(mut field) = multipart.next_field().await.map_err(|_| malformed())? {
        if field.name() != Some("file") {
            continue;
        }
        let filename = PathBuf::from(
            field
                .file_name()
                .filter(|v| !v.is_empty())
                .ok_or_else(|| bad("Local video file is required"))?,
        );
        let ext = extension(&filename)?;
        let mut item = new_item(&s, &filename, false)?;
        let op = prepare(&s, &item)?;
        let path = op.path().join(format!("{}.{ext}", string(&item["id"])));
        let mut out = tokio::fs::File::create(&path).await?;
        while let Some(data) = field.chunk().await.map_err(|_| malformed())? {
            out.write_all(&data).await?
        }
        out.flush().await?;
        drop(out);
        item["local_video_path"] = relative(&s, &op, &path)?;
        item["duration"] = duration(&s, &path).await;
        return save(&s, &item, Some(op));
    }
    Err(Error(
        422,
        json!([{"type":"missing","loc":["body","file"],"msg":"Field required","input":null}]),
    ))
}
pub async fn upload(State(s): State<Service>, multipart: Multipart) -> Response {
    upload_file(s, multipart)
        .await
        .map(|v| Json(v).into_response())
        .unwrap_or_else(crate::failure)
}
async fn picker(s: &Service, multiple: bool) -> Result<Vec<PathBuf>> {
    #[cfg(feature = "test-runner")]
    if let Some(f) = crate::fake::runner() {
        return f.picker(multiple).await;
    }
    let program = std::env::current_exe()?;
    let out = proc::run(
        &s.environment(),
        &program,
        &[
            "--video-picker",
            if multiple { "multiple" } else { "single" },
        ],
        &s.stop,
        300,
        |_| {},
    )
    .await?;
    if !out.success {
        return Err(bad("Unable to open video picker"));
    }
    serde_json::from_str(&out.stdout).map_err(|_| bad("Unable to open video picker"))
}
async fn link(s: &Service, item: &mut V, path: &Path, external: bool) -> Result<Option<Operation>> {
    let real = validate(path)?;
    let op = if external {
        item["local_video_path"] = json!(navigator_core::library::ordinary_unc_path(real.clone()));
        None
    } else {
        let op = prepare(s, item)?;
        let target = op
            .path()
            .join(format!("{}.{}", string(&item["id"]), extension(path)?));
        tokio::fs::copy(&real, &target).await?;
        #[cfg(feature = "test-runner")]
        if let Some(f) = crate::fake::runner() {
            f.pause("copy", 1, None).await?
        }
        item["local_video_path"] = relative(s, &op, &target)?;
        Some(op)
    };
    let d = duration(s, &real).await;
    if d.is_number() {
        item["duration"] = d
    }
    Ok(op)
}
pub async fn import(s: &Service, req: V) -> Result<V> {
    let _guard = s.imports.lock().await;
    let paths = match req["paths"].as_array() {
        Some(a) => a.iter().map(|x| proc::expand(string(x))).collect(),
        None => picker(s, true).await?,
    };
    let external = req["mode"] == "external";
    let mut result = Vec::new();
    for path in paths {
        validate(&path)?;
        let mut item = new_item(s, &path, external)?;
        item["collection_group_title"] = json!("");
        let op = link(s, &mut item, &path, external).await?;
        result.push(save(s, &item, op)?)
    }
    Ok(V::Array(result))
}
pub async fn bind(s: &Service, id: &str, kind: &str, req: V) -> Result<V> {
    let (old, root) = {
        let mut l = s.lib.lock().unwrap();
        (l.get(id)?, l.root.clone())
    };
    if !courses::external(&old) && courses::video_path(&old, &root).is_some() {
        return Err(bad("Workspace video sources cannot be changed directly"));
    }
    let mut v = (*old).clone();
    v["source_identity"] = V::Null;
    v["media_revision"] = json!(v["media_revision"].as_u64().unwrap().saturating_add(1));
    let mut op = None;
    if req["source_type"] == "remote" {
        let url = string(&req["url"]).trim();
        if url.is_empty() {
            return Err(bad("Online video URL is required"));
        }
        if let Some(e) = source_error(url) {
            return Err(bad(&e));
        }
        if sources::file_id(url).is_some() {
            return Err(bad(
                "Use the Finder picker to bind local or NAS video files",
            ));
        }
        if old["source_url"] != url {
            v["metadata"] = V::Null
        }
        v["source_url"] = json!(url);
        v["video_source_type"] = json!("remote");
        v["local_video_path"] = V::Null;
    } else {
        let path = if kind.ends_with("-picker") {
            let Some(path) = picker(s, false).await?.into_iter().next() else {
                return Ok(courses::response(&old, &root));
            };
            path
        } else {
            let p = string(&req["path"]);
            if p.trim().is_empty() {
                return Err(bad("Local video file path is required"));
            }
            proc::expand(p)
        };
        let ext = kind != "workspace-video-picker";
        v["metadata"] = V::Null;
        v["source_url"] = json!(format!(
            "{}-video://{id}",
            if ext { "external" } else { "local" }
        ));
        v["video_source_type"] = json!(if ext { "external" } else { "workspace" });
        op = link(s, &mut v, &path, ext).await?;
    }
    let mut lib = s.lib.lock().unwrap();
    let next = lib.update(&old, sources::changes(&old, &v), Some(media_input))?;
    s.sources.invalidate(&old);
    if let Some(op) = op {
        op.commit()
    }
    Ok(courses::response(&next, &root))
}
