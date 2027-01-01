//! Standalone models only. HAR generation has a separate public scalar contract.
use super::{Scalar, safe_part};
use crate::capture::{self, Result};
use heck::{ToSnakeCase, ToUpperCamelCase};
use serde_json::{Value, json};
use std::{
    collections::{BTreeMap, BTreeSet},
    path::Path,
};

#[derive(Default)]
struct Field<'a> {
    children: BTreeMap<&'a str, Field<'a>>,
    selected: bool,
    nullable: bool,
    list: Option<bool>,
    element_nullable: bool,
    scalar: Option<Scalar>,
}

fn reviewed(key: &str) -> bool {
    safe_part(key) && !capture::sensitive(key)
}

impl<'a> Field<'a> {
    fn insert(&mut self, selector: &'a str) -> Result<()> {
        let mut field = self;
        for (depth, part) in selector
            .strip_prefix('/')
            .unwrap_or(selector)
            .split('/')
            .enumerate()
        {
            if depth >= 12 || !reviewed(part) || (depth > 0 && !selector.starts_with('/')) {
                return Err("invalid or sensitive model selector");
            }
            if field.selected {
                return Err("overlapping model selectors");
            }
            field = field.children.entry(part).or_default();
        }
        if field.selected || !field.children.is_empty() {
            return Err("overlapping model selectors");
        }
        field.selected = true;
        Ok(())
    }

    fn observe(&mut self, value: &Value) -> Result<()> {
        if value.is_null() {
            self.nullable = true;
        } else if self.selected {
            let list = value.is_array();
            if self.list.replace(list).is_some_and(|old| old != list) {
                return Err("conflicting field shapes");
            }
            if let Some(items) = value.as_array() {
                for item in items {
                    if item.is_null() {
                        self.element_nullable = true
                    } else {
                        Scalar::update(&mut self.scalar, item)?
                    }
                }
            } else {
                Scalar::update(&mut self.scalar, value)?;
            }
        } else {
            let obj = value.as_object().ok_or("expected a nested object")?;
            for (key, field) in &mut self.children {
                field.observe(obj.get(*key).ok_or("missing reviewed field")?)?;
            }
        }
        Ok(())
    }

    fn schema(&self) -> Result<Value> {
        fn nullable(schema: Value, yes: bool) -> Value {
            if yes {
                json!({"anyOf":[schema,{"type":"null"}]})
            } else {
                schema
            }
        }
        let schema = if self.selected {
            let item = match self
                .scalar
                .ok_or("cannot infer a null-only field or empty list")?
            {
                Scalar::Text => json!({"type":"string"}),
                Scalar::Bool => json!({"type":"boolean"}),
                Scalar::Integer | Scalar::Unsigned => json!({"type":"integer"}),
                Scalar::Float => json!({"type":"number"}),
            };
            if self.list == Some(true) {
                json!({"type":"array","items":nullable(item,self.element_nullable)})
            } else {
                item
            }
        } else {
            let mut properties = BTreeMap::new();
            for (key, field) in &self.children {
                properties.insert(*key, field.schema()?);
            }
            json!({"type":"object","properties":properties,"required":self.children.keys().collect::<Vec<_>>()})
        };
        Ok(nullable(schema, self.nullable))
    }

    fn emit(&self, record: &str, types: &mut BTreeSet<String>, out: &mut String) -> Result<()> {
        if !types.insert(record.to_owned()) {
            return Err("ambiguous Rust type names");
        }
        let mut names = BTreeSet::new();
        let mut body =
            format!("#[derive(serde::Deserialize, serde::Serialize)]\npub struct {record} {{\n");
        for (wire, field) in &self.children {
            let name = wire.to_snake_case();
            if name.is_empty() || !names.insert(name.clone()) {
                return Err("ambiguous Rust field names");
            }
            let mut ty = if field.selected {
                let scalar = field
                    .scalar
                    .ok_or("cannot infer a null-only field or empty list")?
                    .rust();
                match (field.list, field.element_nullable) {
                    (Some(true), true) => format!("Vec<Option<{scalar}>>"),
                    (Some(true), false) => format!("Vec<{scalar}>"),
                    _ => scalar.to_owned(),
                }
            } else {
                let nested = format!("{record}{}", wire.to_upper_camel_case());
                field.emit(&nested, types, out)?;
                nested
            };
            if field.nullable {
                ty = format!("Option<{ty}>")
            }
            body += &format!("    #[serde(rename = {wire:?})]\n    pub value_{name}: {ty},\n");
        }
        out.push_str(&body);
        out.push_str("}\n");
        Ok(())
    }
}

/// Infer a Serde model from an explicit allowlist, preserving nested wire shapes.
pub fn json_model(file: &Path, pointer: &str, selected: &BTreeSet<String>) -> Result<String> {
    infer(&capture::read(file)?, pointer, selected)
}
pub(crate) fn infer(doc: &Value, pointer: &str, selected: &BTreeSet<String>) -> Result<String> {
    let root = observe(doc, pointer, selected)?;
    let mut out = String::from(
        "// Generated by cli-anything json-model. Only selected fields are retained.\n",
    );
    root.emit("Record", &mut BTreeSet::new(), &mut out)?;
    Ok(out)
}

fn observe<'a>(doc: &Value, pointer: &str, selected: &'a BTreeSet<String>) -> Result<Field<'a>> {
    if selected.is_empty() || selected.len() > 64 {
        return Err("select 1-64 reviewed fields");
    }
    if !pointer.is_empty()
        && !pointer
            .strip_prefix('/')
            .is_some_and(|p| p.split('/').all(reviewed))
    {
        return Err("invalid or sensitive model pointer");
    }
    let mut root = Field::default();
    for selector in selected {
        root.insert(selector)?
    }
    let rows = capture::rows(doc, pointer)?;
    if rows.is_empty() {
        return Err("no rows to infer from");
    }
    for row in rows {
        root.observe(row)?
    }
    Ok(root)
}

pub(crate) fn schema(doc: &Value, pointer: &str, selected: &BTreeSet<String>) -> Result<Value> {
    let mut shape = observe(doc, pointer, selected)?.schema()?;
    if doc.pointer(pointer).is_some_and(Value::is_array) {
        shape = json!({"type":"array","items":shape});
    }
    let mut path = pointer;
    while let Some((parent, key)) = path.rsplit_once('/') {
        if doc.pointer(parent).is_some_and(Value::is_array) {
            let idx = key.parse::<usize>().map_err(|_| "invalid array index")?;
            if idx > 1024 {
                return Err("array index exceeds OpenAPI projection limit");
            }
            let mut prefix = vec![json!({}); idx];
            prefix.push(shape);
            shape = json!({"type":"array","minItems":idx+1,"prefixItems":prefix});
        } else {
            shape = json!({"type":"object","properties":{(key):shape},"required":[key]});
        }
        path = parent;
    }
    Ok(shape)
}
