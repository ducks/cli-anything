//! Generate independent read-only views from one explicit service contract.
use crate::{Error, capture, har};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::{
    collections::{BTreeMap, BTreeSet},
    fs,
    path::{Path, PathBuf},
    process::{Command, Stdio},
};

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Plan {
    origin: String,
    path: String,
    method: String,
    auth: Auth,
    commands: BTreeMap<String, View>,
}
#[derive(Deserialize, Serialize)]
#[serde(tag = "type", rename_all = "lowercase", deny_unknown_fields)]
pub(crate) enum Auth {
    None {},
    Bearer {},
    Cookie { name: String },
}
#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct View {
    #[serde(default)]
    pointer: String,
    fields: BTreeSet<String>,
    #[serde(default)]
    format: Format,
}
#[derive(Deserialize, Serialize, Default)]
#[serde(rename_all = "lowercase")]
enum Format {
    #[default]
    Fields,
    Compact,
}

fn validate_contract(origin: &str, method: &str, path: &str, auth: &Auth) -> capture::Result<()> {
    capture::origin(origin)?;
    if method != "GET"
        || !path
            .strip_prefix('/')
            .is_some_and(|p| p.split('/').all(har::safe_part))
    {
        return Err("expected GET and a fixed absolute path without query or fragment");
    }
    if let Auth::Cookie { name } = auth
        && !har::safe_part(name)
    {
        return Err("invalid cookie name");
    }
    Ok(())
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Contract {
    pub origin: String,
    pub method: String,
    pub path: String,
    pub auth: Auth,
}

pub(crate) fn contract(doc: serde_json::Value) -> capture::Result<Contract> {
    if doc.get("commands").is_some() {
        let plan: Plan = serde_json::from_value(doc).map_err(|_| "invalid endpoint plan")?;
        plan.validate()?;
        return Ok(Contract {
            origin: plan.origin,
            method: plan.method,
            path: plan.path,
            auth: plan.auth,
        });
    }
    let c: Contract = serde_json::from_value(doc).map_err(|_| "invalid auth contract")?;
    validate_contract(&c.origin, &c.method, &c.path, &c.auth)?;
    Ok(c)
}

impl Plan {
    fn validate(&self) -> capture::Result<()> {
        validate_contract(&self.origin, &self.method, &self.path, &self.auth)?;
        if !(1..=64).contains(&self.commands.len()) {
            return Err("expected 1-64 commands");
        }
        for command in self.commands.keys() {
            let parts: Vec<_> = command.split(' ').collect();
            if parts.len() > 2
                || parts
                    .iter()
                    .any(|s| !crate::valid_name(s) || matches!(*s, "help" | "credentials" | "info"))
                || (parts.len() == 2 && self.commands.contains_key(parts[0]))
            {
                return Err("invalid, reserved or conflicting command name");
            }
        }
        Ok(())
    }

    fn source(&self, doc: &serde_json::Value) -> capture::Result<String> {
        self.validate()?;
        let mut models = String::new();
        let mut specs = String::new();
        for (index, (command, view)) in self.commands.iter().enumerate() {
            let model = har::model::infer(doc, &view.pointer, &view.fields)?;
            let array = doc.pointer(&view.pointer).is_some_and(|v| v.is_array());
            let ty = if array {
                format!("Vec<view{index}::Record>")
            } else {
                format!("view{index}::Record")
            };
            let compact = matches!(view.format, Format::Compact);
            models += &format!("mod view{index} {{\n{model}}}\n");
            specs += &format!(
                "View{{name:{command:?},pointer:{:?},compact:{compact},decode:decode::<{ty}>}},\n",
                view.pointer
            );
        }
        let auth = match &self.auth {
            Auth::None {} => "Auth::None".into(),
            Auth::Bearer {} => "Auth::Bearer".into(),
            Auth::Cookie { name } => format!("Auth::Cookie({name:?})"),
        };
        Ok(format!(
            "const AUTH:Auth={auth};\nconst ROUTE:&str={:?};\npub const VIEWS:&[View]=&[{specs}];\n{models}",
            self.path
        ))
    }

    fn install(&self, root: &Path, name: &str, source: &str, spec: &str) -> Result<(), Error> {
        let api = root.join(format!("crates/{name}-api/src/lib.rs"));
        let cli = root.join(format!("crates/{name}-cli"));
        let main = cli.join("src/main.rs");
        let read = |p: &Path| fs::read_to_string(p).map_err(|_| Error::Files);
        let write = |p: &Path, s: &str| fs::write(p, s).map_err(|_| Error::Files);
        let base = read(&api)?.replace("https://api.example.invalid", &self.origin);
        write(
            &api,
            &format!(
                "{base}\n{}\n{source}",
                include_str!("../templates/endpoint/api.rs")
            ),
        )?;
        let attrs = format!(
            "\"application\", \"{name}-cli\", \"origin\", {:?}, \"route\", {:?}, \"auth\", {:?}",
            self.origin,
            self.path,
            serde_json::to_string(&self.auth).map_err(|_| Error::Files)?
        );
        write(
            &main,
            &crate::render(include_str!("../templates/endpoint/main.rs"), name)
                .replace("__CREDENTIAL_ATTRS__", &attrs),
        )?;
        let manifest = cli.join("Cargo.toml");
        write(
            &manifest,
            &format!("{}\ntokio.workspace = true\n", read(&manifest)?),
        )?;
        write(&root.join("docs/openapi.json"), &format!("{spec}\n"))?;
        let contract = serde_json::to_string_pretty(self).map_err(|_| Error::Files)?;
        let docs = format!(
            "# {name}-cli\n\nGenerated from a reviewed plan and local fixture. No live verification. See `docs/openapi.json` for the reviewed response schema.\n\n```json\n{contract}\n```\n\n{}",
            include_str!("../templates/endpoint/usage.md")
        );
        for path in ["README.md", "docs/api.md", "docs/architecture.md"] {
            write(&root.join(path), &docs)?;
        }
        if !Command::new("rustfmt")
            .args(["--edition", "2024"])
            .arg(api)
            .arg(main)
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status()
            .is_ok_and(|s| s.success())
        {
            return Err(Error::Format);
        }
        Ok(())
    }
}

pub fn generate(
    name: &str,
    plan: &Path,
    fixture: &Path,
    destination: &Path,
    offline: bool,
) -> Result<(), String> {
    let plan: Plan =
        serde_json::from_value(capture::read(plan)?).map_err(|_| "invalid endpoint plan")?;
    let doc = capture::read(fixture)?;
    let source = plan.source(&doc)?;
    let mut spec = Spec::default();
    spec.add(&plan, &doc, BTreeMap::new())?;
    let spec = spec.render()?;
    crate::staged(name, destination, offline, |root| {
        plan.install(root, name, &source, &spec)
    })
    .map_err(|e| e.to_string())
}

#[derive(Default)]
struct Spec {
    origin: Option<String>,
    paths: BTreeMap<String, Value>,
    schemes: BTreeMap<String, Value>,
}

impl Spec {
    fn add(
        &mut self,
        plan: &Plan,
        doc: &Value,
        query: BTreeMap<String, Value>,
    ) -> capture::Result<()> {
        plan.validate()?;
        if self.origin.as_ref().is_some_and(|s| s != &plan.origin)
            || self.paths.contains_key(&plan.path)
        {
            return Err("expected distinct GET paths on one origin");
        }
        self.origin = Some(plan.origin.clone());
        let mut shapes = Vec::new();
        for view in plan.commands.values() {
            shapes.push(har::model::schema(doc, &view.pointer, &view.fields)?);
        }
        let schema = if shapes.len() == 1 {
            shapes.remove(0)
        } else {
            json!({"allOf":shapes})
        };
        let auth = match &plan.auth {
            Auth::None {} => None,
            Auth::Bearer {} => Some(("bearer".into(), json!({"type":"http","scheme":"bearer"}))),
            Auth::Cookie { name } => Some((
                format!("cookie_{name}"),
                json!({"type":"apiKey","in":"cookie","name":name}),
            )),
        };
        let security = if let Some((key, def)) = auth {
            self.schemes.insert(key.clone(), def);
            json!([{(key):[]}])
        } else {
            json!([])
        };
        let mut params = Vec::new();
        for (key, v) in query {
            if !har::safe_part(&key) || capture::sensitive(&key) {
                return Err("invalid query name");
            }
            let ty = match &v {
                Value::String(s) if har::safe_part(s) => "string",
                Value::Number(n) if n.is_i64() => "integer",
                Value::Bool(_) => "boolean",
                _ => return Err("expected reviewed fixed query literals"),
            };
            params.push(
                json!({"in":"query","name":key,"required":true,"schema":{"type":ty,"const":v}}),
            );
        }
        let commands = plan.commands.keys().collect::<Vec<_>>();
        self.paths.insert(plan.path.clone(),json!({"get":{
            "summary":commands.iter().map(|s|s.as_str()).collect::<Vec<_>>().join(", "),
            "x-cli-commands":commands,"security":security,"parameters":params,
            "responses":{"200":{"description":"Reviewed response fields","content":{"application/json":{"schema":schema}}}}
        }}));
        Ok(())
    }

    fn render(self) -> capture::Result<String> {
        let origin = self.origin.ok_or("expected at least one plan")?;
        serde_json::to_string_pretty(&json!({
            "openapi":"3.1.0","info":{"title":format!("{origin} reviewed GET operations"),"version":"1",
            "description":"Partial client contract inferred from reviewed plans and synthetic fixtures. No live verification."},
            "servers":[{"url":origin}],"paths":self.paths,"components":{"securitySchemes":self.schemes}
        })).map_err(|_|"cannot serialize OpenAPI")
    }
}

/// Standalone documentation can also describe fixed query literals used by an existing client.
pub fn openapi(plans: &[PathBuf], fixtures: &[PathBuf]) -> capture::Result<String> {
    if plans.len() != fixtures.len() {
        return Err("provide one fixture per plan");
    }
    let mut spec = Spec::default();
    for (path, sample) in plans.iter().zip(fixtures) {
        let mut raw = capture::read(path)?;
        let query = raw
            .as_object_mut()
            .and_then(|o| o.remove("fixed_query"))
            .map(serde_json::from_value)
            .transpose()
            .map_err(|_| "invalid fixed query")?
            .unwrap_or_default();
        let plan: Plan = serde_json::from_value(raw).map_err(|_| "invalid endpoint plan")?;
        spec.add(&plan, &capture::read(sample)?, query)?;
    }
    spec.render()
}
