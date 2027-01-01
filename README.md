# cli-anything

Generate independent CLI projects from the patterns used in mint-cli,
bandcamp-cli, mailgun-cli, and namecom-cli. The first template is a Rust
workspace with an API library and a separate CLI. Generated projects have no
runtime dependency on this tool.

## One endpoint, multiple commands

Generated endpoint clients include `docs/openapi.json` (OpenAPI 3.1).
Use [endpoint generation](docs/endpoint.md) to generate a standalone client
from a reviewed GET route, an explicit authentication mode and a synthetic
response. The [example plan](examples/endpoint/plan.json) defines seven
commands, including nested subcommands, with separate field selections.
Try the generated client with `--input FILE` to skip network and keyring access.

```sh
cli-anything endpoint summary --plan examples/endpoint/plan.json \
  --fixture examples/endpoint/response.json --path ./summary-cli
```

## Offline sitemap discovery

Use [sitemap discovery](docs/sitemap.md) to inspect a local URL inventory,
infer route families, extract named fields and compare snapshots as JSON.

```sh
cli-anything sitemap inspect sitemap.xml
cli-anything sitemap routes sitemap.xml
cli-anything sitemap diff yesterday.xml today.xml
```

## Offline authentication discovery

[Compare sanitized captures](docs/auth.md) to review access signals before
choosing an authentication mode for endpoint generation.

```sh
cli-anything auth diff anonymous.har signed-in.har --origin https://service.invalid
cli-anything auth validate examples/endpoint/plan.json
```

## Offline HAR workflow

Use [HAR inspection and generation](docs/har.md) for authorized, sanitized
captures. `har inspect` prints a redacted inventory. `har generate` infers
typed Rust projections for reviewed public JSON fields, plus regression tests
and an offline CLI. Neither command replays requests. The generated reader's
`--check` mode detects incompatible data in newer captures.

For existing clients, [`json-model`](docs/har.md#generate-a-model-for-an-existing-client)
generates standalone Serde records from reviewed JSON. Select nested fields
and scalar lists while preserving the structure of the wire data.

```sh
cli-anything json-model sample.json --pointer /items --fields /product/id,/unit/id,/product/tags
```

## Use

```sh
cargo run -- init acme --path ~/dev/acme-cli
# Use only cached Cargo dependencies:
cargo run -- init my-service --path ~/dev/my-service-cli --offline
```

Supply a lowercase kebab-case stem, without `-cli` or `-api`. The destination
must not exist and its parent must exist. Generation refuses existing paths,
including empty directories and symlinks. Templates are embedded in the binary.
Cargo must be installed: generation resolves a real Cargo.lock before installing
the result. Normal resolution may contact Cargo registries; `--offline` forbids
that. Neither mode contacts a service API. Resolution failures remove staging
files and leave the destination absent. Installation claims a new directory;
it is not an atomic publication of the whole tree, and a crash during the final
move can leave a partial project. No existing project is edited.

Install with `cargo install --path . --locked` or `nix build`; use
`nix run . -- init acme` directly. Nix wraps the generator with Cargo and rustc on PATH.
An installed stable Rust toolchain is recommended for generated projects.
The flake supports Linux x86_64 and aarch64; tests run on the host architecture.

## Default init project

- API library: Rustls HTTPS transport, fixed origin, no redirects, bounded
  bodies, sanitized errors, secret wrappers, and typed-response mock tests.
- CLI: Clap commands, versioned JSON, terminal-safe text helper, and local
  Linux Secret Service storage using hidden input and secret-tool stdin.
- Cargo.lock, MIT license, pinned Nix flake, development shell, build/test/lint
  checks, endpoint inventory, architectural decisions, and agent guidance.

Only `info [--json]` and `credentials set|clear` are initially exposed. These
are local operations. Storing a credential is explicitly **not** a successful
login. There is no invented account endpoint, sample network command, browser
automation, service discovery, purchase workflow, or universal auth adapter.
The API origin is reserved `https://api.example.invalid`; replace it in code
only after verifying the actual service. No runtime URL override is generated.

Keyring operations require libsecret's secret-tool and an unlocked Secret
Service backend. There is no plaintext fallback, config file, daemon, polling,
or telemetry. Generated projects currently have one credential profile. Before
adding multiple regions, environments, or accounts, scope stored credentials
accordingly. Service-specific authentication stays in each project's API crate.

## Development

```sh
cargo test --locked
cargo fmt --all -- --check
cargo clippy --all-targets --locked -- -D warnings
python3 tests/smoke.py --offline
nix flake check
```

The smoke test exercises offline HAR generation and generates a hyphenated project, builds and tests its actual
output, checks JSON, and verifies noninteractive credential entry cannot run.
It uses synthetic loopback HTTP only and never accesses your keyring. It needs
Rust tooling and the generated template's dependencies cached for offline mode.
Nix checks test the generator and lint it; the generated-project smoke test is
separate because it resolves an independent workspace's dependencies.

See [design and reference findings](docs/architecture.md). Nushell generation,
live service discovery, and migrations of existing projects are intentionally
outside this first version. Original code and templates are MIT licensed.
