"""Publish only verified dual builds; never overwrite an existing version."""
import hashlib
import json
import os
from pathlib import Path
import subprocess
import sys
import time
import re
import urllib.request
sys.path.insert(0, 'scripts')
from version import check
from android_signing import EXPECTED_CERT

policy = check()
version = policy['version']
tag = 'v' + version
commit = os.environ.get('RELEASE_SOURCE_SHA') or subprocess.check_output(['git', 'rev-parse', 'HEAD'], text=True).strip()
assert re.fullmatch('[0-9a-f]{40}', commit)
subprocess.run(['git', 'merge-base', '--is-ancestor', commit, 'origin/main'], check=True)
repo = os.environ['GH_REPO']
stable = os.environ.get('RELEASE_STABLE') == 'true'


def api(endpoint, method='GET', data=None):
    command = ['gh', 'api', endpoint, '--method', method]
    if data is not None:
        command += ['--input', '-']
    result = subprocess.run(command, input=json.dumps(data) if data is not None else None,
                            capture_output=True, text=True, check=True)
    return json.loads(result.stdout) if result.stdout.strip() else None


# A network/permission error must not be mistaken for an unused version.
for endpoint in [f'repos/{repo}/git/ref/tags/{tag}', f'repos/{repo}/releases/tags/{tag}']:
    probe = subprocess.run(['gh', 'api', endpoint], capture_output=True, text=True)
    if probe.returncode == 0:
        raise SystemExit('Existing historical tag/release must never be overwritten')
    if 'HTTP 404' not in probe.stderr:
        raise SystemExit('Unable to confirm unused version; release blocked')
assets = sorted(Path('release-files').iterdir())
build = json.loads(Path('release-files/BUILD-RESULTS.json').read_text())
assert build['source_commit'] == commit and build['version'] == version
if build.get('distribution') == 'isolated-test':
    assert not stable, 'A formal release requires the original production Android identity'
    assert os.environ.get('ALLOW_ISOLATED_TEST_RELEASE') == 'true', 'Explicit standalone test prerelease authorization required'
    assert build['builds']['android']['application_id'] == 'io.local.deepseekcompanion.test'
    assert build['builds']['android']['upgrade_compatible'] is False
    assert build['builds']['android']['signature_verified']
    assert build['builds']['android']['signer_certificate_sha256'] != EXPECTED_CERT
else:
    android = build['builds']['android']
    assert android['application_id'] == 'io.local.deepseekcompanion'
    assert android['signature_verified'] and android['signer_certificate_sha256'] == EXPECTED_CERT
    assert android['upgrade_compatible'], 'An upgrade release requires the original signing identity'
if stable:
    upgrade = json.loads(Path('release-files/ANDROID-UPGRADE.json').read_text())
    assert upgrade['source_commit'] == commit and upgrade['apk_sha256'] == android['sha256']
    assert upgrade['signer_certificate_sha256'] == EXPECTED_CERT
    history = json.loads(Path('VERSION_HISTORY.json').read_text(encoding='utf-8'))['releases']
    prior = next((record['version'] for record in reversed(history)
                  if record.get('distribution') == 'upgrade'
                  and record['androidVersionCode'] < policy['androidVersionCode']), '0.0.1')
    assert upgrade['original_version'] == prior and upgrade['upgrade_installed'] and upgrade['webview_chat_visible']
    if tuple(map(int, version.split('.'))) >= (0, 1, 4):
        assert upgrade['saved_profile_chat_memory_diary_verified']
        windows = json.loads(Path('release-files/WINDOWS-UPGRADE.json').read_text(encoding='utf-8-sig'))
        assert windows['source_commit'] == commit and windows['windows_sha256'] == build['builds']['windows']['sha256']
        assert windows['prior_version'] == prior and windows['version'] == version
        assert windows['upgrade_installed'] and windows['launched_after_upgrade']
        assert windows['unicode_install_directory'] and windows['saved_profile_chat_memory_diary_verified']
notes = Path(f'docs/RELEASE_{version}.md')
titles = {
    '0.1.2': 'DeepSeek娘 v0.1.2 · 记忆与人格成长更新',
    '0.1.4': 'DeepSeek娘 v0.1.4 · 安全与系统稳定性专项更新',
    '0.1.5': 'DeepSeek娘 v0.1.5 · 现实时间与自主虚拟生活更新',
    '0.1.6': 'DeepSeek娘 v0.1.6 · 陪伴状态、媒体与扫码优化',
}
title = titles.get(version, f'DeepSeek娘 {tag}') if stable else f'{version}测试版'
# Keep the actual ID returned by our create operation for safe failed-draft cleanup.
draft = api(f'repos/{repo}/releases', 'POST', {'tag_name': tag, 'target_commitish': commit,
    'name': title, 'body': notes.read_text(encoding='utf-8'), 'draft': True, 'prerelease': not stable})
release_id = draft['id']
try:
    subprocess.run(['gh', 'release', 'upload', tag, *map(str, assets)], check=True)
    remote = api(f'repos/{repo}/releases/{release_id}')
    assert remote['draft'] and remote['prerelease'] == (not stable) and remote['target_commitish'] == commit
    assert {a['name'] for a in remote['assets']} == {p.name for p in assets}
    for entry in remote['assets']:
        local = Path('release-files') / entry['name']
        assert entry['size'] == local.stat().st_size
        if entry.get('digest'):
            assert entry['digest'] == 'sha256:' + hashlib.sha256(local.read_bytes()).hexdigest()
    subprocess.run(['gh', 'release', 'edit', tag, '--draft=false', '--prerelease=false' if stable else '--prerelease'], check=True)
except Exception:
    # Only our known unpublished draft can be removed. Never delete public history.
    current = api(f'repos/{repo}/releases/{release_id}')
    if current['draft'] and current['tag_name'] == tag and current['target_commitish'] == commit:
        api(f'repos/{repo}/releases/{release_id}', 'DELETE')
        ref = subprocess.run(['gh', 'api', f'repos/{repo}/git/ref/tags/{tag}'], capture_output=True, text=True)
        if ref.returncode == 0 and json.loads(ref.stdout)['object']['sha'] == commit:
            api(f'repos/{repo}/git/refs/tags/{tag}', 'DELETE')
    raise

# Verify public URLs by actually downloading their bytes; size/PID alone is not success.
remote = api(f'repos/{repo}/releases/{release_id}')
assert not remote['draft'] and remote['prerelease'] == (not stable)
ref = api(f'repos/{repo}/git/ref/tags/{tag}')
assert ref['object']['type'] == 'commit' and ref['object']['sha'] == commit, 'Published tag must identify the tested source'
for entry in remote['assets']:
    local = Path('release-files') / entry['name']
    expected = hashlib.sha256(local.read_bytes()).hexdigest()
    for attempt in range(5):
        try:
            digest = hashlib.sha256()
            size = 0
            with urllib.request.urlopen(entry['browser_download_url'], timeout=60) as response:
                while chunk := response.read(1024 * 1024):
                    size += len(chunk)
                    digest.update(chunk)
            assert size == local.stat().st_size and digest.hexdigest() == expected
            break
        except Exception:
            if attempt == 4:
                raise RuntimeError('Release exists; public download verification is incomplete. Revalidate this release; do not allocate a replacement version.')
            time.sleep(attempt + 1)
    print(entry['browser_download_url'])
print(f'Published and downloaded {tag} from {commit}; physical acceptance remains pending.')
