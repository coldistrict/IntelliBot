//! The answers of the earlier Python app, saved before it was removed.
//!
//! `saved/rows.jsonl` is a small database of invented analyses. `saved/answers.jsonl` holds
//! what both apps answered from it at one moment. When an answer changes on purpose, run
//! `SAVE_ANSWERS=1 cargo test -p ib-engine saved_answers` and give the reason in the commit.

use std::fmt::Write;

use chrono::{DateTime, Utc};
use ib_core::testing::{TestDb, settings, stop_clock};
use ib_core::{Error, py};
use serde_json::{Value, json};

use crate::Engine;

const FOLDER: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/saved");

fn lines(file: &str) -> Vec<Value> {
    let text = std::fs::read_to_string(format!("{FOLDER}/{file}")).unwrap();
    text.lines().map(|line| serde_json::from_str(line).unwrap()).collect()
}

/// Where two answers differ first.
fn difference(saved: &Value, found: &Value, path: &str) -> Option<String> {
    let deeper = |name: &str, one: Option<&Value>, other: Option<&Value>| {
        let path = format!("{path}.{name}");
        match (one, other) {
            (Some(one), Some(other)) => difference(one, other, &path),
            (one, _) => {
                Some(format!("{path} is only in the {} answer", if one.is_some() { "saved" } else { "new" }))
            }
        }
    };
    match (saved, found) {
        (Value::Object(one), Value::Object(other)) => {
            let names = one.keys().chain(other.keys().filter(|name| !one.contains_key(*name)));
            names.into_iter().find_map(|name| deeper(name, one.get(name), other.get(name)))
        }
        (Value::Array(one), Value::Array(other)) => {
            (0..one.len().max(other.len())).find_map(|n| deeper(&n.to_string(), one.get(n), other.get(n)))
        }
        _ => (saved != found).then(|| format!("{path}: {saved} became {found}")),
    }
}

/// Fill an empty database with the invented analyses. The answer is the time they belong to.
pub fn load(db: &TestDb) -> DateTime<Utc> {
    let rows = lines("rows.jsonl");
    let mut s = db.database.session().unwrap();
    for row in &rows[1..] {
        let table = row["table"].as_str().unwrap();
        let sql = format!("INSERT INTO {table} SELECT * FROM json_populate_record(NULL::{table}, $1)");
        s.execute(&sql, &[&row["row"]]).unwrap();
    }
    s.commit().unwrap();
    py::parse_time(rows[0]["time"].as_str().unwrap()).unwrap()
}

#[test]
fn every_answer_is_still_the_saved_one() {
    let db = TestDb::new();
    stop_clock(load(&db));
    let engine = Engine::open((*settings(&[("DATABASE_URL", &db.url())])).clone()).unwrap();
    let mut changed = Vec::new();
    let mut answers = String::new();
    for saved in lines("answers.jsonl") {
        let method = saved["method"].as_str().unwrap();
        let answer = match engine.call(method, &saved["params"]) {
            Ok(value) => json!({"ok": value}),
            Err(Error::Api { status, detail }) => json!({"error": {"status": status, "detail": detail}}),
            Err(error) => panic!("{method}: {error}"),
        };
        changed.extend(difference(&saved["answer"], &answer, &format!("{method} {}", saved["params"])));
        let line = json!({"method": method, "params": saved["params"], "answer": answer});
        writeln!(answers, "{line}").unwrap();
    }
    if std::env::var_os("SAVE_ANSWERS").is_some() {
        std::fs::write(format!("{FOLDER}/answers.jsonl"), answers).unwrap();
    } else {
        assert!(changed.is_empty(), "{} answers changed:\n{}", changed.len(), changed.join("\n"));
    }
}
