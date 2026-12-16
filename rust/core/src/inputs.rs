use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::fmt::Write;

// Both codecs use the nearest shortest round-trip mantissa. CPython switches
// at -4/16 and pads negative exponents. Pydantic uses -5/16 and doesn't pad exponents.
fn float(n: f64, python: bool) -> String {
    let mut buf = ryu::Buffer::new();
    let s = buf.format_finite(n);
    let (m, e) = s.split_once('e').unwrap_or((s, "0"));
    let digits = m.trim_start_matches('-').replace('.', "");
    let first = digits.len() - digits.trim_start_matches('0').len();
    let exp = e.parse::<i32>().unwrap()
        + m.trim_start_matches('-').split('.').next().unwrap().len() as i32
        - first as i32
        - 1;
    if n != 0. && !(if python { -4..16 } else { -5..16 }).contains(&exp) {
        let d = digits.trim_matches('0');
        let sign = if n.is_sign_negative() { "-" } else { "" };
        let frac = if d.len() > 1 {
            format!(".{}", &d[1..])
        } else {
            String::new()
        };
        let power = if python {
            format!("{exp:+03}")
        } else {
            format!("{exp:+}")
        };
        return format!("{sign}{}{frac}e{power}", &d[..1]);
    }
    s.to_owned()
}
pub fn python_str(v: &Value) -> String {
    if let Value::String(value) = v {
        return value.clone();
    }
    let mut out = String::new();
    write_repr(&mut out, v);
    out
}

fn repr_string(out: &mut String, value: &str) {
    static NONPRINTABLE: std::sync::LazyLock<regex::Regex> =
        std::sync::LazyLock::new(|| regex::Regex::new(r"[\p{C}\p{Z}]").unwrap());
    let quote = if value.contains('\'') && !value.contains('"') {
        '"'
    } else {
        '\''
    };
    out.push(quote);
    for c in value.chars() {
        match c {
            '\n' => out.push_str(r"\n"),
            '\r' => out.push_str(r"\r"),
            '\t' => out.push_str(r"\t"),
            '\\' => out.push_str(r"\\"),
            c if c == quote => {
                out.push('\\');
                out.push(c);
            }
            ' ' => out.push(c),
            c if NONPRINTABLE.is_match(c.encode_utf8(&mut [0; 4])) => {
                let code = u32::from(c);
                match code {
                    0..=0xff => write!(out, "\\x{code:02x}").unwrap(),
                    0x100..=0xffff => write!(out, "\\u{code:04x}").unwrap(),
                    _ => write!(out, "\\U{code:08x}").unwrap(),
                }
            }
            _ => out.push(c),
        }
    }
    out.push(quote);
}

fn write_repr(out: &mut String, v: &Value) {
    match v {
        Value::Null => out.push_str("None"),
        Value::Bool(true) => out.push_str("True"),
        Value::Bool(false) => out.push_str("False"),
        Value::String(s) => repr_string(out, s),
        Value::Array(values) => {
            out.push('[');
            for (i, value) in values.iter().enumerate() {
                if i != 0 {
                    out.push_str(", ");
                }
                write_repr(out, value);
            }
            out.push(']');
        }
        Value::Object(values) => {
            out.push('{');
            for (i, (key, value)) in values.iter().enumerate() {
                if i != 0 {
                    out.push_str(", ");
                }
                repr_string(out, key);
                out.push_str(": ");
                write_repr(out, value);
            }
            out.push('}');
        }
        Value::Number(n) if n.is_f64() => out.push_str(&float(n.as_f64().unwrap(), true)),
        Value::Number(n) => write!(out, "{n}").unwrap(),
    }
}

