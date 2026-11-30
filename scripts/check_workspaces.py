#!/usr/bin/env python3
"""Check the Rust package inventory against the workspaces exercised in CI."""
import json
from pathlib import Path
import subprocess
import tomllib

ROOT = Path(__file__).resolve().parents[1]
COVERAGE = {
    'Cargo.toml': 'Locked tests, formatting and Clippy on Ubuntu, tests also run on Windows',
    'apps/companion/src-tauri/Cargo.toml': 'Native Windows tests plus Windows and Android builds',
    'plugins/companion-keystore/Cargo.toml': 'Android build through the native app lock and Android upgrade test',
    'plugins/companion-voice/Cargo.toml': 'Android build through the native app lock and voice browser regression',
}


def metadata(path):
    return json.loads(subprocess.check_output(
        ['cargo', 'metadata', '--no-deps', '--locked', '--format-version', '1', '--manifest-path', path],
        cwd=ROOT, text=True
    ))


def main():
    covered = set()
    for path, description in COVERAGE.items():
        info = metadata(path)
        members = [pkg for pkg in info['packages'] if pkg['id'] in info['workspace_members']]
        assert members, path
        print(description)
        for member in sorted(members, key=lambda pkg: pkg['name']):
            manifest = Path(member['manifest_path']).relative_to(ROOT).as_posix()
            print(f"  {member['name']} {member['version']}  {manifest}")
            covered.add(manifest)
    manifests = subprocess.check_output(['git', 'ls-files', '*Cargo.toml'], cwd=ROOT, text=True).splitlines()
    expected = {path for path in manifests if 'package' in tomllib.loads((ROOT / path).read_text())}
    assert not expected - covered, f'Rust packages missing an explicit test/build entry: {sorted(expected - covered)}'


if __name__ == '__main__':
    main()
