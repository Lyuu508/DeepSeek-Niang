"""ADB acceptance for two verified production APKs on a disposable emulator."""
import json
from pathlib import Path
import re
import shutil
import subprocess
import sys
from tempfile import TemporaryDirectory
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
        shell('rm', '-f', DUMP)
        shell('uiautomator', 'dump', '--compressed', DUMP, timeout=12)
        window = ET.fromstring(adb('exec-out', 'cat', DUMP, timeout=5))
    except (ET.ParseError, subprocess.SubprocessError):
        return []
    return [node for node in window.iter('node') if node.get('package') == APP]


def chat_visible(profile_marker=None):
    nodes = app_nodes()
    labels = {node.get(key) for node in nodes for key in ('text', 'content-desc')}
    return (any(node.get('class') == 'android.webkit.WebView' for node in nodes)
            and bool(labels.intersection({'聊天', '手机聊天', '手机设置', 'DeepSeek娘'}))
            and not any('OPERATION_FAILED' in label for label in labels if label)
            and (profile_marker is None or any(profile_marker in label for label in labels if label)))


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
        if not tap('打开侧栏'):
            return False
        if not (tap('本地数据') or (tap('设置') and tap('记忆'))):
            return False
        if not tap('共同回忆'):
            return False
        labels = {node.get(key) for node in app_nodes() for key in ('text', 'content-desc')}
        return '共同回忆时间轴' in labels and snapshot(evidence, 'ANDROID-MEMORIES.png')
    except subprocess.SubprocessError:
        return False


def capture_virtual_life(evidence):
    # Return to the chat screen from the diary view before opening the drawer.
    shell('am', 'force-stop', APP)
    launch()
    for _ in range(8):
        if chat_visible():
            break
        time.sleep(2)
    if not (tap('打开侧栏') and tap('关系与日常')):
        return (False, False)
    captured = [False, False]
    screenshots = ('ANDROID-RHYTHM.png', 'ANDROID-LIFE-TIMELINE.png')
    with TemporaryDirectory(prefix='deepseek-android-screen-') as directory:
        temp = Path(directory)
        for _ in range(18):
            if snapshot(temp, 'viewport.png'):
                viewport = temp / 'viewport.png'
                recognized = subprocess.check_output(
                    ['tesseract', str(viewport), 'stdout', '-l', 'chi_sim', '--psm', '11'],
                    text=True, stderr=subprocess.DEVNULL, timeout=15)
                visible = re.sub(r'\s+', '', recognized)
                # Accessibility exposes headings that sit outside the viewport.
                # Require the installed WebView's visible text before keeping a capture.
                rhythm = re.search(r'清醒|睡眠|等待开始', visible) and re.search(
                    r'精力|困倦|执行节点在线|最近记录|运行后会记录', visible)
                timeline = ('时间轴' in visible and '今天' in visible and '昨天' in visible)
                for index, present in enumerate((rhythm, timeline)):
                    if present and not captured[index]:
                        shutil.copyfile(viewport, evidence / screenshots[index])
                        captured[index] = True
                if all(captured):
                    break
            shell('input', 'swipe', '360', '1280', '360', '720', '950')
            time.sleep(0.42)
    return tuple(captured)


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


def fixture_database(local, remote):
    # The app is force-stopped. Copy the committed WAL with the database, if present.
    for suffix in ('', '-wal'):
        path = remote + suffix
        if not suffix or shell('if', 'test', '-f', path + ';', 'then', 'echo', 'yes;', 'fi') == 'yes':
            adb('pull', path, str(local) + suffix, timeout=45)


