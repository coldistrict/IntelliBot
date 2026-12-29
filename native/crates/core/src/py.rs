//! Number, text and time formats that must match the Python version exactly.
//! Stored rows, prompts and cache keys were all written with these formats.

use std::sync::LazyLock;

use chrono::{DateTime, NaiveDate, NaiveDateTime, SecondsFormat, Timelike, Utc};
use regex::Regex;
use serde_json::Value;
use sha2::{Digest, Sha256};

/// Python's `round(value, digits)`: exact, with ties going to the even digit.
pub fn round(value: f64, digits: usize) -> f64 {
    format!("{value:.digits$}").parse().unwrap_or(value)
}

/// Python's `repr(value)` and `str(value)` for a float.
pub fn float(value: f64) -> String {
    let size = value.abs();
    if value.is_finite() && size != 0.0 && !(1e-4..1e16).contains(&size) {
        let text = format!("{value:e}");
        let (digits, power) = text.split_once('e').unwrap_or((&text, "0"));
        let power: i32 = power.parse().unwrap_or(0);
        let sign = if power < 0 { '-' } else { '+' };
        return format!("{digits}e{sign}{:02}", power.abs());
    }
    format!("{value:?}")
}

/// Python's `datetime.isoformat()` for a UTC time: `2026-12-28T10:00:00.120000+00:00`.
pub fn isoformat(time: DateTime<Utc>) -> String {
    let format = if time.nanosecond() / 1000 == 0 { SecondsFormat::Secs } else { SecondsFormat::Micros };
    time.to_rfc3339_opts(format, false)
}

/// The same time in an API answer: `2026-12-28T10:00:00.120000Z`.
pub fn json_time(time: DateTime<Utc>) -> String {
    isoformat(time).replace("+00:00", "Z")
}

/// Read an ISO time. A time without a zone counts as UTC.
pub fn parse_time(text: &str) -> Option<DateTime<Utc>> {
    let text = text.trim();
    if let Ok(time) = DateTime::parse_from_rfc3339(&text.replacen(' ', "T", 1)) {
        return Some(time.to_utc());
    }
    for format in ["%Y-%m-%dT%H:%M:%S%.f%z", "%Y-%m-%d %H:%M:%S%.f%z", "%Y-%m-%dT%H:%M%z"] {
        if let Ok(time) = DateTime::parse_from_str(text, format) {
            return Some(time.to_utc());
        }
    }
    for format in ["%Y-%m-%dT%H:%M:%S%.f", "%Y-%m-%d %H:%M:%S%.f", "%Y-%m-%dT%H:%M", "%Y-%m-%d %H:%M"] {
        if let Ok(time) = NaiveDateTime::parse_from_str(text, format) {
            return Some(time.and_utc());
        }
    }
    let day = NaiveDate::parse_from_str(text, "%Y-%m-%d").ok()?;
    Some(day.and_hms_opt(0, 0, 0)?.and_utc())
}

/// The current time in microseconds, which is what PostgreSQL stores.
pub fn now() -> DateTime<Utc> {
    #[cfg(feature = "testing")]
    if let Some(time) = crate::testing::stopped_clock() {
        return time;
    }
    let now = Utc::now();
    now.with_nanosecond(now.nanosecond() / 1000 * 1000).unwrap_or(now)
}

/// The first `count` characters, like Python's `text[:count]`.
pub fn first(text: &str, count: usize) -> &str {
    text.char_indices().nth(count).map_or(text, |(end, _)| &text[..end])
}

/// The number of characters, like Python's `len(text)`.
pub fn len(text: &str) -> usize {
    text.chars().count()
}

/// Python's `str.isspace()` for one character.
pub fn is_space(c: char) -> bool {
    c.is_whitespace() || ('\u{1c}'..='\u{1f}').contains(&c)
}

/// Python's `text.strip()`.
pub fn strip(text: &str) -> &str {
    text.trim_matches(is_space)
}

/// Python's `text.split()`.
pub fn words(text: &str) -> impl Iterator<Item = &str> {
    text.split(is_space).filter(|word| !word.is_empty())
}

/// Python's `sum(values)`. Since 3.12 it also adds up what each step rounds away.
pub fn sum(values: impl IntoIterator<Item = f64>) -> f64 {
    let (mut total, mut lost) = (0.0_f64, 0.0);
    for value in values {
        let next = total + value;
        lost += if total.abs() >= value.abs() { (total - next) + value } else { (value - next) + total };
        total = next;
    }
    total + lost
}

/// Python's `repr(value)`. Some prompts contain lists written this way.
pub fn repr(value: &Value) -> String {
    let list = |items: Vec<String>| items.join(", ");
    match value {
        Value::Null => "None".into(),
        Value::Bool(flag) => if *flag { "True" } else { "False" }.into(),
        Value::Number(number) if number.is_f64() => float(number.as_f64().unwrap_or_default()),
        Value::Number(number) => number.to_string(),
        Value::String(text) => repr_text(text),
        Value::Array(items) => format!("[{}]", list(items.iter().map(repr).collect())),
        Value::Object(map) => {
            let items = map.iter().map(|(key, value)| format!("{}: {}", repr_text(key), repr(value)));
            format!("{{{}}}", list(items.collect()))
        }
    }
}

