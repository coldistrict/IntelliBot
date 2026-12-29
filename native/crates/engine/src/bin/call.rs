//! Answer requests from the command line, for tests and for comparing with the Python app.
//! Each input line is `method {json}`. Each output line is the answer. Nothing starts by
//! itself: no unfinished analysis is resumed unless `--start` is given. `--one-at-a-time`
//! makes an analysis repeatable.

use std::collections::HashMap;
use std::io::BufRead;

use ib_core::{Error, Settings};
use ib_engine::Engine;
use serde_json::{Value, json};

fn main() -> Result<(), Error> {
    let engine = Engine::open(Settings::load(&HashMap::new(), None))?;
    let given = |name: &str| std::env::args().any(|argument| argument == name);
    if given("--one-at-a-time") {
        ib_core::parallel::one_at_a_time();
    }
    if given("--start") {
        engine.start()?;
    }
    for line in std::io::stdin().lock().lines().map_while(Result::ok) {
        let (method, params) = line.split_once(' ').unwrap_or((&line, "{}"));
        let params: Value = serde_json::from_str(params).unwrap_or_default();
        println!(
            "{}",
            match engine.call(method, &params) {
                Ok(value) => json!({"ok": value}),
                Err(Error::Api { status, detail }) => json!({"error": {"status": status, "detail": detail}}),
                Err(error) => json!({"error": {"status": 500, "detail": error.to_string()}}),
            }
        );
    }
    Ok(())
}
