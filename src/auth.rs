//! Passive HAR analysis. Only fixed labels, counts and entry indexes leave this module.
use crate::{
    capture::{self, Result},
    endpoint::{self, Auth},
};
use serde::Serialize;
use serde_json::{Value, json};
use std::{
    collections::{BTreeMap, BTreeSet},
    path::Path,
};

use endpoint::Contract;

pub struct Review {
    origin: String,
    contract: Option<Contract>,
}

#[derive(Serialize)]
struct Observation {
    index: usize,
    method: String,
    status: u16,
    format: &'static str,
    access_signal: &'static str,
    signals: BTreeSet<&'static str>,
    query: bool,
    body: bool,
}

fn items<'a>(value: &'a Value, key: &str) -> impl Iterator<Item = &'a Value> {
    value[key].as_array().into_iter().flatten()
}

fn signals(req: &Value, res: &Value, contract: Option<&Contract>) -> BTreeSet<&'static str> {
    let mut out = BTreeSet::new();
    for cookie in items(req, "cookies") {
        out.insert("cookie");
        if let Some(Auth::Cookie { name }) = contract.map(|c| &c.auth)
            && cookie["name"].as_str() == Some(name.as_str())
        {
            out.insert("reviewed-cookie-present");
        }
    }
    for header in items(req, "headers") {
        let key = header["name"]
            .as_str()
            .unwrap_or_default()
            .to_ascii_lowercase();
        let signal = match key.as_str() {
            ":authority" => continue,
            "cookie" => "cookie",
            "authorization" => {
                let scheme = header["value"]
                    .as_str()
                    .unwrap_or_default()
                    .split_ascii_whitespace()
                    .next()
                    .unwrap_or("");
                if scheme.eq_ignore_ascii_case("bearer") {
                    "bearer"
                } else if scheme.eq_ignore_ascii_case("basic") {
                    "basic"
                } else {
                    "authorization"
                }
            }
            n if n.contains("csrf") || n.contains("xsrf") => "csrf",
            "x-api-key" | "api-key" => "api-key",
            n if capture::sensitive(n) => "sensitive-header",
            _ => continue,
        };
        out.insert(signal);
    }
    for header in items(res, "headers") {
        match header["name"]
            .as_str()
            .unwrap_or_default()
            .to_ascii_lowercase()
            .as_str()
        {
            "www-authenticate" => {
                out.insert("challenge");
            }
            "set-cookie" => {
                out.insert("set-cookie");
            }
            _ => {}
        }
    }
    if items(res, "cookies").next().is_some() {
        out.insert("set-cookie");
    }
    out
}

type Routes = BTreeMap<(String, String), Vec<Observation>>;

impl Review {
    pub fn new(origin: Option<String>, plan: Option<&Path>) -> Result<Self> {
        match (origin, plan) {
            (Some(origin), None) => {
                capture::origin(&origin)?;
                Ok(Self {
                    origin,
                    contract: None,
                })
            }
            (None, Some(file)) => {
                let c = endpoint::contract(capture::read(file)?)?;
                Ok(Self {
                    origin: c.origin.clone(),
                    contract: Some(c),
                })
            }
            _ => Err("supply either an origin or a plan"),
        }
    }

