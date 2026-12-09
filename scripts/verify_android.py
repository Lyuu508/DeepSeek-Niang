#!/usr/bin/env python3
"""Verify actual APK identity, ABI, version, ZIP contents and signing continuity."""
import argparse
import hashlib
import json
import os
from pathlib import Path
import re
import subprocess
import zipfile
from android_signing import EXPECTED_CERT
from version import check, ROOT


def sdk_command(tools, name, *args):
    if os.name == 'nt' and name == 'apksigner':
        return [str(Path(os.environ['JAVA_HOME'])/'bin/java.exe'), '-jar', str(tools/'lib/apksigner.jar'), *args]
    return [str(tools/(name + ('.exe' if os.name == 'nt' else ''))), *args]


def verify_reference(apk, version='0.0.1'):
    """Read the certificate from the actual historical APK, not a copied digest."""
    tools = Path(os.environ['ANDROID_HOME']) / 'build-tools/36.0.0'
    signature = subprocess.check_output(sdk_command(tools,'apksigner','verify','--verbose','--print-certs',str(apk)), text=True)
    certificates = re.findall(r'Signer #\d+ certificate SHA-256 digest: ([0-9a-f]+)', signature)
    assert certificates == [EXPECTED_CERT], 'Historical APK certificate differs; signing continuity must be investigated'
    badging = subprocess.check_output(sdk_command(tools,'aapt2','dump','badging',str(apk)), text=True)
    match = re.search(r"package: name='([^']+)' versionCode='([^']+)' versionName='([^']+)'", badging)
    releases = json.loads((ROOT / 'VERSION_HISTORY.json').read_text())['releases']
    previous = next(entry for entry in releases if entry['version'] == version)
    digest = hashlib.sha256(apk.read_bytes()).hexdigest()
    assert match and match.groups() == ('io.local.deepseekcompanion', str(previous['androidVersionCode']), version)
    if previous.get('androidSha256'):
        assert digest == previous['androidSha256'], 'Reference APK differs from the verified published binary'
    return {'reference_version': version, 'version_code': previous['androidVersionCode'], 'application_id': match[1],
            'sha256': digest,
            'signer_certificate_sha256': certificates[0], 'signature_verified': True,
            'apksigner_output': signature}


