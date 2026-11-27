# Agent guidance

This is a Rust project generator. Generated code must build independently;
never add a runtime dependency on cli-anything to a generated client.

Run cargo test, formatting, Clippy, and tests/smoke.py after template changes.
Tests use synthetic credentials and loopback mocks. Do not read real keyrings
or contact service APIs when testing templates. Never embed account data or
session captures in templates. Keep generated docs honest about verification.

Use feature branches and merge with --no-ff. Never publish without permission.