    fn declared(&self) -> Option<&'static str> {
        self.contract.as_ref().map(|c| match c.auth {
            Auth::None {} => "none",
            Auth::Cookie { .. } => "cookie",
            Auth::Bearer {} => "bearer",
        })
    }

    pub fn validation(&self) -> Value {
        json!({"schema_version":1,"declared_auth":self.declared(),"valid":self.contract.is_some(),"verified":false})
    }

    fn collect(&self, file: &Path) -> Result<Routes> {
        let archive = capture::read(file)?;
        let mut routes = Routes::new();
        for e in capture::entries(&archive, &self.origin)? {
            if self
                .contract
                .as_ref()
                .is_some_and(|c| c.path != e.url.path() || c.method != e.method)
            {
                continue;
            }
            let raw = &archive["log"]["entries"][e.index];
            let req = &raw["request"];
            let mut evidence = signals(req, &raw["response"], self.contract.as_ref());
            if !e.url.username().is_empty() || e.url.password().is_some() {
                evidence.insert("url-credentials");
            }
            if ["headers", "cookies"].iter().any(|key| {
                req.get(key).is_some_and(|v| {
                    v.as_array().is_none_or(|a| {
                        a.iter()
                            .any(|item| item["name"].as_str().is_none_or(str::is_empty))
                    })
                })
            }) {
                evidence.insert("incomplete-metadata");
            }
            let obs = Observation {
                index: e.index,
                method: e.method.into(),
                status: e.status,
                format: e.format,
                access_signal: e.access,
                signals: evidence,
                query: e.url.query().is_some()
                    || req
                        .get("queryString")
                        .is_some_and(|v| v.as_array().is_none_or(|a| !a.is_empty())),
                body: req.get("postData").is_some(),
            };
            routes
                .entry((e.method.into(), e.url.path().into()))
                .or_default()
                .push(obs);
        }
        Ok(routes)
    }

    pub fn inspect(&self, file: &Path) -> Result<Value> {
        let mut rows: Vec<_> = self.collect(file)?.into_values().flatten().collect();
        rows.sort_by_key(|r| r.index);
        Ok(json!({"schema_version":1,"declared_auth":self.declared(),"observations":rows}))
    }

    pub fn report(&self, file: &Path, second: Option<&Path>) -> Result<Value> {
        let left = self.collect(file)?;
        let right = second
            .map(|p| self.collect(p))
            .transpose()?
            .unwrap_or_default();
        let keys: BTreeSet<_> = left.keys().chain(right.keys()).collect();
        let mut routes = Vec::new();
        for key in keys {
            let a = left.get(key).map(Vec::as_slice).unwrap_or_default();
            let b = right.get(key).map(Vec::as_slice).unwrap_or_default();
            let (access, confidence) = assessment(a, b, second.is_some());
            let mut row = json!({"method":key.0,"access":access,"confidence":confidence});
            if second.is_some() {
                row["anonymous"] = summary(a);
                row["authenticated"] = summary(b);
            } else {
                row["observed"] = summary(a);
            }
            routes.push(row);
        }
        Ok(
            json!({"schema_version":1,"declared_auth":self.declared(),"routes":routes,
            "session_expiration":"unknown","refresh":"unknown"}),
        )
    }
}

fn summary(rows: &[Observation]) -> Value {
    let mut statuses = BTreeMap::new();
    for r in rows {
        *statuses.entry(r.status).or_insert(0usize) += 1;
    }
    let signals: BTreeSet<_> = rows.iter().flat_map(|o| &o.signals).collect();
    let indexes: Vec<_> = rows.iter().map(|o| o.index).collect();
    json!({"indexes":indexes,"statuses":statuses,"signals":signals,
        "query":rows.iter().any(|r|r.query),"body":rows.iter().any(|r|r.body)})
}

fn assessment(a: &[Observation], b: &[Observation], paired: bool) -> (&'static str, &'static str) {
    let unknown = ("unknown", "none");
    if a.is_empty()
        || (paired && b.is_empty())
        || a.iter()
            .chain(b)
            .any(|r| r.query || r.body || r.method == "OTHER")
    {
        return unknown;
    }
    if a.iter().all(|r| r.status == 401) {
        if !paired {
            return ("authentication-challenge", "observed");
        }
        if a.iter().all(|r| {
            r.signals
                .iter()
                .all(|s| matches!(*s, "challenge" | "set-cookie"))
        }) && b.iter().all(|r| (200..300).contains(&r.status))
        {
            return ("authentication-likely", "inferred");
        }
    }
    if a.iter().chain(b).all(|r| r.status == 403) {
        return ("forbidden", "observed");
    }
    if a.iter().chain(b).all(|r| r.status == 402) {
        return ("payment-signal", "observed");
    }
    unknown
}
