//! Resolve platform identities and keep invalidations only while older lookups exist.
use navigator_core::{conflict, courses, library::Library, models::source_error, string, Result};
use serde_json::{json, Value as V};
use sha2::{Digest, Sha256};
use std::{
    collections::{BTreeSet, HashMap, HashSet},
    sync::{Arc, Mutex},
};

#[derive(Default, Clone)]
pub struct Sources(Arc<Mutex<State>>);
#[derive(Default)]
struct State {
    sequence: u64,
    active: BTreeSet<u64>,
    invalid: HashMap<String, u64>,
}
pub struct Ticket(Sources, u64);
impl Sources {
    pub fn begin(&self) -> Ticket {
        let mut s = self.0.lock().unwrap();
        s.sequence += 1;
        let seq = s.sequence;
        s.active.insert(seq);
        Ticket(self.clone(), seq)
    }
    pub fn invalidate(&self, item: &V) {
        let mut s = self.0.lock().unwrap();
        if !s.active.is_empty() {
            s.sequence += 1;
            let seq = s.sequence;
            for k in keys(string(&item["source_url"]), &item["metadata"]) {
                s.invalid.insert(k, seq);
            }
        }
    }
}
impl Ticket {
    pub fn check(&self, url: &str, m: &V) -> Result<()> {
        let s = self.0 .0.lock().unwrap();
        if keys(url, m)
            .iter()
            .any(|k| s.invalid.get(k).is_some_and(|n| *n > self.1))
        {
            return Err(conflict(
                "Course source was deleted or replaced while loading metadata",
            ));
        }
        Ok(())
    }
}
impl Drop for Ticket {
    fn drop(&mut self) {
        let mut s = self.0 .0.lock().unwrap();
        s.active.remove(&self.1);
        let oldest = s.active.first().copied().unwrap_or(s.sequence);
        s.invalid.retain(|_, v| *v > oldest);
    }
}

