# Offline HAR inspection and CLI generation

Use a sanitized HAR from authorized use. Work outside Git. Remove secrets from URLs, request data, headers, cookies and response bodies before processing. Even a browser's sanitized export may contain private data. Do not collect traffic that the provider prohibits. Neither the generator nor the generated reader sends requests to the observed origins.

## Inspect

```sh
cli-anything har inspect /private/example.har --origin https://service.example
```

The version 1 JSON report preserves zero-based HAR entry indexes for the exact HTTPS origin. It shows an allowlisted method, HTTP status, content category, presence of a query, access signal and JSON candidacy. Match indexes against the local archive. No raw untrusted paths, headers, field names, payloads or query values appear. Unparseable request URLs are skipped. The input size limit is 32 MiB. JSON response bodies may be plain text or standard base64.

A 401 signals authentication, 402 signals payment and 403 reports denial with no assumption about the cause. Recognized credentials in the URL, query names, cookies or headers disqualify an entry. Absence of evidence remains unknown. Neither a successful status nor a missing cookie proves public access. Redaction can remove evidence and custom auth can evade name heuristics.

## Review

Supply an explicit local plan. Only use operation names, origins, paths, pointers and field names safe to publish. The generator embeds this reviewed metadata for eligible operations. Keep personal identifiers and signed paths out of the plan.

```json
{
  "origin": "https://service.example",
  "operations": {
    "items": {
      "path": "/catalog",
      "access": "public",
      "pointer": "/items",
      "fields": ["id", "name"]
    },
    "account": {"path": "/account", "access": "authenticated"},
    "export": {"path": "/export", "access": "subscription"},
    "settings": {"path": "/settings", "access": "privileged"},
    "other": {"path": "/other", "access": "unknown"}
  }
}
```

Pass `--plan review.json` to inspect to attach your labels to matching GETs. A label is a human assertion. Only public operations with fields become commands. Omit fields for inventory-only entries. Conflicting classifications on the same path are rejected. Use up to 64 operations, lowercase kebab-case names and up to 64 direct scalar fields per operation. Paths and optional JSON pointers use simple slash-separated ASCII segments. The default pointer selects the response root. Each selection must be one object or an array of objects. Exclude anything that needs query-specific access rules. Matching uses the normalized path across **all query variants** in capture order. It never follows pagination links.

## Generate and validate

```sh
cli-anything har generate inventory /private/example.har --plan review.json --path ./inventory --offline
cd inventory
cargo test --workspace --locked --offline
cargo run --locked --offline -- items --har /private/example.har --json
cargo run --locked --offline -- items --har /private/later.har --check --json
```

Use a new destination, stable Rust with rustfmt and Cargo. Offline resolution requires cached crate dependencies. Generation uses the same staged installation as init. No captured sample values become source fixtures. Inspect docs/har.json for types, selected paths and access assertions. Tests use synthetic values. Generated projects have no dependency on cli-anything.

Only matching GET 200 responses with JSON MIME, no request body and no detected credential markers are eligible. One ineligible matching GET stops that operation. Missing fields, incompatible scalar types, mixed containers, empty training sets and null-only fields fail inference. Observed null plus a concrete type becomes Option. Additional fields are ignored. Recheck each operation against later archives with `--check` to suppress row values. Missing or incompatible fields fail before any rows print. Empty arrays can pass a later check with zero rows. Semantic changes, additive fields, and changes outside the selected projection are not detected.

Output is human-readable or a versioned JSON envelope. Check mode reports a row count. Data mode prints **actual selected values**. An allowlisted string could still contain a secret. Review data before sharing. Generated CLI exit codes include 2 for usage, 4 for incompatible inputs and 6 for JSON write errors. These readers have no login, live endpoint, mutation, or HTML parser.

## Generate a model for an existing client

For a reviewed public JSON fixture, emit an independent Rust record to stdout.

```sh
cli-anything json-model public.json --pointer /items --fields id,name,inStock
```

The optional `--pointer` selects a single object or an array of objects.
Select a top-level field by name. Use slash-prefixed paths relative to
each row to select individual fields inside nested objects. For example,
save this synthetic inventory response as `sample.json`.

```json
{"items":[
  {"product":{"id":10,"tags":["blue"]},"unit":{"id":51,"serial":1},"new":true},
  {"product":{"id":10,"tags":[]},"unit":{"id":52,"serial":2},"new":false}
]}
```

```sh
cli-anything json-model sample.json --pointer /items \
  --fields /product/id,/product/tags,/unit/id,/unit/serial,new
```

The generated `Record` contains distinct `RecordProduct` and `RecordUnit`
types, keeping the two IDs separate. Unselected siblings are ignored.
Lists of scalar values become `Vec<T>`. If one list is empty, another
row must supply a concrete element type. Null elements produce
`Vec<Option<T>>`. Nullable fields and objects become `Option<T>`, which
also accepts missing fields at deserialization time.

- Select 1–64 leaves, each at most 12 levels deep. Path components accept
  ASCII letters, digits, underscores, hyphens and dots, up to 80 bytes.
  Sensitive names are rejected at every level, including the root pointer.
- Every non-null object in the sample must contain all selected children.
  Overlapping selectors, inconsistent types, all-null fields and Rust name
  collisions fail generation. For arrays of objects, use `--pointer` to
  select the rows first. Nested object arrays and wildcards are unsupported.
- Generated names use snake case and a `value_` prefix. The standalone
  model requires Serde with derive support. The generator writes no sample
  values into source. The caller owns envelope validation and domain checks.

This feature applies to `json-model` only. The HAR generator retains its
public GET and scalar-field restrictions.

Use only sanitized fixtures with reviewed field names. This command reads a local JSON document. It cannot verify the source's authentication, visibility or terms. It does not read network archives or authorize provider access.
