"""ADB acceptance for two verified production APKs on a disposable emulator."""
import json
from pathlib import Path
import re
import shutil
import subprocess
import sys
import time
import xml.etree.ElementTree as ET

APP = 'io.local.deepseekcompanion'
DUMP = '/data/local/tmp/deepseek-upgrade.xml'


def adb(*command, timeout=30):
    return subprocess.check_output(['adb', *command], timeout=timeout)


def shell(*command, timeout=30):
    return adb('shell', *command, timeout=timeout).decode().strip()


def install_time(version_code, version_name):
    info = shell('dumpsys', 'package', APP)
    assert f'versionCode={version_code} ' in info and f'versionName={version_name}' in info
    first = re.search(r'firstInstallTime=(.+)', info)
    assert first and first[1].strip()
    return first[1].strip()


def app_nodes():
    try:
        shell('uiautomator', 'dump', '--compressed', DUMP, timeout=12)
        window = ET.fromstring(adb('exec-out', 'cat', DUMP, timeout=5))
    except (ET.ParseError, subprocess.SubprocessError):
        return []
    return [node for node in window.iter('node') if node.get('package') == APP]


def chat_visible():
    nodes = app_nodes()
    labels = {node.get(key) for node in nodes for key in ('text', 'content-desc')}
    return (any(node.get('class') == 'android.webkit.WebView' for node in nodes)
            and bool(labels.intersection({'聊天', '手机聊天', '手机设置', 'DeepSeek娘'}))
            and not any('OPERATION_FAILED' in label for label in labels if label))


def snapshot(evidence, name='ANDROID-APP.png'):
    try:
        image = adb('exec-out', 'screencap', '-p', timeout=12)
    except subprocess.SubprocessError:
        return False
    if not image.startswith(b'\x89PNG\r\n\x1a\n'):
        return False
    (evidence / name).write_bytes(image)
    return True


def tap(text):
    for node in app_nodes():
        if text not in (node.get('text'), node.get('content-desc')):
            continue
        points = list(map(int, re.findall(r'\d+', node.get('bounds', ''))))
        if len(points) == 4 and points[2] > points[0] and points[3] > points[1]:
            x1, y1, x2, y2 = points
            shell('input', 'tap', str((x1+x2)//2), str((y1+y2)//2))
            time.sleep(0.75)
            return True
    return False


def capture_shared_memories(evidence):
    try:
        if not (tap('打开侧栏') and tap('本地数据') and tap('共同回忆')):
            return False
        labels = {node.get(key) for node in app_nodes() for key in ('text', 'content-desc')}
        return '共同回忆时间轴' in labels and snapshot(evidence, 'ANDROID-MEMORIES.png')
    except subprocess.SubprocessError:
        return False


def launch():
    activity = shell('cmd', 'package', 'resolve-activity', '--brief', APP).splitlines()[-1]
    assert activity.startswith(APP + '/')
    assert re.search(r'Status:\s*ok', shell('am', 'start', '-W', '-n', activity, timeout=90))


def visible_write_confirmation(values, image):
    if any(label and '已请求写日记' in label for label in values):
        return True
    # Android may omit a visible WebView status element from its accessibility tree.
    if not shutil.which('tesseract') or not image.is_file():
        return False
    try:
        observed = subprocess.check_output(
            ['tesseract', str(image), 'stdout', '-l', 'chi_sim', '--psm', '11'],
            text=True, stderr=subprocess.DEVNULL, timeout=15
        )
    except (OSError, subprocess.SubprocessError):
        return False
    return '已请求写日记' in re.sub(r'\s+', '', observed)


def capture_diary(evidence):
    if not tap('她的日记本'):
        return False
    labels = {node.get(key) for node in app_nodes() for key in ('text', 'content-desc')}
    errors = ('OPERATION_FAILED', 'STORAGE_ERROR', 'INVALID_INPUT', 'DIARY_HOST_REQUIRED')
    if any(error in label for error in errors for label in labels if label):
        return False
    if '请她写一篇' not in labels or not snapshot(evidence, 'ANDROID-DIARY.png'):
        return False
    if not tap('请她写一篇'):
        return False
    filename = 'ANDROID-DIARY-REQUEST.png'
    for attempt in range(4):
        labels = {node.get(key) for node in app_nodes() for key in ('text', 'content-desc')}
        if any(error in label for error in errors for label in labels if label):
            return False
        if snapshot(evidence, filename) and visible_write_confirmation(labels, evidence / filename):
            return True
        if attempt == 1:
            shell('input', 'swipe', '360', '1280', '360', '1050', '450')
        time.sleep(0.5)
    return False


def main(original, candidate, evidence):
    details = json.loads((evidence / 'candidate.json').read_text())
    assert details['signature_verified'] and details['upgrade_compatible']
    original_details = json.loads((evidence / 'original.json').read_text())
    report = {'source_commit': details['source_commit'], 'apk_sha256': details['sha256'],
              'application_id': APP, 'original_version': original_details['reference_version'],
              'version': details['version'], 'version_code': details['version_code'],
              'signer_certificate_sha256': details['signer_certificate_sha256'],
              'android_sdk': shell('getprop', 'ro.build.version.sdk'),
              'device_kind': 'Android emulator', 'physical_device_tested': False,
              'upgrade_installed': False, 'webview_chat_visible': False}
    try:
        assert 'arm64-v8a' in shell('getprop', 'ro.product.cpu.abilist')
        assert b'Success' in adb('install', str(original), timeout=120)
        first = install_time(original_details['version_code'], original_details['reference_version'])
        launch()
        for _ in range(8):
            if chat_visible():
                break
            time.sleep(2)
        else:
            raise AssertionError('Published predecessor did not show its chat interface')
        report['original_chat_started'] = True
        shell('am', 'force-stop', APP)
        assert b'Success' in adb('install', '-r', str(candidate), timeout=120)
        assert install_time(details['version_code'], details['version']) == first
        report['upgrade_installed'] = True
        launch()
        report['launch_status_ok'] = True
        for _ in range(10):
            snapshot(evidence)
            if chat_visible():
                report['webview_chat_visible'] = True
                break
            time.sleep(3)
        assert report['webview_chat_visible'], 'Installed Android chat was not verified in WebView'
        assert snapshot(evidence), 'Android chat screenshot could not be captured'
        report['shared_memories_view_verified'] = capture_shared_memories(evidence)
        if tuple(map(int, details['version'].split('.'))) >= (0, 1, 3):
            report['diary_view_verified'] = capture_diary(evidence)
            assert report['diary_view_verified'], 'Installed Android diary screen and write request were not verified'
    finally:
        (evidence / 'ANDROID-UPGRADE.json').write_text(json.dumps(report, indent=2) + '\n')
        try:
            (evidence / 'android-errors.log').write_bytes(adb('logcat', '-d', '-b', 'crash', '-t', '200', timeout=10))
        except subprocess.SubprocessError:
            (evidence / 'android-errors.log').write_text('Android logcat was unavailable. See the emulator log.\n')


if __name__ == '__main__':
    main(*map(Path, sys.argv[1:]))
