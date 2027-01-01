//! Bounded offline inventories. Only direct sitemap locations are considered.
use crate::capture::Result;
use roxmltree::{Document, ParsingOptions};
use serde_json::{Value, json};
use std::{
    collections::{BTreeMap, BTreeSet},
    fs::File,
    io::Read,
    path::Path,
};
use url::Url;

const LIMIT: u64 = 52_428_800;
const MAX_ENTRIES: usize = 50_000;
const NS: &str = "http://www.sitemaps.org/schemas/sitemap/0.9";

pub struct Inventory {
    kind: &'static str,
    entries: usize,
    redacted: usize,
    urls: BTreeSet<String>,
}

impl Inventory {
    pub fn read(path: &Path) -> Result<Self> {
        let mut bytes = Vec::new();
        File::open(path)
            .and_then(|f| f.take(LIMIT + 1).read_to_end(&mut bytes))
            .map_err(|_| "cannot read sitemap")?;
        if bytes.len() as u64 > LIMIT {
            return Err("sitemap exceeds 50 MiB");
        }
        let text = std::str::from_utf8(&bytes)
            .map_err(|_| "expected UTF-8 sitemap")?
            .trim_start_matches('\u{feff}')
            .trim();
        let mut inv = Self {
            kind: "urlset",
            entries: 0,
            redacted: 0,
            urls: BTreeSet::new(),
        };
        if text.starts_with('[') {
            let items: Vec<String> =
                serde_json::from_str(text).map_err(|_| "expected a JSON array of URLs")?;
            for url in items {
                inv.add(&url)?
            }
            return Ok(inv);
        }
        let doc = Document::parse_with_options(
            text,
            ParsingOptions {
                allow_dtd: false,
                nodes_limit: 1_000_000,
                ..Default::default()
            },
        )
        .map_err(|_| "invalid or unsupported sitemap XML")?;
        let root = doc.root_element();
        let ns = root.tag_name().namespace();
        if ns.is_some_and(|n| n != NS) {
            return Err("unknown sitemap namespace");
        }
        let child = match root.tag_name().name() {
            "urlset" => "url",
            "sitemapindex" => {
                inv.kind = "sitemapindex";
                "sitemap"
            }
            _ => return Err("expected urlset or sitemapindex"),
        };
        for entry in root
            .children()
            .filter(|n| n.is_element() && n.tag_name().namespace() == ns)
        {
            if entry.tag_name().name() != child {
                return Err("unexpected sitemap entry");
            }
            let mut locs = entry.children().filter(|n| {
                n.is_element() && n.tag_name().namespace() == ns && n.tag_name().name() == "loc"
            });
            let loc = locs.next().ok_or("missing sitemap location")?;
            if locs.next().is_some() || loc.children().any(|n| n.is_element()) {
                return Err("invalid sitemap location");
            }
            let text: String = loc
                .children()
                .filter(|n| n.is_text())
                .filter_map(|n| n.text())
                .collect();
            inv.add(text.trim())?;
        }
        if inv.entries == 0 && root.children().any(|n| n.is_element()) {
            return Err("no recognized sitemap entries");
        }
        Ok(inv)
    }

    fn add(&mut self, text: &str) -> Result<()> {
        self.entries += 1;
        if self.entries > MAX_ENTRIES {
            return Err("sitemap exceeds 50000 entries");
        }
        let invalid = "expected absolute HTTP(S) locations without credentials";
        let authority = text
            .split_once("://")
            .and_then(|(_, rest)| rest.split(['/', '?', '#']).next())
            .ok_or(invalid)?;
        if authority.is_empty()
            || authority.contains('@')
            || text.len() > 8192
            || text.contains('\\')
            || text.chars().any(char::is_whitespace)
            || text.chars().any(char::is_control)
        {
            return Err(invalid);
        }
        let mut url = Url::parse(text).map_err(|_| invalid)?;
        if !matches!(url.scheme(), "https" | "http")
            || !url.has_host()
            || !url.username().is_empty()
            || url.password().is_some()
        {
            return Err(invalid);
        }
        if url.query().is_some() || url.fragment().is_some() {
            self.redacted += 1;
            url.set_query(None);
            url.set_fragment(None);
        }
        self.urls.insert(url.into());
        Ok(())
    }