fn repr_text(text: &str) -> String {
    static HIDDEN: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"[\p{C}\p{Z}]").expect("a valid pattern"));
    let quote = if text.contains('\'') && !text.contains('"') { '"' } else { '\'' };
    let mut out = String::from(quote);
    for c in text.chars() {
        match c {
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            _ if c == quote => out.extend(['\\', c]),
            ' '..='~' => out.push(c),
            _ if !HIDDEN.is_match(c.encode_utf8(&mut [0; 4])) => out.push(c),
            _ => match u32::from(c) {
                code @ ..0x100 => out.push_str(&format!("\\x{code:02x}")),
                code @ ..0x10000 => out.push_str(&format!("\\u{code:04x}")),
                code => out.push_str(&format!("\\U{code:08x}")),
            },
        }
    }
    out.push(quote);
    out
}

pub fn sha256(text: &str) -> String {
    Sha256::digest(text.as_bytes()).iter().map(|byte| format!("{byte:02x}")).collect()
}

/// Python's `json.dumps(value, sort_keys=True, separators=(",", ":"), ensure_ascii=True)`.
/// The model cache finds earlier answers by the hash of this text.
pub fn canonical_json(value: &Value) -> String {
    let mut out = String::new();
    write_canonical(value, &mut out);
    out
}

fn write_canonical(value: &Value, out: &mut String) {
    match value {
        Value::Object(map) => {
            let mut keys: Vec<_> = map.keys().collect();
            keys.sort();
            out.push('{');
            for (index, key) in keys.into_iter().enumerate() {
                if index > 0 {
                    out.push(',');
                }
                write_ascii(key, out);
                out.push(':');
                write_canonical(&map[key], out);
            }
            out.push('}');
        }
        Value::Array(items) => {
            out.push('[');
            for (index, item) in items.iter().enumerate() {
                if index > 0 {
                    out.push(',');
                }
                write_canonical(item, out);
            }
            out.push(']');
        }
        Value::String(text) => write_ascii(text, out),
        Value::Number(number) if number.is_f64() => {
            out.push_str(&float(number.as_f64().unwrap_or_default()));
        }
        other => out.push_str(&other.to_string()),
    }
}

fn write_ascii(text: &str, out: &mut String) {
    out.push('"');
    for c in text.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            '\u{8}' => out.push_str("\\b"),
            '\u{c}' => out.push_str("\\f"),
            ' '..='~' => out.push(c),
            _ => {
                for unit in c.encode_utf16(&mut [0; 2]) {
                    out.push_str(&format!("\\u{unit:04x}"));
                }
            }
        }
    }
    out.push('"');
}

/// `value` as a whole percentage, or with one decimal where that matters.
pub fn percent(value: Option<f64>) -> String {
    let Some(value) = value else { return "Pending".into() };
    let percentage = value * 100.0;
    let rounded = round(percentage, 0);
    if (percentage - rounded).abs() >= 0.05 { format!("{percentage:.1}%") } else { format!("{rounded:.0}%") }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn numbers_match_python() {
        // Each expected value was printed by Python 3.12.
        for (value, digits, expected) in [
            (0.5, 0, 0.0),
            (1.5, 0, 2.0),
            (2.5, 0, 2.0),
            (2.675, 2, 2.67),
            (0.12345, 4, 0.1235),
            (1.00005, 4, 1.0001),
            (0.00015, 4, 0.0001),
            (-2.5, 0, -2.0),
            (0.125, 2, 0.12),
        ] {
            assert_eq!(round(value, digits), expected, "{value}");
        }
        for (value, expected) in [
            (1.0, "1.0"),
            (0.1, "0.1"),
            (1e16, "1e+16"),
            (1e15, "1000000000000000.0"),
            (1e-5, "1e-05"),
            (0.0001, "0.0001"),
            (1.5e-7, "1.5e-07"),
            (0.0, "0.0"),
        ] {
            assert_eq!(float(value), expected);
        }
        assert_eq!(percent(Some(0.618)), "61.8%");
        assert_eq!(percent(Some(0.54)), "54%");
    }

    #[test]
    fn text_and_sums_match_python() {
        assert_eq!(sum([0.1, 0.2, 0.3]), 0.6);
        assert_eq!(words(" a\u{1f}b\u{a0}c ").collect::<Vec<_>>(), ["a", "b", "c"]);
        let value = json!([null, "it's", "'\"", "é\n\u{a0}\u{200b}\u{e0001}\\", {"a": [true, 1, 0.5]}]);
        assert_eq!(
            repr(&value),
            r#"[None, "it's", '\'"', 'é\n\xa0\u200b\U000e0001\\', {'a': [True, 1, 0.5]}]"#
        );
    }

    #[test]
    fn times_and_json_match_python() {
        let time = parse_time("2026-12-28T10:00:00.12+00:00").unwrap();
        assert_eq!(isoformat(time), "2026-12-28T10:00:00.120000+00:00");
        assert_eq!(json_time(parse_time("2026-06-30").unwrap()), "2026-06-30T00:00:00Z");
        assert_eq!(
            canonical_json(&json!({"b": 1.0, "a": ["é\n\u{1f600}\u{7f}", null, true]})),
            r#"{"a":["\u00e9\n\ud83d\ude00\u007f",null,true],"b":1.0}"#
        );
    }
}
