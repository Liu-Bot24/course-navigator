use crate::{bad, string, Result};
use serde_json::{json, Value as V};
use std::collections::HashSet;
fn clean(s: &str) -> String {
    s.replace(['\r', '\n'], "")
        .replace('\t', " ")
        .trim()
        .to_owned()
}
fn text(x: &V) -> String {
    match x {
        V::Null => String::new(),
        V::String(s) => s.clone(),
        V::Bool(true) => "True".into(),
        V::Bool(false) => "False".into(),
        _ => x.to_string(),
    }
}
fn row(x: &V) -> Option<String> {
    let name = text(&x["name"]);
    if name.is_empty() || x["value"].is_null() {
        return None;
    }
    let domain = if string(&x["domain"]).is_empty() {
        ".youtube.com"
    } else {
        string(&x["domain"])
    };
    let path = if string(&x["path"]).is_empty() {
        "/"
    } else {
        string(&x["path"])
    };
    let expires = ["expirationDate", "expiry", "expires", "expiration"]
        .iter()
        .find_map(|k| text(&x[*k]).parse::<f64>().ok())
        .unwrap_or(0.) as u64;
    let secure = match x.get("secure") {
        Some(v) => !v.is_null() && v != false && v != 0 && v != "",
        None => true,
    };
    let flag = |b| if b { "TRUE" } else { "FALSE" };
    Some(format!(
        "{}\t{}\t{}\t{}\t{}\t{}\t{}",
        clean(domain),
        flag(domain.starts_with('.')),
        clean(path),
        flag(secure),
        expires,
        clean(&name),
        clean(&text(&x["value"]))
    ))
}
pub fn normalize(raw: &str) -> Result<String> {
    let s = raw.trim();
    if s.is_empty() {
        return Err(bad("Cookie 内容为空"));
    }
    let mut rows: Vec<_> = s
        .lines()
        .map(str::trim)
        .filter(|l| !l.starts_with('#') || l.starts_with("#HttpOnly_"))
        .filter_map(|l| {
            let parts: Vec<_> = l.splitn(7, '\t').collect();
            (parts.len() == 7 && [0, 2, 5].iter().all(|&i| !parts[i].is_empty()))
                .then(|| parts.into_iter().map(clean).collect::<Vec<_>>().join("\t"))
        })
        .collect();
    if rows.is_empty() {
        if let Ok(v) = serde_json::from_str::<V>(s) {
            if let Some(a) = v["cookies"].as_array().or_else(|| v.as_array()) {
                rows.extend(a.iter().filter_map(row));
            } else if let Some(m) = v.as_object() {
                if m.contains_key("name") && m.contains_key("value") {
                    rows.extend(row(&v));
                } else {
                    for (k, x) in m {
                        if x.is_string() || x.is_boolean() || x.is_number() {
                            rows.extend(row(&json!({"name":k,"value":x})));
                        }
                    }
                }
            }
        }
    }
    if rows.is_empty() {
        let re = regex::Regex::new(r"(?i)\bcookie\s*:\s*([^\r\n]+)").unwrap();
        let header = re
            .captures(s)
            .and_then(|m| m.get(1))
            .map_or(s, |m| m.as_str());
        for part in header.trim().trim_matches(['"', '\'']).split(';') {
            let Some((name, value)) = part.split_once('=') else {
                continue;
            };
            if !matches!(
                name.trim().to_lowercase().as_str(),
                "" | "domain" | "expires" | "httponly" | "max-age" | "path" | "samesite" | "secure"
            ) {
                rows.extend(row(
                    &json!({"name":name.trim(),"value":value.trim().trim_matches(['"','\''])}),
                ));
            }
        }
    }
    let mut seen = HashSet::new();
    rows.retain(|x| seen.insert(x.clone()));
    if rows.is_empty() {
        return Err(bad("没有解析到可用 Cookie"));
    }
    Ok(format!(
        "# Netscape HTTP Cookie File\n{}\n",
        rows.join("\n")
    ))
}