def seed_existing_android_profile(directory):
    from upgrade_database import seed
    assert shell('getprop', 'ro.kernel.qemu') == '1', 'Private fixture seeding requires a disposable emulator'
    assert shell('getprop', 'ro.debuggable') == '1', 'The selected emulator image does not support adb root'
    for _ in range(3):
        if shell('id', '-u') == '0':
            break
        # adbd may close the old connection while it restarts. Require actual
        # root on the reconnected disposable emulator before fixture access.
        result = subprocess.run(['adb', 'root'], capture_output=True, text=True, timeout=20)
        print(f'adb root exit status after requesting restart: {result.returncode}', flush=True)
        adb('wait-for-device', timeout=25)
        if shell('id', '-u') == '0':
            break
        time.sleep(1)
    assert shell('id', '-u') == '0', 'This emulator cannot inspect a production profile for an upgrade test'
    files = shell('find', f'/data/user/0/{APP}', '-name', 'companion.sqlite3').splitlines()
    assert len(files) == 1 and re.fullmatch(r'/data/user/0/io\.local\.deepseekcompanion/[A-Za-z0-9/_.-]+', files[0]), 'Expected exactly one native database'
    path = files[0]
    local = directory / 'predecessor.sqlite3'
    fixture_database(local, path)
    record = seed(local)
    stage = '/data/local/tmp/deepseek-upgrade-fixture.sqlite3'
    adb('push', str(local), stage, timeout=45)
    # Overwrite only the stopped emulator fixture. Keep the existing inode,
    # owner and SELinux label. The verified copy has no WAL dependency.
    shell('cat', stage, '>', path, '&&', 'rm', '-f', path + '-wal', path + '-shm', stage)
    return path, record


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
    temporary = TemporaryDirectory(prefix='deepseek-android-upgrade-')
    upgrade_fixture = None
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
        if tuple(map(int, details['version'].split('.'))) >= (0, 1, 4):
            upgrade_fixture = seed_existing_android_profile(Path(temporary.name))
        assert b'Success' in adb('install', '-r', str(candidate), timeout=120)
        assert install_time(details['version_code'], details['version']) == first
        package_path = shell('pm', 'path', APP).removeprefix('package:')
        assert re.fullmatch(r'/data/app/[\w/+=~.-]+/base\.apk', package_path), 'Expected a single installed APK'
        assert shell('sha256sum', package_path).split()[0] == details['sha256']
        report['installed_candidate_digest_verified'] = True
        report['upgrade_installed'] = True
        launch()
        report['launch_status_ok'] = True
        profile_marker = upgrade_fixture[1]['token'] if upgrade_fixture else None
        # A rendered shell can appear before the new process opens SQLite.
        # Wait for a real seed record from this launch, then stop for inspection.
        for _ in range(14):
            snapshot(evidence)
            if chat_visible(profile_marker):
                report['webview_chat_visible'] = True
                break
            time.sleep(3)
        assert report['webview_chat_visible'], 'Installed Android chat and seeded profile were not verified in WebView'
        report['fresh_launch_profile_verified'] = bool(profile_marker)
        if upgrade_fixture is not None:
            from upgrade_database import verify
            remote, record = upgrade_fixture
            shell('am', 'force-stop', APP)
            recovered = Path(temporary.name) / 'upgraded.sqlite3'
            fixture_database(recovered, remote)
            report['schema_before'] = record['schema_before']
            report['schema_after'] = verify(recovered, record)
            report['sqlite_before_and_after'] = [report['schema_before'], report['schema_after']]
            report['saved_profile_chat_memory_diary_verified'] = True
            launch()
            for _ in range(8):
                if chat_visible():
                    break
                time.sleep(2)
            else:
                raise AssertionError('Upgraded app did not reopen the verified profile')
        assert snapshot(evidence), 'Android chat screenshot could not be captured'
        report['shared_memories_view_verified'] = capture_shared_memories(evidence)
        if tuple(map(int, details['version'].split('.'))) >= (0, 1, 3):
            report['diary_view_verified'] = capture_diary(evidence)
            assert report['diary_view_verified'], 'Installed Android diary screen and write request were not verified'
        if tuple(map(int, details['version'].split('.'))) >= (0, 1, 5):
            try:
                rhythm, timeline = capture_virtual_life(evidence)
                report['rhythm_view_captured'] = rhythm
                report['timeline_view_captured'] = timeline
                report['life_screenshot_confirmation'] = 'OCR of the installed WebView viewport'
            except (OSError, subprocess.SubprocessError):
                report['rhythm_view_captured'] = False
                report['timeline_view_captured'] = False
    finally:
        temporary.cleanup()
        (evidence / 'ANDROID-UPGRADE.json').write_text(json.dumps(report, indent=2) + '\n')
        try:
            (evidence / 'android-errors.log').write_bytes(adb('logcat', '-d', '-b', 'crash', '-t', '200', timeout=10))
        except subprocess.SubprocessError:
            (evidence / 'android-errors.log').write_text('Android logcat was unavailable. See the emulator log.\n')


if __name__ == '__main__':
    main(*map(Path, sys.argv[1:]))
