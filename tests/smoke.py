"""Build and exercise the actual generated project; no accounts or keyrings."""
import argparse
import json
import os
from pathlib import Path
import subprocess
import tempfile

parser = argparse.ArgumentParser()
parser.add_argument('--offline', action='store_true')
args = parser.parse_args()
root = Path(__file__).resolve().parents[1]
flags = ['--offline'] if args.offline else []
subprocess.run(['cargo', 'build', '--locked', *flags], cwd=root, check=True)
# cargo metadata respects any configured CARGO_TARGET_DIR.
metadata = json.loads(subprocess.check_output(
    ['cargo', 'metadata', '--format-version', '1', '--no-deps'], cwd=root))
binary = Path(metadata['target_directory']) / 'debug' / 'cli-anything'
with tempfile.TemporaryDirectory(prefix='cli-anything-smoke-') as temporary:
    project = Path(temporary) / 'generated project'
    subprocess.run([str(binary), 'init', 'my-service', '--path', str(project), *flags], check=True)
    env = dict(os.environ)
    env['CARGO_TARGET_DIR'] = str(root / 'target' / 'generated-smoke')
    # Compile a standalone selected model and verify its serialized shape.
    fixture = Path(temporary) / "nested.json"
    fixture.write_text(json.dumps({"rows": [
        {"item": {"id": 2, "labels": ["sample-value"], "token": "never-copy"},
         "copy": {"id": 5}, "opaque": "ignored"}
    ]}))
    model = subprocess.check_output(
        [binary, "json-model", fixture, "--pointer", "/rows",
         "--fields", "/item/id,/item/labels,/copy/id"], text=True)
    assert all(word not in model for word in ("sample-value", "never-copy", "opaque", "token"))
    tests = project / "crates/my-service-api/tests"
    tests.mkdir(exist_ok=True)
    (tests / "nested.rs").write_text(model + r"""
#[test]
fn selected_fields_round_trip() {
    let input = serde_json::json!({
        "item": {"id": 1, "labels": ["demo"], "secret": "discard"},
        "copy": {"id": 7, "owner": "discard"}
    });
    let row: Record = serde_json::from_value(input).unwrap();
    assert_eq!(
        serde_json::to_value(row).unwrap(),
        serde_json::json!({"item":{"id":1,"labels":["demo"]},"copy":{"id":7}})
    );
}
""")
    for command in [
        ['cargo', 'fmt', '--all', '--', '--check'],
        ['cargo', 'test', '--workspace', '--locked', *flags],
        ['cargo', 'clippy', '--workspace', '--all-targets', '--locked', *flags, '--', '-D', 'warnings'],
        ['cargo', 'build', '--workspace', '--locked', *flags],
    ]:
        subprocess.run(command, cwd=project, env=env, check=True)
    generated = Path(env['CARGO_TARGET_DIR']) / 'debug' / 'my-service-cli'
    result = subprocess.run([str(generated), 'info', '--json'], capture_output=True, text=True, check=True)
    data = json.loads(result.stdout)
    assert data == {'schema_version': 1, 'kind': 'info', 'data': {
        'version': '0.1.0', 'api_origin': 'https://api.example.invalid', 'service_operations': 0}}
    assert not result.stderr
    # No keyring access: credential entry must fail before invoking secret-tool.
    result = subprocess.run([str(generated), 'credentials', 'set'], input='synthetic-secret\n', capture_output=True, text=True)
    assert result.returncode != 0
    assert 'interactive terminal' in result.stderr
    assert 'synthetic-secret' not in result.stdout + result.stderr
    print('Generated workspace: tests, formatting, Clippy, JSON, and credential guard passed.')

    # Prove the HAR mode generates an independent, offline, type-checked reader.
    import base64
    har = Path(temporary) / "input.har"
    plan = Path(temporary) / "plan.json"
    project = Path(temporary) / "offline reader"
    rows = [{"id": 1, "name": "recorded-value", "token": "secret-value"},
            {"id": 2, "name": None}]
    content = {"mimeType": "application/json", "encoding": "base64",
               "text": base64.b64encode(json.dumps({"items": rows}).encode()).decode()}
    record = {"request": {"method": "GET", "url": "https://service.invalid/items?q=secret-query"},
              "response": {"status": 200, "content": content}}
    def save():
        har.write_text(json.dumps({"log": {"entries": [record]}}))
    save()
    plan.write_text(json.dumps({"origin": "https://service.invalid", "operations": {
        "items": {"path": "/items", "access": "public", "pointer": "/items", "fields": ["id", "name"]},
        "restricted": {"path": "/restricted-sentinel", "access": "subscription"}}}))
    subprocess.run([binary, "har", "generate", "example", har, "--plan", plan, "--path", project, *flags], check=True)
    for file in project.rglob("*"):
        if file.is_file():
            data = file.read_bytes()
            assert all(s.encode() not in data for s in ("recorded-value", "secret-value", "secret-query", content["text"], "/restricted-sentinel"))
    for command in [
        ["cargo", "fmt", "--all", "--", "--check"],
        ["cargo", "test", "--workspace", "--locked", *flags],
        ["cargo", "clippy", "--workspace", "--all-targets", "--locked", *flags, "--", "-D", "warnings"],
        ["cargo", "build", "--workspace", "--locked", *flags],
    ]:
        subprocess.run(command, cwd=project, env=env, check=True)
    reader = Path(env["CARGO_TARGET_DIR"]) / "debug/example-cli"
    cmd = [reader, "items", "--har", har, "--json"]
    result = json.loads(subprocess.check_output(cmd))
    assert result["data"] == [{"id": 1, "name": "recorded-value"}, {"id": 2, "name": None}]
    assert json.loads(subprocess.check_output([*cmd, "--check"]))["data"]["rows"] == 2
    record["request"]["cookies"] = [{"name": "session", "value": "secret-value"}]
    save()
    blocked = subprocess.run(cmd, capture_output=True)
    assert blocked.returncode == 4 and not blocked.stdout and b"secret-value" not in blocked.stderr
    print("Standalone HAR reader, synthetic tests, redaction and access gate passed.")

    # A single synthetic response should serve all commands without a keyring.
    example = root / 'examples' / 'endpoint'
    fixture = example / 'response.json'
    plan = example / 'plan.json'
    project = Path(temporary) / "shared endpoint"
    subprocess.run([binary, 'endpoint', 'summary', '--path', project, '--fixture', fixture,
                    '--plan', plan, *flags], check=True)
    for source in project.rglob('*'):
        if source.is_file():
            content = source.read_bytes()
            assert b'synthetic-never-export' not in content and b'synthetic-example' not in content
    for command in [
        ['cargo', 'fmt', '--all', '--', '--check'],
        ['cargo', 'test', '--workspace', '--locked', *flags],
        ['cargo', 'clippy', '--workspace', '--all-targets', '--locked', *flags, '--', '-D', 'warnings'],
        ['cargo', 'build', '--workspace', '--locked', *flags],
    ]:
        subprocess.run(command, cwd=project, env=env, check=True)
    client = Path(env['CARGO_TARGET_DIR']) / 'debug/summary-cli'
    for command in json.loads(plan.read_text())['commands']:
        raw = subprocess.check_output([client, *command.split(), '--input', fixture, '--json'])
        assert b'unselected' not in raw and b'synthetic-never-export' not in raw
        envelope = json.loads(raw)
        assert envelope['kind'] == command and envelope['schema_version'] == 1
        if command == "queue list":
            assert envelope['data'][0] == {'id': 5, 'item': {'name': 'First', 'tags': ['small']}}
        if command == "profile":
            assert envelope['data'] == {'name': 'synthetic-example', 'level': 3}
    assert subprocess.check_output([client, 'stats', '--input', fixture]) == b'completed=10  score=40\n'
    broken = Path(temporary) / 'changed.json'
    broken.write_text('{"user":{"score":"private-value"}}')
    failure = subprocess.run([client, 'stats', '--input', broken], capture_output=True)
    assert failure.returncode == 1 and not failure.stdout and b'private-value' not in failure.stderr
    print("Shared endpoint: standalone client, projections, mock auth and drift checks passed.")
    broken.write_text('{"user":[10,40]}')
    assert subprocess.run([client, 'stats', '--input', broken], capture_output=True).returncode == 1
    for mode in ("none", "bearer"):
        # Reuse the target directory for both versions of the generated contract.
        spec = json.loads(plan.read_text())
        spec["auth"] = {"type": mode}
        variant = Path(temporary) / mode
        contract = Path(temporary) / f"{mode}.json"
        contract.write_text(json.dumps(spec))
        subprocess.run([binary, "endpoint", "summary", "--path", variant, "--fixture",
                        fixture, "--plan", contract, *flags], check=True)
        subprocess.run(["cargo", "test", "-p", "summary-api", "--locked", *flags,
                        "endpoint_tests"], cwd=variant, env=env, check=True)
