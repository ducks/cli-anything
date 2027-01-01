//! Generate independent read-only views from one explicit service contract.
use crate::{Error, capture, har};
use serde::{Deserialize, Serialize};
use std::{
    collections::{BTreeMap, BTreeSet},
    fs,
    path::Path,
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

    fn install(&self, root: &Path, name: &str, source: &str) -> Result<(), Error> {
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
        let contract = serde_json::to_string_pretty(self).map_err(|_| Error::Files)?;
        let docs = format!(
            "# {name}-cli\n\nGenerated from a reviewed plan and local fixture. No live verification.\n\n```json\n{contract}\n```\n\n{}",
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
    let source = plan.source(&capture::read(fixture)?)?;
    crate::staged(name, destination, offline, |root| {
        plan.install(root, name, &source)
    })
    .map_err(|e| e.to_string())
}