    fn report(&self, mut data: Value) -> Value {
        data["schema_version"] = json!(1);
        data["kind"] = json!(self.kind);
        data["entries"] = json!(self.entries);
        data["unique_urls"] = json!(self.urls.len());
        data["collapsed"] = json!(self.entries - self.urls.len());
        data["redacted"] = json!(self.redacted);
        data
    }

    // Normalized HTTP(S) URLs always have an authority and an absolute path.
    fn paths(&self) -> impl Iterator<Item = (&str, &str)> {
        self.urls.iter().map(|s| {
            let (_, rest) = s.split_once("://").unwrap();
            s.split_at(s.len() - rest.len() + rest.find('/').unwrap())
        })
    }

    pub fn inspect(&self) -> Value {
        let mut origins = BTreeMap::new();
        let mut depths = BTreeMap::new();
        let mut prefixes = BTreeMap::new();
        for (origin, path) in self.paths() {
            *origins.entry(origin).or_insert(0usize) += 1;
            *depths
                .entry(path.split('/').filter(|s| !s.is_empty()).count())
                .or_insert(0usize) += 1;
            if let Some(first) = path[1..].split('/').next().filter(|s| locale(s)) {
                *prefixes.entry(first).or_insert(0usize) += 1;
            }
        }
        self.report(json!({"origins":origins,"depths":depths,"locale_candidates":prefixes}))
    }

    pub fn diff(&self, new: &Self) -> Result<Value> {
        if self.kind != new.kind {
            return Err("cannot compare a sitemap index with a URL set");
        }
        let added: Vec<_> = new.urls.difference(&self.urls).collect();
        let removed: Vec<_> = self.urls.difference(&new.urls).collect();
        Ok(
            json!({"schema_version":1,"kind":self.kind,"before":self.urls.len(),"after":new.urls.len(),
            "before_redacted":self.redacted,"after_redacted":new.redacted,
            "added_count":added.len(),"removed_count":removed.len(),"added":added,"removed":removed}),
        )
    }

    pub fn routes(&self, pattern: Option<&str>) -> Result<Value> {
        if let Some(pattern) = pattern {
            let spec = Pattern::parse(pattern)?;
            let mut rows = Vec::new();
            for (origin, path) in self.paths() {
                if let Some(fields) = spec.extract(path) {
                    rows.push(json!({"url":format!("{origin}{path}"),"fields":fields}));
                }
            }
            return Ok(self.report(json!({"pattern":pattern,"matched":rows.len(),"rows":rows})));
        }
        let mut sites: BTreeMap<&str, Vec<&str>> = BTreeMap::new();
        for (origin, path) in self.paths() {
            sites.entry(origin).or_default().push(path)
        }
        let mut routes = Vec::new();
        for (origin, paths) in sites {
            infer(origin, &paths, &mut routes);
        }
        Ok(self.report(json!({"routes":routes})))
    }
}

fn locale(segment: &str) -> bool {
    let letters = |s: &str| s.len() == 2 && s.bytes().all(|c| c.is_ascii_alphabetic());
    segment.split_once('-').map_or_else(
        || letters(segment),
        |(lang, area)| letters(lang) && letters(area),
    )
}

fn split(path: &str) -> (&str, &str) {
    let rest = &path[1..];
    rest.split_at(rest.find('/').unwrap_or(rest.len()))
}

