use regex::{Captures, Regex};
use std::{collections::BTreeMap, sync::LazyLock};

fn whitespace(c: char) -> bool {
    c.is_whitespace() || ('\u{1c}'..='\u{1f}').contains(&c)
}

fn horizontal(c: char) -> bool {
    whitespace(c) && !matches!(c, '\r' | '\n')
}

fn line(s: &str) -> &str {
    s.split(['\r', '\n']).next().unwrap()
}

fn newline(s: &str) -> Option<&str> {
    s.strip_prefix("\r\n")
        .or_else(|| s.strip_prefix(['\r', '\n']))
}

fn quoted<'a>(rest: &mut &'a str, pattern: &Regex) -> Option<&'a str> {
    let matched = pattern.captures(rest)?;
    *rest = &rest[matched.get(0)?.end()..];
    Some(matched.get(1)?.as_str())
}

fn value(rest: &mut &str) -> Option<String> {
    static SINGLE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\A'((?:\\'|[^'])*)'").unwrap());
    static DOUBLE: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r#"\A"((?:\\"|[^"])*)""#).unwrap());
    static SINGLE_ESCAPE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\\[\\']").unwrap());
    static DOUBLE_ESCAPE: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r#"\\[\\'"abfnrtv]"#).unwrap());
    let (pattern, escape) = match rest.as_bytes().first() {
        Some(b'\'') => (&*SINGLE, &*SINGLE_ESCAPE),
        Some(b'"') => (&*DOUBLE, &*DOUBLE_ESCAPE),
        _ => {
            let value = line(rest);
            *rest = &rest[value.len()..];
            let comment = value
                .char_indices()
                .zip(value.chars().skip(1))
                .find(|((_, previous), next)| whitespace(*previous) && *next == '#')
                .map_or(value.len(), |((i, _), _)| i);
            return Some(value[..comment].trim_end_matches(whitespace).to_owned());
        }
    };
    Some(
        escape
            .replace_all(quoted(rest, pattern)?, |m: &Captures<'_>| {
                match m[0].as_bytes()[1] {
                    b'a' => "\x07",
                    b'b' => "\x08",
                    b'f' => "\x0c",
                    b'n' => "\n",
                    b'r' => "\r",
                    b't' => "\t",
                    b'v' => "\x0b",
                    b'\\' => "\\",
                    b'\'' => "'",
                    b'"' => "\"",
                    _ => unreachable!(),
                }
            })
            .into_owned(),
    )
}

// Parse one binding, advancing the cursor even when trailing syntax is invalid.
fn binding<'a>(rest: &mut &'a str) -> Option<(Option<&'a str>, Option<String>)> {
    static KEY: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\A'([^']+)'").unwrap());
    *rest = rest.trim_start_matches(whitespace);
    if rest.is_empty() {
        return Some((None, None));
    }
    if let Some(tail) = rest
        .strip_prefix("export")
        .filter(|s| s.starts_with(horizontal))
    {
        *rest = tail.trim_start_matches(horizontal);
    }
    let key = if rest.starts_with('#') {
        None
    } else if rest.starts_with('\'') {
        Some(quoted(rest, &KEY)?)
    } else {
        let end = rest
            .find(|c| matches!(c, '=' | '#') || whitespace(c))
            .unwrap_or(rest.len());
        if end == 0 {
            return None;
        }
        let (key, tail) = rest.split_at(end);
        *rest = tail;
        Some(key)
    };
    *rest = rest.trim_start_matches(horizontal);
    let value = if let Some(tail) = rest.strip_prefix('=') {
        *rest = tail.trim_start_matches(horizontal);
        Some(value(rest)?)
    } else {
        None
    };
    *rest = rest.trim_start_matches(horizontal);
    if rest.starts_with('#') {
        *rest = &rest[line(rest).len()..];
    }
    if !rest.is_empty() {
        *rest = newline(rest)?;
    }
    Some((key, value))
}

pub fn parse_env_text(input: &str) -> BTreeMap<String, String> {
    static VARIABLE: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r"\$\{([^}:]*)(?::-([^}]*))?\}").unwrap());
    // Python's interpolation looks up keys in a copy of os.environ.
    let environment: BTreeMap<_, _> = std::env::vars_os()
        .filter_map(|(k, v)| {
            let key = k.into_string().ok()?;
            let key = if cfg!(windows) {
                key.to_uppercase()
            } else {
                key
            };
            Some((key, v.into_string().ok()?))
        })
        .collect();
    let mut values = BTreeMap::<String, Option<String>>::new();
    let mut rest = input;
    while !rest.is_empty() {
        match binding(&mut rest) {
            Some((Some(key), value)) => {
                let value = value.map(|s| {
                    VARIABLE
                        .replace_all(&s, |m: &Captures<'_>| {
                            let name = &m[1];
                            environment
                                .get(name)
                                .map(String::as_str)
                                .or_else(|| values.get(name).map(|v| v.as_deref().unwrap_or("")))
                                .or_else(|| m.get(2).map(|v| v.as_str()))
                                .unwrap_or("")
                                .to_owned()
                        })
                        .into_owned()
                });
                values.insert(key.to_owned(), value);
            }
            Some((None, _)) => (),
            None => {
                rest = &rest[line(rest).len()..];
                rest = newline(rest).unwrap_or(rest);
            }
        }
    }
    values
        .into_iter()
        .filter_map(|(k, v)| Some((k, v?)))
        .collect()
}
