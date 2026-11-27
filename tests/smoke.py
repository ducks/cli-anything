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
