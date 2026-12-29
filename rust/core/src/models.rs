//! Frozen ordered field definitions are exported once, not interpreted by Python at run time.
//! Retain the raw request separately for Pydantic's model_fields_set semantics.
use crate::{string, Error, Result};
use regex::Regex;
use serde_json::{json, Map, Value as V};
use std::collections::HashMap;

pub struct Models {
    fields: V,
    patterns: HashMap<String, Regex>,
}
impl Default for Models {
    fn default() -> Self {
        let fields: V = serde_json::from_str(include_str!("contract.json")).unwrap();
        let patterns = fields
            .as_object()
            .unwrap()
            .values()
            .flat_map(|m| m.as_object().unwrap().values())
            .filter_map(|r| r["pattern"].as_str())
            .map(|p| (p.to_owned(), Regex::new(p).unwrap()))
            .collect();
        Self { fields, patterns }
    }
}
struct Check<'a> {
    models: &'a Models,
    loc: Vec<V>,
    errors: Vec<V>,
}
impl Models {
    pub fn validate(&self, model: &str, input: &V) -> Result<V> {
        let mut check = Check {
            models: self,
            loc: vec![json!("body")],
            errors: vec![],
        };
        let value = check.model(model, input);
        if check.errors.is_empty() {
            Ok(value)
        } else {
            Err(Error(422, V::Array(check.errors)))
        }
    }
}
impl Check<'_> {
    fn fail(&mut self, kind: &str, msg: &str, v: &V, ctx: V) -> V {
        let mut error = json!({"type":kind,"loc":self.loc,"msg":msg,"input":v});
        if !ctx.is_null() {
            error["ctx"] = ctx;
        }
        self.errors.push(error);
        V::Null
    }
    fn model(&mut self, name: &str, v: &V) -> V {
        if !v.is_object() {
            return self.fail(
                "model_attributes_type",
                "Input should be a valid dictionary or object to extract fields from",
                v,
                V::Null,
            );
        }
        let mut out = Map::new();
        for (key, rule) in self.models.fields[name].as_object().expect("known model") {
            self.loc.push(V::String(key.clone()));
            let value = if let Some(input) = v.get(key) {
                self.field(rule, input)
            } else if let Some(default) = rule.get("default") {
                default.clone()
            } else if rule["uuid"] == true {
                json!(crate::id())
            } else {
                self.fail("missing", "Field required", v, V::Null)
            };
            self.loc.pop();
            // An optional state marker must not change every pre-existing
            // record on load or after a successful retry.
            if rule["omit_default"] != true || value != rule["default"] {
                out.insert(key.clone(), value);
            }
        }
        V::Object(out)
    }
    fn field(&mut self, r: &V, v: &V) -> V {
        if v.is_null() && r["nullable"] == true {
            return V::Null;
        }
        if let Some(name) = r["model"].as_str() {
            return self.model(name, v);
        }
        if let Some(values) = r["enum"].as_array() {
            if !values.contains(v) {
                return self.literal(values, v);
            }
        } else if let Some(value) = r.get("const") {
            if value != v {
                return self.literal(std::slice::from_ref(value), v);
            }
        }
        match string(&r["type"]) {
            "string" => {
                let Some(s) = v.as_str() else {
                    return self.fail("string_type", "Input should be a valid string", v, V::Null);
                };
                for (key, kind, word, limit) in [
                    ("minLength", "string_too_short", "at least", "min_length"),
                    ("maxLength", "string_too_long", "at most", "max_length"),
                ] {
                    if let Some(n) = r[key].as_u64() {
                        let len = s.chars().count() as u64;
                        if if key == "minLength" { len < n } else { len > n } {
                            return self.fail(
                                kind,
                                &format!(
                                    "String should have {word} {n} character{}",
                                    if n == 1 { "" } else { "s" }
                                ),
                                v,
                                json!({limit:n}),
                            );
                        }
                    }
                }
                if let Some(p) = r["pattern"].as_str() {
                    if !self.models.patterns[p].is_match(s) {
                        return self.fail(
                            "string_pattern_mismatch",
                            &format!("String should match pattern '{p}'"),
                            v,
                            json!({"pattern":p}),
                        );
                    }
                }
                if r["source"] == true {
                    if let Some(e) = source_error(s.trim()) {
                        return self.fail(
                            "value_error",
                            &format!("Value error, {e}"),
                            v,
                            json!({"error":{}}),
                        );
                    }
                    return json!(s.trim());
                }
                if r["format"] == "path" {
                    let path = std::path::Path::new(s);
                    let clean = path
                        .components()
                        .filter(|c| !matches!(c, std::path::Component::CurDir))
                        .collect::<std::path::PathBuf>();
                    return if clean.as_os_str().is_empty() {
                        json!(".")
                    } else if clean.is_absolute() {
                        json!(clean)
                    } else {
                        json!(clean
                            .to_string_lossy()
                            .replace(std::path::MAIN_SEPARATOR, "/"))
                    };
                }
                v.clone()
            }
            "array" => {
                let Some(arr) = v.as_array() else {
                    return self.fail("list_type", "Input should be a valid list", v, V::Null);
                };
                if arr.is_empty() && r["minItems"] == 1 {
                    return self.fail(
                        "too_short",
                        "List should have at least 1 item after validation, not 0",
                        v,
                        json!({"field_type":"List","min_length":1,"actual_length":0}),
                    );
                }
                V::Array(
                    arr.iter()
                        .enumerate()
                        .map(|(i, el)| {
                            self.loc.push(json!(i));
                            let result = self.field(&r["items"], el);
                            self.loc.pop();
                            result
                        })
                        .collect(),
                )
            }
            "object" => {
                let Some(map) = v.as_object() else {
                    return self.fail(
                        "dict_type",
                        "Input should be a valid dictionary",
                        v,
                        V::Null,
                    );
                };
                let mut out = Map::new();
                for (k, x) in map {
                    self.loc.push(json!(k));
                    if let Some(values) = r["propertyNames"]["enum"].as_array() {
                        if !values.iter().any(|s| s == k) {
                            self.loc.push(json!("[key]"));
                            self.literal(values, &json!(k));
                            self.loc.pop();
                        }
                    }
                    out.insert(k.clone(), self.field(&r["additionalProperties"], x));
                    self.loc.pop();
                }
                V::Object(out)
            }
            "boolean" => match v {
                V::Bool(_) => v.clone(),
                V::Number(n) if n.as_f64() == Some(0.) || n.as_f64() == Some(1.) => {
                    json!(n.as_f64() == Some(1.))
                }
                V::String(s) => match s.to_ascii_lowercase().as_str() {
                    "true" | "1" | "yes" | "y" | "on" | "t" => json!(true),
                    "false" | "0" | "no" | "n" | "off" | "f" => json!(false),
                    _ => self.fail(
                        "bool_parsing",
                        "Input should be a valid boolean, unable to interpret input",
                        v,
                        V::Null,
                    ),
                },
                _ => self.fail("bool_type", "Input should be a valid boolean", v, V::Null),
            },
            "integer" | "number" => self.numeric(r, v),
            _ => unreachable!(),
        }
    }
    fn literal(&mut self, values: &[V], v: &V) -> V {
        let mut names: Vec<_> = values.iter().map(|s| format!("'{}'", string(s))).collect();
        let last = names.pop().unwrap();
        let expected = if names.is_empty() {
            last
        } else {
            format!("{} or {last}", names.join(", "))
        };
        self.fail(
            "literal_error",
            &format!("Input should be {expected}"),
            v,
            json!({"expected":expected}),
        )
    }
    fn numeric(&mut self, r: &V, v: &V) -> V {
        let int = r["type"] == "integer";
        let parsed = match v {
            V::Bool(b) => Some(if *b { 1. } else { 0. }),
            V::String(s) => s.trim().parse::<f64>().ok(),
            _ => v.as_f64(),
        };
        let Some(n) = parsed.filter(|x| x.is_finite()) else {
            let (kind, msg) = match (int, v.is_string()) {
                (true, true) => (
                    "int_parsing",
                    "Input should be a valid integer, unable to parse string as an integer",
                ),
                (false, true) => (
                    "float_parsing",
                    "Input should be a valid number, unable to parse string as a number",
                ),
                (true, false) => ("int_type", "Input should be a valid integer"),
                _ => ("float_type", "Input should be a valid number"),
            };
            return self.fail(kind, msg, v, V::Null);
        };
        if int && n.fract() != 0. {
            return if v.is_string() {
                self.fail(
                    "int_parsing",
                    "Input should be a valid integer, unable to parse string as an integer",
                    v,
                    V::Null,
                )
            } else {
                self.fail(
                    "int_from_float",
                    "Input should be a valid integer, got a number with a fractional part",
                    v,
                    V::Null,
                )
            };
        }
        for (key, kind, word, op) in [
            ("minimum", "greater_than_equal", "greater", "ge"),
            ("maximum", "less_than_equal", "less", "le"),
        ] {
            if let Some(limit) = r[key].as_f64() {
                if if key == "minimum" {
                    n < limit
                } else {
                    n > limit
                } {
                    return self.fail(
                        kind,
                        &format!("Input should be {word} than or equal to {limit}"),
                        v,
                        json!({op:r[key]}),
                    );
                }
            }
        }
        if int {
            if v.is_i64() || v.is_u64() {
                v.clone()
            } else {
                json!(n as i64)
            }
        } else {
            json!(n)
        }
    }
}

pub fn source_error(s: &str) -> Option<String> {
    if s.starts_with('-') {
        return Some("Source URL cannot start with '-'".into());
    }
    let raw = s
        .split_once("://")
        .map(|(_, x)| x)
        .or_else(|| s.strip_prefix("//"))?;
    let authority = raw.split(['/', '?', '#']).next()?;
    let host = authority.rsplit('@').next()?;
    if host.contains('[') != host.contains(']') {
        return Some("Invalid IPv6 URL".into());
    }
    if host.contains(['／', '？', '＃', '＠', '：']) {
        return Some(format!(
            "netloc '{authority}' contains invalid characters under NFKC normalization"
        ));
    }
    let port = host.rsplit(']').next()?.split_once(':')?.1;
    if !port.chars().all(|c| c.is_ascii_digit()) {
        return Some(format!(
            "Port could not be cast to integer value as '{port}'"
        ));
    }
    if !port.is_empty() && port.parse::<u16>().is_err() {
        return Some("Port out of range 0-65535".into());
    }
    None
}
