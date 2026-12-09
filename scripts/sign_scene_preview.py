"""Sign the immersive APK with the existing isolated Android test identity."""

import argparse
import base64
import json
import os
from pathlib import Path
from tempfile import TemporaryDirectory

from test_release_identity import BUNDLE_SECRET, existing_bundle, run
from verify_android import sdk_command, verify

TEST_CERTIFICATE = 'fefb57342751c7bd5ef8271e4a8b09f8702c0285e0120e8407b557d20dbbf153'


def sign(artifact_dir: Path):
    assert os.environ.get('GITHUB_ACTIONS') == 'true' and os.environ.get('RUNNER_ENVIRONMENT') == 'github-hosted'
    report_path = artifact_dir / 'android-build.json'
    report = json.loads(report_path.read_text())
    assert Path(report['file']).name == report['file']
    source = artifact_dir / report['file']
    unsigned = verify(source, signed=False, test_package=True, fresh_test=True)
    assert unsigned['source_commit'] == os.environ['EXPECTED_SOURCE_SHA'] and unsigned['working_tree_clean']
    assert unsigned['sha256'] == report['sha256']
    bundle = existing_bundle(os.environ.get(BUNDLE_SECRET, ''))
    tools = Path(os.environ['ANDROID_HOME']) / 'build-tools/36.0.0'
    env = {**os.environ, 'COMPANION_EXISTING_TEST_PASSWORD': bundle['android_password']}
    env.pop(BUNDLE_SECRET, None)
    signed = artifact_dir / f"DeepSeek-Niang_{unsigned['version']}_android-arm64-scene-preview.apk"
    with TemporaryDirectory(prefix='scene-preview-signing-', dir=os.environ['RUNNER_TEMP']) as work:
        key = Path(work) / 'existing-test2.p12'
        key.write_bytes(base64.b64decode(bundle['android_keystore'], validate=True))
        key.chmod(0o600)
        aligned = Path(work) / 'aligned.apk'
        run(sdk_command(tools, 'zipalign', '-f', '-P', '16', '4', str(source), str(aligned)))
        run(sdk_command(tools, 'apksigner', 'sign', '--ks', str(key), '--ks-key-alias', bundle['android_alias'],
                        '--ks-pass', 'env:COMPANION_EXISTING_TEST_PASSWORD', '--key-pass', 'env:COMPANION_EXISTING_TEST_PASSWORD',
                        '--v4-signing-enabled', 'false', '--out', str(signed), str(aligned)), env=env)
        verified = verify(signed, signed=True, test_package=True, fresh_test=True)
        assert verified['signer_certificate_sha256'] == TEST_CERTIFICATE, 'Existing test certificate mismatch'
    source.unlink()
    verified.update(unsigned_build_sha256=unsigned['sha256'], test_signer_persistence_guaranteed=True)
    report_path.write_text(json.dumps(verified, indent=2) + '\n')
    (artifact_dir / 'SHA256SUMS.txt').write_text(f"{verified['sha256']}  {signed.name}\n")
    (artifact_dir / 'ANDROID-DISTRIBUTION.txt').write_text('Signed isolated scene preview. Physical-device testing is pending.\n')
    print('Isolated scene preview APK signed and verified.')


if __name__ == '__main__':
    parser = argparse.ArgumentParser()
    parser.add_argument('artifact_dir', type=Path)
    sign(parser.parse_args().artifact_dir)