pub fn dumps(v: &Value, pretty: bool) -> String {
    let mut out = String::new();
    write_json(&mut out, v, pretty, false, 0);
    out
}
/// Compact Python json.dumps(..., ensure_ascii=False, separators=(",", ":")).
pub fn compact(v: &Value) -> String {
    let mut out = String::new();
    write_json(&mut out, v, false, true, 0);
    out
}
fn write_json(out: &mut String, v: &Value, pretty: bool, compact: bool, depth: usize) {
    let indent = |s: &mut String, d| {
        if pretty {
            s.push('\n');
            for _ in 0..d {
                s.push_str("  ")
            }
        }
    };
    let separate = |s: &mut String, i| {
        if i > 0 {
            s.push_str(if pretty || compact { "," } else { ", " })
        }
        indent(s, depth + 1)
    };
    match v {
        Value::Object(map) => {
            out.push('{');
            for (i, (k, val)) in map.iter().enumerate() {
                separate(out, i);
                out.push_str(&serde_json::to_string(k).unwrap());
                out.push_str(if compact { ":" } else { ": " });
                write_json(out, val, pretty, compact, depth + 1);
            }
            if !map.is_empty() {
                indent(out, depth)
            }
            out.push('}');
        }
        Value::Array(a) => {
            out.push('[');
            for (i, x) in a.iter().enumerate() {
                separate(out, i);
                write_json(out, x, pretty, compact, depth + 1)
            }
            if !a.is_empty() {
                indent(out, depth)
            }
            out.push(']');
        }
        Value::Number(n) if n.is_f64() => out.push_str(&float(n.as_f64().unwrap(), !pretty)),
        _ => write!(out, "{v}").unwrap(),
    }
}
pub fn study_bytes(title: &Value, transcript: &Value, lang: &Value, metadata: &Value) -> String {
    let mut metadata = metadata.clone();
    if let Some(m) = metadata.as_object_mut() {
        m.shift_remove("stream_url");
        m.shift_remove("hls_manifest_url");
    }
    let mut input =
        json!({"title":title,"transcript":transcript,"source_language":lang,"metadata":metadata});
    input.sort_all_objects();
    dumps(&input, false)
}
fn hash(s: String) -> String {
    format!("{:x}", Sha256::digest(s.as_bytes()))
}
pub fn study_input(v: &Value) -> String {
    hash(study_bytes(
        &v["title"],
        &v["transcript"],
        &v["transcript_language"],
        &v["metadata"],
    ))
}
pub fn media_input(v: &Value) -> Value {
    json!([
        v["source_url"],
        v["media_revision"],
        v["video_source_type"],
        v["local_video_path"]
    ])
}
fn lines(v: &Value) -> Vec<Value> {
    v["transcript"]
        .as_array()
        .unwrap()
        .iter()
        .map(|x| json!([x["start"], x["end"], x["text"]]))
        .collect()
}
pub fn transcript_input(v: &Value) -> Value {
    json!([v["transcript_language"], v["transcript_source"], lines(v)])
}
pub fn remote_extraction_input(v: &Value) -> String {
    hash(dumps(
        &json!([v["source_url"], v["media_revision"], transcript_input(v)]),
        false,
    ))
}
pub fn local_extraction_input(v: &Value) -> Value {
    json!([media_input(v), transcript_input(v)])
}
pub fn course_input(v: &Value) -> Value {
    json!([
        v["title"],
        v["duration"],
        media_input(v),
        v["transcript_language"],
        lines(v),
        v["metadata"]["language"],
        v["metadata"]["description"]
    ])
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn golden() {
        let cases: Value =
            serde_json::from_str(include_str!("../../../fixtures/0.1.9/study-input.json")).unwrap();
        let models = crate::models::Models::default();
        for c in cases.as_array().unwrap() {
            let x = &c["input"];
            let t = models.validate("TranscriptUpdateRequest", x).unwrap();
            let m = if x["metadata"].is_null() {
                Value::Null
            } else {
                models.validate("VideoMetadata", &x["metadata"]).unwrap()
            };
            let encoded = study_bytes(&x["title"], &t["transcript"], &x["source_language"], &m);
            assert_eq!(encoded, c["serialized"]);
            assert_eq!(hash(encoded), c["sha256"]);
        }
    }
    #[test]
    fn edges() {
        assert_eq!(dumps(&json!(1e-5), true), "0.00001");
        assert_eq!(dumps(&json!(1e-6), true), "1e-6");
        assert_eq!(
            dumps(
                &json!([
                    -0.,
                    1e-4,
                    1e-5,
                    1e15,
                    1e16,
                    5e-324,
                    1.0000000000000002,
                    "中\n\"\\\u{0001}📚"
                ]),
                false
            ),
            r#"[-0.0, 0.0001, 1e-05, 1000000000000000.0, 1e+16, 5e-324, 1.0000000000000002, "中\n\"\\\u0001📚"]"#
        );
    }
}
