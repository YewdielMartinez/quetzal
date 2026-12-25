//! Reading tool arguments, with errors that say what to send instead.

use serde_json::{Map, Value};

pub const MAX_ITEMS: usize = 50;

pub struct Args<'a>(&'a Map<String, Value>);

impl<'a> Args<'a> {
    /// `value` as an object with only `allowed` keys.
    pub fn new(value: &'a Value, allowed: &[&str]) -> Result<Self, String> {
        static EMPTY: std::sync::OnceLock<Map<String, Value>> = std::sync::OnceLock::new();
        let map = match value {
            Value::Null => EMPTY.get_or_init(Map::new),
            Value::Object(map) => map,
            _ => return Err("Los argumentos deben ser un objeto.".into()),
        };
        if let Some(key) = map.keys().find(|k| !allowed.contains(&k.as_str())) {
            return Err(format!(
                "No existe el argumento «{key}». Disponibles: {}.",
                allowed.join(", ")
            ));
        }
        Ok(Self(map))
    }

    /// The key was sent, even as `null`.
    pub fn has(&self, key: &str) -> bool {
        self.0.contains_key(key)
    }

    pub fn text(&self, key: &str) -> Result<Option<&'a str>, String> {
        match self.0.get(key) {
            None | Some(Value::Null) => Ok(None),
            Some(Value::String(s)) => Ok(Some(s)),
            Some(_) => Err(format!("«{key}» debe ser texto.")),
        }
    }

    pub fn required(&self, key: &str) -> Result<&'a str, String> {
        self.text(key)?
            .filter(|s| !s.trim().is_empty())
            .ok_or_else(|| format!("Falta «{key}»."))
    }

    pub fn number(&self, key: &str) -> Result<Option<usize>, String> {
        match self.0.get(key) {
            None | Some(Value::Null) => Ok(None),
            Some(v) => v
                .as_u64()
                .map(|n| Some(usize::try_from(n).unwrap_or(usize::MAX)))
                .ok_or_else(|| format!("«{key}» debe ser un entero de 0 en adelante.")),
        }
    }

    /// `(offset, limit)` of a page.
    pub fn page(&self, default: usize) -> Result<(usize, usize), String> {
        let offset = self.number("offset")?.unwrap_or(0);
        let limit = self.number("limit")?.unwrap_or(default);
        Ok((offset, limit.clamp(1, MAX_ITEMS)))
    }

    pub fn list(&self, key: &str) -> Result<Option<Vec<String>>, String> {
        let wrong = || format!("«{key}» debe ser una lista de hasta {MAX_ITEMS} textos.");
        match self.0.get(key) {
            None | Some(Value::Null) => Ok(None),
            Some(Value::Array(items)) if items.len() <= MAX_ITEMS => items
                .iter()
                .map(|v| v.as_str().map(str::to_string))
                .collect::<Option<Vec<_>>>()
                .map(Some)
                .ok_or_else(wrong),
            Some(_) => Err(wrong()),
        }
    }
}
