//! Offline reader for reviewed public fields. No network client.
pub mod capture;
use capture::{Result, entries, read, rows};
use serde_json::Value;
use std::path::Path;

type Projection = Box<dyn Fn(&Value) -> Result<Value>>;
type Operation = (&'static str, &'static str, bool, Projection);
fn project<T: serde::de::DeserializeOwned + serde::Serialize>(
    row: &Value,
    required: &[&str],
) -> Result<Value> {
    if !required.iter().all(|key| row.get(key).is_some()) {
        return Err("missing reviewed field");
    }
    let record: T =
        serde_json::from_value(row.clone()).map_err(|_| "reviewed field type changed")?;
    serde_json::to_value(record).map_err(|_| "cannot serialize projection")
}
fn project_row<T: serde::de::DeserializeOwned + serde::Serialize>(
    fields: &'static [&'static str],
) -> Projection {
    Box::new(move |v| project::<T>(v, fields))
}
pub fn collect(name: &str, path: &Path) -> Result<Vec<Value>> {
    let (route, pointer, array, project) = operation(name)?;
    let archive = read(path)?;
    let mut values = Vec::new();
    let mut found = false;
    for entry in entries(&archive, ORIGIN)? {
        if entry.url.path() != route || entry.method != "GET" {
            continue;
        }
        found = true;
        let doc = entry.json()?;
        if doc.pointer(pointer).is_some_and(Value::is_array) != array {
            return Err("response container changed");
        }
        for row in rows(&doc, pointer)? {
            values.push(project(row)?);
        }
    }
    if !found {
        return Err("reviewed GET absent from capture");
    }
    Ok(values)
}
