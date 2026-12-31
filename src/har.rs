//! Offline, explicit projections. The reviewed plan is the only source of identifiers.
use crate::capture::{self, Result};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::{
    collections::{BTreeMap, BTreeSet},
    fs,
    path::Path,
    process::Command,
};

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Plan {
    origin: String,
    operations: BTreeMap<String, Operation>,
}
#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Operation {
    path: String,
    access: Access,
    #[serde(default)]
    pointer: String,
    #[serde(default)]
    fields: BTreeSet<String>,
}
#[derive(Deserialize, Serialize, PartialEq)]
#[serde(rename_all = "lowercase")]
enum Access {
    Public,
    Authenticated,
    Subscription,
    Privileged,
    Unknown,
}

fn reviewed(path: &Path) -> Result<Plan> {
    let plan: Plan =
        serde_json::from_value(capture::read(path)?).map_err(|_| "invalid review plan")?;
    validate(&plan)?;
    Ok(plan)
}

pub fn inspect(path: &Path, site: &str, review: Option<&Path>) -> Result<Value> {
    let plan = review.map(reviewed).transpose()?;
    if plan.as_ref().is_some_and(|p| p.origin != site) {
        return Err("review plan origin mismatch");
    }
    let archive = capture::read(path)?;
    let entries = capture::entries(&archive, site)?;
    let observations = entries
        .iter()
        .map(|e| {
            let reviewed = plan
                .iter()
                .flat_map(|p| p.operations.iter())
                .filter(|(_, op)| e.method == "GET" && op.path == e.url.path())
                .map(|(name, op)| (name, &op.access))
                .collect::<BTreeMap<_, _>>();
            json!({
                "reviewed":reviewed,
                "index":e.index,"method":e.method,"status":e.status,"format":e.format,
                "query":e.url.query().is_some(),"access_signal":e.access,
                "json_candidate":e.candidate() && e.json().is_ok()
            })
        })
        .collect::<Vec<_>>();
    Ok(json!({"schema_version":1,"observations":observations}))
}

fn safe_part(name: &str) -> bool {
    !name.is_empty()
        && name.len() <= 80
        && name
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-' | b'.'))
        && !matches!(name, "." | "..")
}
fn validate(plan: &Plan) -> Result<()> {
    capture::origin(&plan.origin)?;
    if plan.operations.is_empty() || plan.operations.len() > 64 {
        return Err("expected 1-64 operations");
    }
    for (name, op) in &plan.operations {
        if !super::valid_name(name)
            || !op.path.starts_with('/')
            || !op.path[1..].split('/').all(safe_part)
            || (!op.pointer.is_empty()
                && (!op.pointer.starts_with('/')
                    || !op.pointer[1..]
                        .split('/')
                        .all(|key| safe_part(key) && !capture::sensitive(key))))
            || plan
                .operations
                .values()
                .any(|other| other.path == op.path && other.access != op.access)
            || op.fields.len() > 64
            || op
                .fields
                .iter()
                .any(|f| !safe_part(f) || capture::sensitive(f))
        {
            return Err("invalid operation, path, pointer or sensitive field in review plan");
        }
    }
    Ok(())
}

#[derive(Clone, Copy, PartialEq)]
enum Scalar {
    Text,
    Bool,
    Integer,
    Unsigned,
    Float,
}
impl Scalar {
    fn from(value: &Value) -> Result<Self> {
        match value {
            Value::String(_) => Ok(Self::Text),
            Value::Bool(_) => Ok(Self::Bool),
            Value::Number(n) if n.is_i64() => Ok(Self::Integer),
            Value::Number(n) if n.is_u64() => Ok(Self::Unsigned),
            Value::Number(_) => Ok(Self::Float),
            _ => Err("select scalar fields only"),
        }
    }
    fn rust(self) -> &'static str {
        match self {
            Self::Text => "String",
            Self::Bool => "bool",
            Self::Integer => "i64",
            Self::Unsigned => "u64",
            Self::Float => "f64",
        }
    }
    fn sample(self) -> Value {
        match self {
            Self::Text => json!("sample"),
            Self::Bool => json!(true),
            Self::Float => json!(1.5),
            _ => json!(1),
        }
    }
}

