//! Reads the values a screen sends. A wrong value becomes a 422 error, as in the Python API.

use serde_json::Value;

use crate::{Error, Result, py};

pub struct Params<'a>(pub &'a Value);

impl Params<'_> {
    pub fn invalid(&self, name: &str) -> Error {
        Error::api(422, format!("The value for {name} is not valid."))
    }

    fn get(&self, name: &str) -> Option<&Value> {
        self.0.get(name).filter(|value| !value.is_null())
    }

    pub fn text(&self, name: &str, max_characters: usize) -> Result<Option<String>> {
        let Some(value) = self.get(name) else { return Ok(None) };
        let text = value.as_str().ok_or_else(|| self.invalid(name))?;
        if py::len(text) > max_characters { Err(self.invalid(name)) } else { Ok(Some(text.to_string())) }
    }

    pub fn flag(&self, name: &str) -> Result<Option<bool>> {
        self.get(name).map(|value| value.as_bool().ok_or_else(|| self.invalid(name))).transpose()
    }

    pub fn required_int(&self, name: &str, min: i64, max: i64) -> Result<i64> {
        let value = self.get(name).and_then(Value::as_i64).filter(|value| (min..=max).contains(value));
        value.ok_or_else(|| self.invalid(name))
    }

    pub fn int(&self, name: &str, default: i64, min: i64, max: i64) -> Result<i64> {
        if self.get(name).is_none() { Ok(default) } else { self.required_int(name, min, max) }
    }

    pub fn id(&self, name: &str) -> Result<i32> {
        Ok(self.required_int(name, i32::MIN.into(), i32::MAX.into())? as i32)
    }

    pub fn fraction(&self, name: &str) -> Result<Option<f64>> {
        let Some(value) = self.get(name) else { return Ok(None) };
        value.as_f64().filter(|value| (0.0..=1.0).contains(value)).map(Some).ok_or_else(|| self.invalid(name))
    }

    pub fn choice<T>(&self, name: &str, parse: fn(&str) -> Option<T>) -> Result<Option<T>> {
        self.text(name, 100)?.map(|text| parse(&text).ok_or_else(|| self.invalid(name))).transpose()
    }

    pub fn one_of(&self, name: &str, choices: &[&str]) -> Result<String> {
        let text = self.text(name, 100)?.filter(|text| choices.contains(&text.as_str()));
        text.ok_or_else(|| self.invalid(name))
    }
}