def verify(apk, signed=True, test_package=False, fresh_test=False):
    assert not fresh_test or test_package, 'Fresh test identity is never a production upgrade'
    version = check()
    tools = Path(os.environ['ANDROID_HOME']) / 'build-tools/36.0.0'
    with zipfile.ZipFile(apk) as package:
        assert package.testzip() is None
        names = package.namelist()
        assert 'AndroidManifest.xml' in names
        assert 'lib/arm64-v8a/libcompanion_app_lib.so' in names
        assert not any(n.endswith(('.jks', '.keystore', '.pem', '.key', '.p12', '.pfx')) for n in names)
        assert not any(n.startswith('lib/') and not n.startswith('lib/arm64-v8a/') for n in names)
        voice_bridge = any(
            b'Lio/local/companion/voice/CompanionVoicePlugin;' in package.read(name)
            for name in names if re.fullmatch(r'classes\d*\.dex', name)
        )
        assert voice_bridge, 'On-device voice bridge missing from compiled Android code'
        native = package.read('lib/arm64-v8a/libcompanion_app_lib.so')
        assert all(command in native for command in [b'set_font_scale', b'change_recycled_personas',
            b'inspect_plugin', b'due_plugin_reminders', b'diary_list', b'diary_request', b'diary_source']), 'Compiled interface IPC is missing'
        for asset in ['portrait-full.webp','avatar-chibi.webp','peeking.webp','scene-night.webp']:
            assert ('branding/ocean/'+asset).encode() in native, f'Missing installed art asset: {asset}'
        if (ROOT / 'apps/companion/public/branding/life-scenes/reading.webp').is_file():
            for asset in ['room-day.webp', 'room-night.webp', 'reading.webp', 'lying.webp']:
                assert ('branding/life-scenes/'+asset).encode() in native, f'Missing immersive scene asset: {asset}'
    badging = subprocess.check_output(sdk_command(tools,'aapt2','dump','badging',str(apk)), text=True)
    match = re.search(r"package: name='([^']+)' versionCode='([^']+)' versionName='([^']+)'", badging)
    expected_id = 'io.local.deepseekcompanion.test2' if fresh_test else ('io.local.deepseekcompanion.test' if test_package else 'io.local.deepseekcompanion')
    assert match and match.groups() == (expected_id, str(version['androidVersionCode']), version['version'])
    label = 'DeepSeek娘 扫码测试版' if fresh_test else ('DeepSeek娘 测试版' if test_package else 'DeepSeek娘')
    assert f"application-label:'{label}'" in badging, 'Incorrect launcher label'
    debuggable = 'application-debuggable' in badging
    assert debuggable == test_package, 'Debug APK cannot be treated as an upgrade release'
    manifest = subprocess.check_output(sdk_command(tools,'aapt2','dump','xmltree','--file','AndroidManifest.xml',str(apk)), text=True)
    for setting in ['allowBackup', 'usesCleartextTraffic']:
        assert re.search(rf'android:{setting}\([^)]*\)=(?:false|\(type 0x12\)0x0)(?:\s|$)', manifest), f'Unsafe APK manifest setting: {setting}'
    assert 'android:sharedUserId' not in manifest, 'Shared application UID is not allowed'
    assert 'android.permission.RECORD_AUDIO' in manifest, 'Microphone permission missing from APK'
    resources = subprocess.check_output(sdk_command(tools,'aapt2','dump','resources',str(apk)), text=True)
    for icon in ('ic_launcher', 'ic_launcher_round', 'ic_launcher_foreground'):
        assert re.search(rf'\bmipmap/{icon}\s*$',resources,re.M), f'Launcher resource missing: {icon}'
    for unused in ['android.permission.RECEIVE_BOOT_COMPLETED','android.permission.WAKE_LOCK','app.tauri.notification.LocalNotificationRestoreReceiver','app.tauri.notification.TimedNotificationPublisher']:
        assert unused not in manifest, 'Unexpected notification background capability: '+unused
    certificate = None
    if signed:
        signature = subprocess.check_output(sdk_command(tools,'apksigner','verify','--verbose','--print-certs',str(apk)), text=True)
        certificates = re.findall(r'Signer #\d+ certificate SHA-256 digest: ([0-9a-f]+)', signature)
        assert len(certificates) == 1, 'Expected one verified APK signer'
        if test_package:
            assert certificates[0] != EXPECTED_CERT, 'Isolated tests must not use the original upgrade key'
        else:
            assert certificates == [EXPECTED_CERT], 'Upgrade signature changed; release blocked'
        certificate = certificates[0]
    else:
        unsigned = subprocess.run(sdk_command(tools,'apksigner','verify','--print-certs',str(apk)), text=True, capture_output=True)
        assert unsigned.returncode != 0 and not re.search(r'Signer #\d+ certificate', unsigned.stdout), 'Unsigned check mode must not accept a signed APK'
    return {'platform': 'android', 'offline_voice_bridge_bundled': voice_bridge, 'microphone_permission_declared': True,
            'interface_bundled': True, 'launcher_resources_verified': True, 'ocean_art_bundled': True,
            'source_commit': subprocess.check_output(['git', 'rev-parse', 'HEAD'], cwd=ROOT, text=True).strip(),
            'working_tree_clean': not bool(subprocess.check_output(['git','status','--porcelain'],cwd=ROOT,text=True).strip()), 'version': version['version'], 'version_code': version['androidVersionCode'], 'application_id': match[1],
            'abi': 'arm64-v8a', 'file': apk.name, 'bytes': apk.stat().st_size, 'sha256': hashlib.sha256(apk.read_bytes()).hexdigest(),
            'signature_verified': signed, 'signer_certificate_sha256': certificate,
            'signature_absence_checked': not signed,
            'distribution': ('isolated-test' if signed else 'isolated-test-unsigned') if test_package else ('upgrade' if signed else 'unsigned-ci'),
            'upgrade_compatible': signed and not test_package,
            'test_signer_persistence_guaranteed': False if test_package else None,
            'automatic_backup': False, 'cleartext_traffic': False, 'shared_application_uid': False,
            'debuggable': debuggable,
            'physical_device_tested': False}


if __name__ == '__main__':
    parser = argparse.ArgumentParser()
    parser.add_argument('--apk', type=Path)
    parser.add_argument('--reference-apk', type=Path)
    parser.add_argument('--reference-version', default='0.0.1')
    mode = parser.add_mutually_exclusive_group()
    mode.add_argument('--unsigned-ci', action='store_true')
    mode.add_argument('--test-package', action='store_true')
    mode.add_argument('--unsigned-test-ci', action='store_true')
    parser.add_argument('--output', type=Path)
    parser.add_argument('--fresh-test-identity', action='store_true')
    args = parser.parse_args()
    if args.reference_apk:
        assert not args.apk and not args.unsigned_ci and not args.test_package and not args.unsigned_test_ci
        data = verify_reference(args.reference_apk, args.reference_version)
    else:
        variant = 'debug' if args.test_package or args.unsigned_test_ci else 'release'
        packages = [args.apk] if args.apk else sorted(p for p in (ROOT / 'apps/companion/src-tauri/gen/android/app/build/outputs/apk').rglob('*.apk') if p.parent.name == variant)
        assert len(packages) == 1, 'Expected exactly one ARM64 APK from this build'
        data = verify(packages[0], not (args.unsigned_ci or args.unsigned_test_ci), args.test_package or args.unsigned_test_ci, args.fresh_test_identity)
    if args.output:
        args.output.parent.mkdir(parents=True, exist_ok=True)
        args.output.write_text(json.dumps(data, indent=2) + '\n')
    print(json.dumps(data))
