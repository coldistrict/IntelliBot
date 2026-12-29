//! Saved model replies. The same question to the same model is answered from here for free.

use serde_json::Value;

use crate::{Result, Session, py};

pub struct Key<'a> {
    pub provider: &'a str,
    pub model: &'a str,
    pub task_name: &'a str,
    pub prompt_version: &'a str,
    pub input_hash: &'a str,
}

pub fn hash(payload: &Value) -> String {
    py::sha256(&py::canonical_json(payload))
}

pub fn get(s: &mut Session, key: &Key) -> Result<Option<Value>> {
    let rows = s.query(
        "SELECT output_json FROM model_response_caches WHERE provider = $1 AND model = $2 \
         AND task_name = $3 AND prompt_version = $4 AND input_hash = $5",
        &[&key.provider, &key.model, &key.task_name, &key.prompt_version, &key.input_hash],
    )?;
    rows.first().map(|row| Ok(row.try_get(0)?)).transpose()
}

pub fn put(s: &mut Session, key: &Key, output: &Value) -> Result<()> {
    s.execute(
        "INSERT INTO model_response_caches \
         (provider, model, task_name, prompt_version, input_hash, output_json) \
         VALUES ($1, $2, $3, $4, $5, $6) ON CONFLICT DO NOTHING",
        &[&key.provider, &key.model, &key.task_name, &key.prompt_version, &key.input_hash, output],
    )?;
    Ok(())
}
