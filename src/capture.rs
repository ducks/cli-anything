//! Shared by the generator and its standalone offline readers. Never replay requests.
use base64::{Engine as _, engine::general_purpose::STANDARD};
use serde_json::Value;
use std::{fs::File, io::Read, path::Path};
use url::Url;

pub type Result<T> = std::result::Result<T, &'static str>;
const MAX_BYTES: u64 = 32 * 1024 * 1024;

pub fn read(path: &Path) -> Result<Value> {
    let mut bytes = Vec::new();
    File::open(path)
        .and_then(|f| f.take(MAX_BYTES + 1).read_to_end(&mut bytes))
        .map_err(|_| "cannot read input")?;
    if bytes.len() as u64 > MAX_BYTES {
        return Err("input exceeds 32 MiB");
    }
    serde_json::from_slice(&bytes).map_err(|_| "invalid JSON input")
}

pub fn origin(input: &str) -> Result<Url> {
    let url = Url::parse(input).map_err(|_| "invalid origin")?;
    if url.scheme() != "https" || url.origin().ascii_serialization() != input {
        return Err("expected a canonical HTTPS origin without a path");
    }
    Ok(url)
}

pub struct Entry<'a> {
    pub index: usize,
    pub url: Url,
    pub method: &'a str,
    pub status: u16,
    pub format: &'static str,
    pub access: &'static str,
    content: &'a Value,
    body: bool,
}

pub fn entries<'a>(archive: &'a Value, site: &str) -> Result<Vec<Entry<'a>>> {
    let site = origin(site)?;
    let list = archive["log"]["entries"]
        .as_array()
        .ok_or("expected HAR log.entries")?;
    let mut selected = Vec::new();
    for (index, entry) in list.iter().enumerate() {
        let request = &entry["request"];
        let response = &entry["response"];
        let Ok(url) = Url::parse(request["url"].as_str().unwrap_or_default()) else {
            continue;
        };
        if url.scheme() != "https" || url.origin() != site.origin() {
            continue;
        }
        let method = request["method"]
            .as_str()
            .filter(|m| {
                matches!(
                    *m,
                    "GET" | "HEAD" | "POST" | "PATCH" | "PUT" | "DELETE" | "OPTIONS"
                )
            })
            .unwrap_or("OTHER");
        let status = response["status"]
            .as_u64()
            .and_then(|n| n.try_into().ok())
            .unwrap_or(0);
        let content = &response["content"];
        let mime = content["mimeType"]
            .as_str()
            .unwrap_or_default()
            .split(';')
            .next()
            .unwrap_or_default()
            .trim()
            .to_ascii_lowercase();
        let format = match mime.as_str() {
            "application/json" => "json",
            m if m.ends_with("+json") => "json",
            "text/html" => "html",
            "text/x-component" => "component",
            _ => "other",
        };
        let credentials = !url.username().is_empty()
            || url.password().is_some()
            || request
                .get("cookies")
                .is_some_and(|c| c.as_array().is_none_or(|a| !a.is_empty()))
            || request.get("headers").is_some_and(|h| {
                h.as_array().is_none_or(|headers| {
                    headers.iter().any(|h| {
                        let name = h["name"].as_str().unwrap_or_default().to_ascii_lowercase();
                        // HTTP/2 and HTTP/3 :authority identifies the host.
                        if name == ":authority" {
                            return false;
                        }
                        name.is_empty()
                            || [
                                "cookie",
                                "auth",
                                "token",
                                "key",
                                "secret",
                                "session",
                                "signature",
                                "csrf",
                            ]
                            .iter()
                            .any(|k| name.contains(k))
                    })
                })
            })
            || url.query_pairs().any(|(key, _)| sensitive(&key))
            || request.get("queryString").is_some_and(|q| {
                q.as_array().is_none_or(|items| {
                    items
                        .iter()
                        .any(|q| q["name"].as_str().is_none_or(sensitive))
                })
            });
        let access = match status {
            401 => "authentication-required",
            402 => "payment-signal",
            403 => "forbidden",
            _ if credentials => "credentials-observed",
            _ => "unknown",
        };
        selected.push(Entry {
            index,
            url,
            method,
            status,
            format,
            access,
            content,
            body: request.get("postData").is_some(),
        });
    }
    Ok(selected)
}

pub fn sensitive(name: &str) -> bool {
    let normalized = name.to_ascii_lowercase().replace(['-', '_'], "");
    [
        "auth",
        "cookie",
        "secret",
        "credential",
        "token",
        "password",
        "passwd",
        "apikey",
        "session",
        "signature",
        "csrf",
        "privatekey",
        "accesskey",
        "bearer",
        "email",
        "phone",
        "jwt",
        "refresh",
        "key",
    ]
    .iter()
    .any(|s| normalized.contains(s))
}

impl Entry<'_> {
    pub fn candidate(&self) -> bool {
        self.method == "GET"
            && self.status == 200
            && self.access == "unknown"
            && !self.body
            && self.format == "json"
            && self.content["text"].is_string()
    }
    pub fn json(&self) -> Result<Value> {
        if !self.candidate() {
            return Err("expected an uncredentialed GET 200 with JSON content");
        }
        let text = self.content["text"].as_str().ok_or("missing response")?;
        let bytes = match self.content.get("encoding") {
            None => text.as_bytes().to_vec(),
            Some(v) if v == "base64" => STANDARD
                .decode(text)
                .map_err(|_| "invalid base64 response")?,
            _ => return Err("unsupported HAR encoding"),
        };
        serde_json::from_slice(&bytes).map_err(|_| "invalid JSON response")
    }
}

pub fn rows<'a>(value: &'a Value, pointer: &str) -> Result<&'a [Value]> {
    match value.pointer(pointer) {
        Some(Value::Array(items)) if items.iter().all(Value::is_object) => Ok(items),
        Some(row @ Value::Object(_)) => Ok(std::slice::from_ref(row)),
        _ => Err("expected an object or object array at the reviewed pointer"),
    }
}
