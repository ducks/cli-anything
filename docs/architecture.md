# Architecture and decisions

The generator embeds a finite list of text templates. Validated project names
replace exactly two tokens: __PROJECT__ for package names and __CRATE__ for
Rust imports. No template code, shell commands, or external plugins execute.
Cargo runs directly with structured arguments to produce a genuine lockfile.
A sibling temporary directory contains preparation. Only after resolution
succeeds does generation claim the destination using create_dir. Existing
paths are never overwritten. Ordinary failures clean up; crashes during final
installation can leave partial output and require manual inspection.

The output is ordinary source code owned by the generated project. There is
no shared runtime framework or automatic upgrade mechanism. Transport helpers
are internal to its API crate; typed service methods are added there. CLI
output and credential persistence stay in the CLI crate.

## References inspected

- mint-cli: separation of API and CLI, explicit refresh/session rotation,
  diagnostic redaction, and reconciliation before retrying financial actions.
- bandcamp-cli: whitelisted JSON, Linux Secret Service storage, public requests
  without credentials, bounded pagination, and conservative download handling.
- mailgun-cli (Nushell): region-scoped endpoints, structured output, hidden key
  entry, and preserving locally generated credentials after ambiguous creates.
- namecom-cli (Nushell): composable structured results, explicit production vs
  sandbox selection, and inspecting DNS targets before mutations.

These are design references, not inputs read by the generator at runtime.
No credentials or service-specific source files are copied during generation.
The existing four projects remain independent and unmodified.

## Decision log

- 2026-11-26: begin with Rust scaffolding, not a universal service adapter.
  Nushell clients inform behavior without forcing them into a Rust framework.
- 2026-11-26: keyring-only default. Existing Nushell clients' private plaintext
  credential files are not carried into the template. Add XDG paths only if
  a client needs nonsecret configuration or explicit recovery state.
- 2026-11-26: include working local commands, no fictitious provider operations.
  Credential storage makes no claim of validation, login, or session renewal.
- 2026-11-26: leave mutations to concrete service workflows. Require exact
  target/quote confirmation and reconciliation appropriate to their effects;
  a generic yes/no wrapper cannot establish transaction safety.
- 2026-11-26: embed source templates and pinned Nix inputs, resolve Cargo.lock
  per project. Dependency version ranges are resolved at generation time;
  two runs can produce different locks. Commit the generated lock for repeatable
  subsequent builds. --offline still requires a populated local Cargo cache.
