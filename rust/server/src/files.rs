use super::header;
use axum::{
    body::Body,
    http::{HeaderMap, StatusCode},
    response::{IntoResponse, Response},
};
use navigator_core::{missing, Result};
use std::{path::Path, time::UNIX_EPOCH};
use tokio::{
    fs::File,
    io::{self, AsyncReadExt, AsyncSeekExt, AsyncWriteExt, SeekFrom},
};
use tokio_util::io::ReaderStream;

fn ranges(value: &str, size: u64) -> std::result::Result<Vec<(u64, u64)>, &'static str> {
    let (unit, rest) = value.split_once('=').ok_or("Malformed range header.")?;
    if !unit.trim().eq_ignore_ascii_case("bytes") {
        return Err("Only support bytes range");
    }
    let mut parts: Vec<_> = rest
        .split(',')
        .filter_map(|part| {
            let (a, b) = part.split_once('-')?;
            let (a, b) = (a.trim(), b.trim());
            if a.is_empty() {
                Some((size.checked_sub(b.parse().ok()?).unwrap_or(size), size))
            } else {
                Some((
                    a.parse().ok()?,
                    if b.is_empty() {
                        size
                    } else {
                        b.parse::<u64>().ok()?.saturating_add(1).min(size)
                    },
                ))
            }
        })
        .collect();
    if parts.is_empty() {
        return Err("Range header: range must be requested");
    }
    if parts.iter().any(|(a, _)| *a >= size) {
        return Err("");
    }
    if parts.iter().any(|(a, b)| a > b) {
        return Err("Range header: start must be less than end");
    }
    parts.sort_unstable();
    let mut out: Vec<(u64, u64)> = vec![];
    for (start, end) in parts {
        if let Some(last) = out.last_mut().filter(|x| x.1 >= start) {
            last.1 = last.1.max(end);
        } else {
            out.push((start, end))
        }
    }
    Ok(out)
}

pub async fn serve(path: &Path, headers: &HeaderMap, attachment: Option<&str>) -> Result<Response> {
    let mut file = File::open(path).await.map_err(|_| missing("Not Found"))?;
    let meta = file.metadata().await?;
    let size = meta.len();
    let modified = meta.modified()?;
    let date = httpdate::fmt_http_date(modified);
    let ts = modified
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs_f64();
    let tag = format!("\"{:x}\"", md5::compute(format!("{ts:?}-{size}")));
    let mime = if attachment.is_some() {
        "application/octet-stream"
    } else {
        mime_guess::from_path(path)
            .first_raw()
            .unwrap_or("application/octet-stream")
    };
    let mut resp = Response::builder()
        .header("accept-ranges", "bytes")
        .header("last-modified", &date)
        .header("etag", &tag);
    if let Some(name) = attachment {
        resp = resp.header(
            "content-disposition",
            format!("attachment; filename=\"{name}\""),
        )
    }
    if mime == "text/html" {
        resp = resp.header("cache-control", "no-cache")
    }
    let body = |f: File, n| Body::from_stream(ReaderStream::with_capacity(f.take(n), 65536));
    let range = header(headers, "range");
    let cond = header(headers, "if-range");
    let response = if range.is_empty() || (!cond.is_empty() && cond != date && cond != tag) {
        resp.header("content-type", mime)
            .header("content-length", size)
            .body(body(file, size))
    } else {
        let parts = match ranges(range, size) {
            Ok(parts) => parts,
            Err("") => {
                return Ok((
                    StatusCode::RANGE_NOT_SATISFIABLE,
                    [("content-range", format!("bytes */{size}"))],
                    "",
                )
                    .into_response())
            }
            Err(msg) => return Ok((StatusCode::BAD_REQUEST, msg).into_response()),
        };
        let resp = resp.status(206);
        if parts.len() == 1 {
            let (a, b) = parts[0];
            file.seek(SeekFrom::Start(a)).await?;
            resp.header("content-type", mime)
                .header("content-range", format!("bytes {a}-{}/{size}", b - 1))
                .header("content-length", b - a)
                .body(body(file, b - a))
        } else {
            let boundary = navigator_core::id()[..26].to_owned();
            let end = format!("--{boundary}--");
            let content_type = format!("multipart/byteranges; boundary={boundary}");
            let heading = move |a: u64, b: u64| {
                format!("--{boundary}\r\nContent-Type: {mime}\r\nContent-Range: bytes {a}-{}/{size}\r\n\r\n",b-1)
            };
            let length = parts
                .iter()
                .map(|&(a, b)| heading(a, b).len() as u64 + b - a + 2)
                .sum::<u64>()
                + 30;
            let (mut tx, rx) = io::duplex(65536);
            tokio::spawn(async move {
                for (a, b) in parts {
                    tx.write_all(heading(a, b).as_bytes()).await?;
                    file.seek(SeekFrom::Start(a)).await?;
                    io::copy(&mut (&mut file).take(b - a), &mut tx).await?;
                    tx.write_all(b"\r\n").await?;
                }
                tx.write_all(end.as_bytes()).await
            });
            resp.header("content-type", content_type)
                .header("content-length", length)
                .body(Body::from_stream(ReaderStream::new(rx)))
        }
    };
    Ok(response.unwrap())
}