type Fields<'a> = BTreeMap<&'a String, (Option<Scalar>, bool)>;
fn observe<'a>(
    fields: &mut Fields<'a>,
    rows: &[Value],
    selected: &'a BTreeSet<String>,
) -> Result<()> {
    for row in rows {
        for field in selected {
            let (kind, nullable) = fields.entry(field).or_insert((None, false));
            let v = row.get(field).ok_or("missing reviewed field")?;
            if v.is_null() {
                *nullable = true;
                continue;
            }
            let current = Scalar::from(v)?;
            if kind.replace(current).is_some_and(|k| k != current) {
                return Err("conflicting field types");
            }
        }
    }
    Ok(())
}

/// Generate a reusable Serde record from explicitly selected scalar fields.
pub fn json_model(file: &Path, pointer: &str, selected: &BTreeSet<String>) -> Result<String> {
    use heck::ToSnakeCase;
    if selected.is_empty()
        || selected.len() > 64
        || selected
            .iter()
            .any(|key| !safe_part(key) || capture::sensitive(key))
    {
        return Err("select 1-64 reviewed non-sensitive scalar fields");
    }
    let doc = capture::read(file)?;
    let mut fields = Fields::new();
    observe(&mut fields, capture::rows(&doc, pointer)?, selected)?;
    if fields.is_empty() {
        return Err("no rows to infer from");
    }
    let mut names = BTreeSet::new();
    let mut out = String::from(
        "// Generated by cli-anything json-model. Only selected fields are retained.\n#[derive(serde::Deserialize, serde::Serialize)]\npub struct Record {\n",
    );
    for (wire, (kind, nullable)) in fields {
        let name = wire.to_snake_case();
        if name.is_empty() || !names.insert(name.clone()) {
            return Err("ambiguous Rust field names");
        }
        let ty = kind.ok_or("cannot infer a null-only field")?.rust();
        let rust = if nullable {
            format!("Option<{ty}>")
        } else {
            ty.to_owned()
        };
        out += &format!("    #[serde(rename = {wire:?})]\n    pub value_{name}: {rust},\n");
    }
    out += "}\n";
    Ok(out)
}

pub struct Generated {
    api: String,
    names: Vec<String>,
    contract: Value,
}

pub fn infer(har: &Path, review: &Path) -> Result<Generated> {
    let mut plan = reviewed(review)?;
    plan.operations
        .retain(|_, op| op.access == Access::Public && !op.fields.is_empty());
    let archive = capture::read(har)?;
    let entries = capture::entries(&archive, &plan.origin)?;
    let mut api = String::new();
    let mut names = Vec::new();
    let mut schema = BTreeMap::new();
    let mut cases = String::new();
    for (name, op) in &plan.operations {
        let mut fields = BTreeMap::new();
        let mut many = None;
        for entry in entries
            .iter()
            .filter(|e| e.url.path() == op.path && e.method == "GET")
        {
            let doc = entry.json()?;
            let array = doc.pointer(&op.pointer).is_some_and(Value::is_array);
            if many.replace(array).is_some_and(|old| old != array) {
                return Err("conflicting response containers");
            }
            observe(&mut fields, capture::rows(&doc, &op.pointer)?, &op.fields)?;
        }
        let array = many.ok_or("reviewed GET absent from capture")?;
        if fields.is_empty() {
            return Err("no rows to infer from");
        }
        let id = names.len();
        names.push(name.clone());
        let mut sample = json!({});
        let mut columns = BTreeMap::new();
        let mut required = Vec::new();
        api += &format!("#[derive(serde::Serialize,serde::Deserialize)]\npub struct Row{id} {{\n");
        for (idx, (field, (kind, nullable))) in fields.into_iter().enumerate() {
            let kind = kind.ok_or("cannot infer a null-only field")?;
            let mut ty = kind.rust().to_owned();
            if nullable {
                ty = format!("Option<{ty}>")
            }
            sample[field] = kind.sample();
            api += &format!("#[serde(rename={field:?})] pub field_{idx}: {ty},\n");
            required.push(field.as_str());
            columns.insert(field, ty);
        }
        schema.insert(name, json!({"array":array,"fields":columns}));
        api += "}\n";
        let sample = sample.to_string();
        api += &format!(
            "#[test] fn synthetic_{id}() {{let row:Value=serde_json::from_str({sample:?}).unwrap(); assert_eq!(project::<Row{id}>(&row,&{required:?}).unwrap(),row);assert!(project::<Row{id}>(&serde_json::json!({{}}),&{required:?}).is_err());}}\n"
        );
        cases += &format!(
            "{name:?}=>({path:?},{pointer:?},{array},project_row::<Row{id}>(&{required:?})),\n",
            path = op.path,
            pointer = op.pointer
        );
    }
    if names.is_empty() {
        return Err("no reviewed public projections with fields");
    }
    let origin = &plan.origin;
    api += &format!(
        "pub const ORIGIN:&str={origin:?};\npub fn operation(name:&str)->capture::Result<Operation>{{Ok(match name{{{cases}_=>return Err(\"unknown operation\")}})}}"
    );
    Ok(Generated {
        api,
        names,
        contract: json!({"schema_version":1,"plan":plan,"schema":schema}),
    })
}