fn stable(m: &V) -> bool {
    !matches!(string(&m["id"]), "" | "unknown")
        && !matches!(
            string(&m["extractor"]).to_lowercase().as_str(),
            "" | "generic" | "unknown"
        )
}
pub(crate) fn youtube_id(url: &reqwest::Url) -> Option<String> {
    if !matches!(url.scheme(), "https" | "http")
        || !url.username().is_empty()
        || url.password().is_some()
        || url.port().is_some()
    {
        return None;
    }
    let path: Vec<_> = url.path().trim_matches('/').split('/').collect();
    let id = match url.host_str()? {
        "youtu.be" if path.len() == 1 => path[0].to_owned(),
        "youtube.com" | "www.youtube.com" | "m.youtube.com" | "music.youtube.com" => {
            match path.as_slice() {
                ["watch"] => {
                    let mut ids = url.query_pairs().filter(|(key, _)| key == "v");
                    let id = ids.next()?.1.into_owned();
                    if ids.next().is_some() {
                        return None;
                    }
                    id
                }
                ["shorts" | "embed" | "live", v] => v.to_string(),
                _ => return None,
            }
        }
        _ => return None,
    };
    (id.len() == 11
        && id
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_'))
    .then_some(id)
}
pub fn file_id(url: &str) -> Option<String> {
    let raw = url
        .strip_prefix("local-video://")
        .or_else(|| url.strip_prefix("external-video://"))?;
    Some(
        percent_encoding::percent_decode_str(raw)
            .decode_utf8_lossy()
            .trim_matches('/')
            .into(),
    )
}
struct Source<'a> {
    origin: V,
    path: &'a str,
    query: &'a str,
    short: bool,
}
impl<'a> Source<'a> {
    fn new(url: &'a str) -> Option<Self> {
        if source_error(url).is_some() {
            return None;
        }
        let source = url.split('#').next()?;
        let (source, query) = source.split_once('?').unwrap_or((source, ""));
        let (scheme, tail) = source
            .split_once(':')
            .filter(|(s, _)| {
                !s.is_empty()
                    && s.starts_with(|c: char| c.is_ascii_alphabetic())
                    && s.bytes()
                        .all(|c| c.is_ascii_alphanumeric() || b"+-.".contains(&c))
            })
            .unwrap_or(("", source));
        let scheme = scheme.to_ascii_lowercase();
        let (authority, path) = if let Some(value) = tail.strip_prefix("//") {
            value.split_at(value.find('/').unwrap_or(value.len()))
        } else {
            ("", tail)
        };
        let auth = authority.rsplit('@').next()?;
        let (host, port) = auth
            .rsplit_once(':')
            .filter(|(_, p)| !p.contains(']'))
            .unwrap_or((auth, ""));
        let host = host.trim_matches(['[', ']']).to_lowercase();
        let default = match scheme.as_str() {
            "http" => Some(80u16),
            "https" => Some(443),
            _ => None,
        };
        let port = port.parse().ok().or(default);
        let origin = if default.is_some()
            && port == default
            && matches!(
                host.as_str(),
                "youtube.com" | "www.youtube.com" | "m.youtube.com" | "youtu.be"
            ) {
            json!(["https", "youtube.com", 443])
        } else {
            json!([scheme, host, port])
        };
        Some(Self {
            origin,
            path: if path.is_empty() { "/" } else { path },
            query,
            short: host == "youtu.be",
        })
    }
    fn identity(&self, m: &V) -> String {
        if stable(m) {
            json!([
                2,
                self.origin,
                string(&m["extractor"]).to_lowercase(),
                m["id"]
            ])
            .to_string()
        } else {
            json!([2, self.origin, self.path, self.query]).to_string()
        }
    }
}
fn keys(url: &str, m: &V) -> HashSet<String> {
    let Some(s) = Source::new(url) else {
        return HashSet::new();
    };
    let mut keys = HashSet::from([s.identity(m), s.identity(&V::Null)]);
    if s.origin == json!(["https", "youtube.com", 443]) {
        let parts: Vec<_> = s.path.trim_matches('/').split('/').collect();
        let id = match parts.as_slice() {
            [v] if s.short => Some(v.to_string()),
            ["shorts" | "embed" | "live", v] => Some(v.to_string()),
            ["watch"] if s.path == "/watch" => reqwest::Url::parse(url).ok().and_then(|u| {
                u.query_pairs()
                    .find(|(k, v)| k == "v" && !v.is_empty())
                    .map(|(_, v)| v.into_owned())
            }),
            _ => None,
        };
        if let Some(v) = id.filter(|s| !s.is_empty()) {
            keys.insert(json!(["youtube-video", v]).to_string());
        }
    }
    keys
}
fn remote(v: &V) -> bool {
    !courses::local(v) && !courses::external(v) && source_error(string(&v["source_url"])).is_none()
}
pub fn find(items: &[Arc<V>], url: &str) -> Option<Arc<V>> {
    let want = keys(url, &V::Null);
    items
        .iter()
        .find(|v| {
            remote(v)
                && (!want.is_disjoint(&keys(string(&v["source_url"]), &V::Null))
                    || v["metadata"]["webpage_url"] == url)
        })
        .cloned()
}
pub fn next(items: &[Arc<V>], collection: &V) -> f64 {
    let norm = |v: &V| string(v).trim().to_lowercase();
    items
        .iter()
        .filter(|v| norm(&v["collection_title"]) == norm(collection))
        .filter_map(|v| v["course_index"].as_f64())
        .reduce(f64::max)
        .unwrap_or(0.)
        + 1.
}
pub fn prepare(lib: &mut Library, url: &str, m: &V) -> Result<(Option<Arc<V>>, V)> {
    let identity = Source::new(url)
        .ok_or_else(|| navigator_core::bad("Invalid source URL"))?
        .identity(m);
    let items = lib.snapshots()?;
    let remote_items = items.iter().filter(|x| remote(x));
    let pending = keys(url, &V::Null);
    let existing = remote_items
        .clone()
        .find(|v| {
            Source::new(string(&v["source_url"]))
                .is_some_and(|s| s.identity(&v["metadata"]) == identity)
        })
        .or_else(|| {
            remote_items.clone().find(|v| {
                !stable(&v["metadata"])
                    && !pending.is_disjoint(&keys(string(&v["source_url"]), &V::Null))
            })
        })
        .cloned();
    let mut item = if let Some(v) = &existing {
        (**v).clone()
    } else {
        let mut key: String = string(&m["id"])
            .chars()
            .map(|c| {
                if c.is_ascii_alphanumeric() || c == '_' || c == '-' {
                    c
                } else {
                    '-'
                }
            })
            .collect();
        if key.trim_matches(['-', '_']).is_empty() {
            key = "course".into()
        }
        let used = |id: &str| lib.contains(id);
        if used(&key)? {
            key.truncate(80);
            key.push('-');
            key.push_str(&format!("{:x}", Sha256::digest(identity.as_bytes()))[..16]);
        }
        while used(&key)? {
            key = navigator_core::id()
        }
        json!({"id":key,"created_at":navigator_core::now(),"source_url":url})
    };
    item["metadata"] = m.clone();
    item["source_identity"] = json!(identity);
    if item["custom_title"] != true {
        item["title"] = m["title"].clone()
    }
    if m["duration"].as_f64().is_some_and(|d| d > 0.) || existing.is_none() {
        item["duration"] = m["duration"].clone()
    }
    let display = courses::response(&item, &lib.root);
    for k in ["title", "collection_title", "course_index"] {
        item[k] = display[k].clone()
    }
    if item["collection_title"].is_null() {
        item["collection_title"] = m["playlist_title"].clone()
    }
    if existing.is_none() {
        if item["course_index"].is_null() {
            item["course_index"] = json!(next(&items, &item["collection_title"]))
        }
        item["sort_order"] = item["course_index"].clone();
    } else {
        item["duration"] = display["duration"].clone()
    }
    Ok((existing, lib.models.validate("CourseItem", &item)?))
}
pub fn changes(old: &V, new: &V) -> V {
    V::Object(
        new.as_object()
            .unwrap()
            .iter()
            .filter(|(k, v)| old[*k] != **v)
            .map(|(k, v)| (k.clone(), v.clone()))
            .collect(),
    )
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn aliases_and_origins() {
        let k = |s: &str| keys(s, &V::Null);
        assert!(!k("https://youtu.be/x").is_disjoint(&k("http://www.youtube.com/watch?v=x")));
        assert!(k("https://bilibili.com/a").is_disjoint(&k("https://notbilibili.com/a")));
        assert!(k("https://bilibili.com/a").is_disjoint(&k("https://bilibili.com.evil.test/a")));
        assert!(k("https://example.org:bad").is_empty());
    }
    #[test]
    fn invalidate_until_oldest() {
        let s = Sources::default();
        let a = s.begin();
        let b = s.begin();
        s.invalidate(&json!({"source_url":"https://youtu.be/x"}));
        drop(b);
        let url = "https://www.youtube.com/embed/x";
        assert!(a.check(url, &V::Null).is_err());
        assert!(s.begin().check(url, &V::Null).is_ok());
        drop(a);
        assert!(s.0.lock().unwrap().invalid.is_empty());
    }
}

#[test]
fn source_tickets_match_event_history() {
    for mut trace in 0..3125 {
        let sources = Sources::default();
        let mut active: Vec<(Ticket, [bool; 2])> = vec![];
        for _ in 0..5 {
            let action = trace % 5;
            trace /= 5;
            match action {
                0 => active.push((sources.begin(), [true, true])),
                1 | 2 => {
                    sources.invalidate(&json!({"source_url":if action==1{"x"}else{"y"}}));
                    for (_, state) in &mut active {
                        state[action - 1] = false
                    }
                }
                3 | 4 if !active.is_empty() => {
                    active.remove(if action == 3 { 0 } else { active.len() - 1 });
                }
                _ => {}
            }
            for (ticket, state) in &active {
                for (i, url) in ["x", "y"].iter().enumerate() {
                    assert_eq!(ticket.check(url, &V::Null).is_ok(), state[i])
                }
            }
        }
    }
}
