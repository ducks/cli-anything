# Multiple commands from one JSON endpoint

Use `cli-anything endpoint` when you have reviewed a read-only GET route and know which response fields each command should return. The generator reads a local plan and synthetic response. You supply the authorization requirements. Generation does not contact the service or infer permission from a successful response.

## Try the offline example

From the CLI Anything checkout, use an unused destination with an existing parent. The example uses a reserved domain and synthetic values. Omit Cargo's and the generator's `--offline` flags if dependencies are not cached.

```sh
cargo run --locked --offline -- endpoint summary \
  --plan examples/endpoint/plan.json \
  --fixture examples/endpoint/response.json \
  --path ./summary-cli --offline
cargo run --locked --offline --manifest-path summary-cli/Cargo.toml -p summary-cli -- \
  queue list --input examples/endpoint/response.json --json
```

The [sample plan](../examples/endpoint/plan.json) maps seven commands to one route. Try `profile`, `stats`, `quota status`, `queue status`, `queue list`, `period` and `events` with the same local input. For example, `stats` in compact mode prints `completed=10  score=40`.

## Write a plan

- `origin` is a canonical HTTPS origin without a trailing slash. `path` is a fixed absolute path with simple named segments. Query strings, fragments and caller-supplied URLs are excluded. Set `method` to `GET`.
- Choose `auth` explicitly. The accepted shapes are `{"type":"none"}`, `{"type":"bearer"}` and `{"type":"cookie","name":"example_session"}`. Supply the cookie name only. The plan is published with the generated source, so never include credentials or private identifiers.
- `commands` maps 1–64 names to views. Each name contains one or two lowercase kebab-case words. A group cannot also be a leaf. The names `help`, `credentials` and `info` are reserved.
- Each view selects an object or array of objects with an optional `pointer`, defaulting to the root. Set `fields` to an explicit allowlist. See the [model selection rules](har.md#generate-a-model-for-an-existing-client) for nested paths and scalar lists. A concrete fixture establishes each view's shape. The generated client rejects missing selected fields, including nullable fields, and incompatible types. Extra siblings are ignored.
- Human output uses `"format":"fields"` by default. Choose `"format":"compact"` for one line per row. The global `--json` flag always emits an envelope with `schema_version`, `kind` (the full command name) and `data`.

The CLI projects only the selected view. An unrelated field changing in a different view does not break that command. The generated API also lets a Rust caller project several entries from `VIEWS` using one `Response` returned by `Client::read`. Each separate live CLI invocation issues a fresh request. There is no shared response cache.

## Check before live use

Review the fixed service origin, GET semantics, applicable provider policy, field sensitivity and output before using credentials. A field allowlist cannot guarantee the selected values are safe to publish. Only use local inputs you are authorized to read. Never commit account responses.

Run `cargo test --workspace --locked` in the generated directory. Generated transport checks use synthetic credentials and loopback mocks. Use `--input FILE` for local response checks without network or keyring access. The generator's `--offline` flag controls Cargo dependency resolution only.

For authenticated plans, the generated CLI offers `credentials set` with hidden terminal input and `credentials clear`. Linux Secret Service stores the raw value scoped to the project, origin, path and auth specification. No session capture, login, refresh or write operations are generated. Live commands use a 30-second timeout, a 1 MiB response limit, no redirects and no automatic retries. Respect provider rate limits. The client stops on HTTP 429. Runtime failures return 1 and usage errors return 2.

## OpenAPI documents

Each generated endpoint project includes `docs/openapi.json`. To document
an existing client, emit the same OpenAPI 3.1 JSON independently.

```sh
cli-anything openapi --plan examples/endpoint/plan.json \
  --fixture examples/endpoint/response.json > openapi.json
```

Repeat both options in corresponding order for distinct GET paths on one
origin. Only the standalone documentation command accepts a top-level
`"fixed_query": {"limit": 25}` in a plan. These reviewed public constants
are published as required query parameters with a single permitted value.
Do not include secrets, user identifiers or signed URLs in plans.

Use an OpenAPI 3.1 viewer locally. Each operation lists the associated
commands, declared security and selected JSON shapes under the successful
response. Multiple views are combined with allOf. Required fields reflect
the client projection. Nullability comes from synthetic samples. Fixture
values and unselected fields are omitted. Review inferred types and
coverage before distributing. Error schemas, write operations and
provider guarantees are outside this partial contract.