impl Generated {
    pub(crate) fn install(&self, root: &Path, name: &str) -> std::result::Result<(), super::Error> {
        let api = root.join(format!("crates/{name}-api"));
        let cli = root.join(format!("crates/{name}-cli"));
        let api_src = api.join("src/lib.rs");
        let cli_src = cli.join("src/main.rs");
        let reader = api.join("src/capture.rs");
        let write =
            |path: &Path, content: &str| fs::write(path, content).map_err(|_| super::Error::Files);
        write(
            &api_src,
            &format!("{}\n{}", include_str!("../templates/har/api.rs"), self.api),
        )?;
        write(&reader, include_str!("capture.rs"))?;
        write(
            &cli_src,
            &super::render(include_str!("../templates/har/main.rs"), name)
                .replace("__NAMES__", &format!("{:?}", self.names)),
        )?;
        fs::remove_file(cli.join("src/credentials.rs")).map_err(|_| super::Error::Files)?;
        for (dir, deps) in [(&api, "url = \"2\"\nbase64 = \"0.23\"\n"), (&cli, "")] {
            let manifest = dir.join("Cargo.toml");
            let original = fs::read_to_string(&manifest).map_err(|_| super::Error::Files)?;
            let filtered = original
                .lines()
                .take_while(|l| *l != "[dev-dependencies]")
                .filter(|l| {
                    !["reqwest ", "secrecy.", "rpassword ", "thiserror "]
                        .iter()
                        .any(|s| l.starts_with(s))
                })
                .collect::<Vec<_>>()
                .join("\n");
            write(&manifest, &format!("{}\n{deps}", filtered.trim_end()))?;
        }
        let workspace = super::render(include_str!("../templates/rust/Cargo.toml"), name);
        let workspace = workspace
            .lines()
            .filter(|l| !l.starts_with("secrecy ") && !l.starts_with("tokio "))
            .collect::<Vec<_>>()
            .join("\n");
        write(&root.join("Cargo.toml"), &format!("{workspace}\n"))?;
        let contract =
            serde_json::to_string_pretty(&self.contract).map_err(|_| super::Error::Files)?;
        write(&root.join("docs/har.json"), &format!("{contract}\n"))?;
        let doc = format!(
            "# {name} offline HAR reader\n\nGenerated from a reviewed field plan. No service calls, authentication or live verification. Only public operations generated. See docs/har.json for declared access and observed scalar types.\n\nRun `cargo test --locked`, then `cargo run --locked -- {} --har /private/sample.har --check`. Replace `--check` with `--json` for selected values from all matching GETs in capture order. Exit 4 indicates invalid input or incompatible schema. Keep captures outside Git and review projected values before sharing.\n",
            self.names[0]
        );
        for file in ["README.md", "docs/api.md", "docs/architecture.md"] {
            write(&root.join(file), &doc)?
        }
        let status = Command::new("rustfmt")
            .args(["--edition", "2024"])
            .arg(api_src)
            .arg(cli_src)
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .status();
        if !status.is_ok_and(|s| s.success()) {
            return Err(super::Error::Format);
        }
        Ok(())
    }
}