// Only collapse locale candidates when at least two prefixes share a suffix.
// Keep origin boundaries and variable-length identifiers intact.
fn infer(origin: &str, paths: &[&str], out: &mut Vec<Value>) {
    let mut locales = BTreeSet::new();
    let mut suffixes = BTreeMap::new();
    for path in paths {
        let (first, rest) = split(path);
        if locale(first)
            && !rest.is_empty()
            && let Some(prev) = suffixes.insert(rest, first)
        {
            locales.extend([prev, first]);
        }
    }
    let mut families: BTreeMap<String, Vec<&str>> = BTreeMap::new();
    for path in paths {
        let (first, rest) = split(path);
        let (prefix, tail) = if locales.contains(first) {
            if rest.is_empty() {
                ("/{locale}".to_owned(), "")
            } else {
                let (section, tail) = split(rest);
                (format!("/{{locale}}/{section}"), tail)
            }
        } else {
            (format!("/{first}"), rest)
        };
        families.entry(prefix).or_default().push(tail);
    }
    for (prefix, tails) in families {
        let mut counts = BTreeMap::new();
        for tail in &tails {
            *counts.entry(*tail).or_insert(0usize) += 1;
        }
        let mut add = |pattern: String,
                       count: usize,
                       unique: usize,
                       groups: BTreeMap<&str, usize>| {
            out.push(json!({"origin":origin,"pattern":pattern,"urls":count,"distinct_paths":unique,"groups":groups}));
        };
        if let Some(n) = counts.remove("") {
            add(prefix.clone(), n, 1, BTreeMap::new())
        }
        if counts.len() < 3 || counts.keys().any(|t| t.contains("//") || t.ends_with('/')) {
            for (tail, n) in counts {
                add(format!("{prefix}{tail}"), n, 1, BTreeMap::new())
            }
            continue;
        }
        let mut groups = BTreeMap::new();
        let mut nested = true;
        for tail in counts.keys() {
            let (group, rest) = split(tail);
            nested &= !rest.is_empty();
            *groups.entry(group).or_insert(0usize) += 1;
        }
        let pattern = if nested && groups.len() >= 2 && groups.values().all(|n| *n >= 2) {
            format!("{prefix}/{{group}}/{{path+}}")
        } else {
            groups.clear();
            if counts.keys().any(|tail| !split(tail).1.is_empty()) {
                format!("{prefix}/{{path+}}")
            } else {
                format!("{prefix}/{{item}}")
            }
        };
        add(pattern, counts.values().sum(), counts.len(), groups);
    }
}

enum Part<'a> {
    Literal(&'a str),
    Field(&'a str),
    Tail(&'a str),
}
struct Pattern<'a>(Vec<Part<'a>>);
impl<'a> Pattern<'a> {
    fn parse(input: &'a str) -> Result<Self> {
        let invalid =
            "expected /literal/{field}/{rest+} with unique names and a final optional rest capture";
        let mut seen = BTreeSet::new();
        let mut parts = Vec::new();
        let mut segments = input
            .strip_prefix('/')
            .ok_or(invalid)?
            .split('/')
            .peekable();
        while let Some(seg) = segments.next() {
            if parts.len() >= 32 {
                return Err(invalid);
            }
            let part = if let Some(key) = seg.strip_prefix('{').and_then(|s| s.strip_suffix('}')) {
                let name = key.strip_suffix('+').unwrap_or(key);
                if name.is_empty()
                    || name.len() > 64
                    || !name.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_')
                    || !seen.insert(name)
                {
                    return Err(invalid);
                }
                if key.ends_with('+') {
                    if segments.peek().is_some() {
                        return Err(invalid);
                    }
                    Part::Tail(name)
                } else {
                    Part::Field(name)
                }
            } else if seg.contains(['{', '}', '?', '#']) {
                return Err(invalid);
            } else {
                Part::Literal(seg)
            };
            parts.push(part);
        }
        Ok(Self(parts))
    }

    fn extract<'b>(&self, path: &'b str) -> Option<BTreeMap<&'a str, &'b str>> {
        let mut rest = path;
        let mut fields = BTreeMap::new();
        for part in &self.0 {
            if rest.is_empty() {
                return None;
            }
            let (segment, next) = split(rest);
            if segment.is_empty() && !matches!(part, Part::Literal("")) {
                return None;
            }
            match part {
                Part::Literal(text) if *text != segment => return None,
                Part::Literal(_) => {}
                Part::Field(key) => {
                    fields.insert(*key, segment);
                }
                Part::Tail(key) => {
                    fields.insert(*key, &rest[1..]);
                    return Some(fields);
                }
            }
            rest = next;
        }
        rest.is_empty().then_some(fields)
    }
}
