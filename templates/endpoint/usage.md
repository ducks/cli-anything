Use `info` for local metadata and `--help` for commands. Start with a command followed by `--input FILE --json` to project a reviewed local response. This skips the network and keyring. Review selected values before sharing. The JSON envelope contains `schema_version`, `kind` and `data`.

Each live command makes one GET to the fixed route. Timeout is 30 seconds and the body limit is 1 MiB. No automatic retries, redirects, credential renewal or response caching. Respect provider permissions and rate limits. HTTP 429 stops the request.

When the plan requires authentication, use `credentials set` at an interactive terminal to store the raw credential in Linux Secret Service via `secret-tool`. Validate the origin and route before using real credentials. `credentials clear` removes the local credential. Neither command contacts the provider. Exit codes are 0 for success, 1 for runtime errors and 2 for usage errors.

Run `cargo test --workspace --locked` for synthetic loopback checks. This project is independent of CLI Anything.
