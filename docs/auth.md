# Offline authentication discovery

Start with sanitized HAR files from authorized use. Keep them outside Git.
Remove credentials, private identifiers and personal data from all fields,
including URLs, bodies and headers. If permitted, retain placeholders such
as `Bearer REDACTED` and synthetic cookie values. Removing headers entirely
can erase evidence. Each input is limited to 32 MiB.

```sh
cli-anything auth inspect signed-in.har --origin https://service.invalid
cli-anything auth report signed-in.har --origin https://service.invalid
cli-anything auth diff anonymous.har signed-in.har --origin https://service.invalid
```

The commands do no network or keyring I/O. They return deterministic JSON
with schema version 1. A successful analysis exits 0 even for empty matches
or unknown access. Input errors exit 1 and CLI usage errors exit 2.

## Reading the evidence

- `inspect` lists zero-based HAR indexes, methods, statuses, content categories,
  query and body flags and redacted signals. A cookie, bearer scheme, CSRF
  header, challenge or Set-Cookie can appear for many reasons.
- `report` groups observations by method and URL path for the exact HTTPS
  origin. Use indexes to look up the route locally. Captured paths, query
  values, header and cookie names, bodies and credentials stay out of output.
  Invalid URLs are skipped. A consistent 401 indicates a challenge. A 402
  indicates a payment signal and 403 indicates denial. Neither proves a role
  or subscription requirement.
- `diff` trusts the order you specify. Compare the same activity under similar
  conditions. Each group has separate indexes, status counts and signals for
  both files. A consistent anonymous 401 without detected request credentials
  followed by signed-in 2xx responses yields `authentication-likely` with
  `inferred` confidence. The specific credential required remains unverified.
  A missing side, query, request body or unrecognized method prevents that
  inference. Success alone never establishes public access. Look at status
  counts for redirects and conflicting observations.

The tool cannot verify the capture labels, rule out custom credentials,
discover OAuth flows or infer session expiration and refresh behavior.
Redaction and unrelated changes between recordings can affect results.

## Check a reviewed contract

Use an existing [endpoint plan](endpoint.md) or a minimal JSON file.

```json
{
  "origin": "https://service.invalid",
  "method": "GET",
  "path": "/v1/summary",
  "auth": {"type": "cookie", "name": "example_session"}
}
```

```sh
cli-anything auth validate examples/endpoint/plan.json
cli-anything auth diff anonymous.har signed-in.har --plan examples/endpoint/plan.json
```

Use either `--plan` or `--origin`. A plan restricts analysis to its method,
origin and path. `declared_auth` comes from the plan. A matching structured
HAR request cookie adds `reviewed-cookie-present`. A raw Cookie header alone
only indicates cookie use. Missing signals remain inconclusive.

Validation checks the fixed GET contract and, when supplied, command
structure. Use `{"type":"none"}`, `{"type":"bearer"}` or the cookie form
above. Never include values. Validation does not check response fields,
credentials, authorization or provider policy. Add reviewed commands and
a synthetic response for endpoint generation.
