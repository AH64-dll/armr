#!/usr/bin/env python3
'''Compile and launch a real D8 Activity with two static (I)I ARM64 JNI methods.'''
import argparse
import os
from pathlib import Path
import runpy
import shutil
import tempfile
import xml.etree.ElementTree as ET
import zipfile

from auto_mixed_library import (
    ROOT, checked, combined, invoke, summary_fields, guest_log_lines,
    library_env, installed_paths, tree_digest, prepare_mixed, import_installed,
)

PACKAGE = 'dev.armr.multinative'
CLASS = 'MultiNativeActivity'
LIBRARY = 'armr_multinative'
SONAME = 'libarmr_multinative.so'
TAG = 'ARMR_MULTI'
MESSAGE = 'set=5 add=8 add=12'
JNI_SET = 'Java_dev_armr_multinative_MultiNativeActivity_set'
JNI_ADD = 'Java_dev_armr_multinative_MultiNativeActivity_add'

JAVA_STUBS = {
    'android/os/Bundle.java': 'package android.os; public final class Bundle {}',
    'android/app/Activity.java': (
        'package android.app; '
        'public class Activity { public Activity() {} '
        'protected void onCreate(android.os.Bundle state) {} '
        'public void finish() {} }'
    ),
    'android/util/Log.java': (
        'package android.util; public final class Log { '
        'public static native int i(String tag, String message); }'
    ),
}

JAVA_APP = f'''package {PACKAGE};
import android.app.Activity;
import android.os.Bundle;
import android.util.Log;
public final class {CLASS} extends Activity {{
    private static native int set(int value);
    private static native int add(int value);
    @Override protected void onCreate(Bundle state) {{
        super.onCreate(state);
        System.loadLibrary("{LIBRARY}");
        int first = set(5);
        int second = add(3);
        System.loadLibrary("{LIBRARY}");
        int third = add(4);
        int increase = first + 257;
        int reverse = 257 - first;
        if (first == 5 && second == 8 && third == 12
                && increase == 262 && reverse == 252) {{
            Log.i("{TAG}", "{MESSAGE}");
        }}
        finish();
    }}
}}
'''

NATIVE_SOURCE = '''static int state = 0;
#ifndef ADD_BIAS
#define ADD_BIAS 0
#endif
extern "C" int @SET@(void*, void*, int value) {
    state = value;
    return state;
}
#ifndef MISSING_ADD
extern "C" int @ADD@(void*, void*, int value) {
    state = state + value + ADD_BIAS;
    return state;
}
#endif
'''.replace('@SET@', JNI_SET).replace('@ADD@', JNI_ADD)


def die(message, text=None):
    if text is None:
        raise SystemExit(message)
    raise SystemExit(message + os.linesep + text)


def compile_java(d8_classpath, work):
    java_root = work / 'java'
    files = dict(JAVA_STUBS)
    files[PACKAGE.replace('.', '/') + '/' + CLASS + '.java'] = JAVA_APP
    paths = []
    for name, source in files.items():
        path = java_root / name
        path.parent.mkdir(parents=True, exist_ok=True)
        path.write_text(source, encoding='utf-8')
        paths.append(path)
    classes = work / 'classes'
    classes.mkdir()
    compiler = (['javac'] if shutil.which('javac')
                else ['java', '-m', 'jdk.compiler/com.sun.tools.javac.Main'])
    checked('javac multi-native Activity', invoke([
        *compiler, '-source', '8', '-target', '8', '-Xlint:-options', '-g:none',
        '-d', str(classes), *map(str, paths),
    ]))
    dex_dir = work / 'dex'
    dex_dir.mkdir()
    owned = classes / PACKAGE.replace('.', '/')
    class_files = sorted(owned.glob('*.class'))
    if not class_files:
        die('javac produced no owned class')
    checked('D8 multi-native Activity', invoke([
        'java', '-cp', str(d8_classpath), 'com.android.tools.r8.D8',
        '--release', '--min-api', '21', '--no-desugaring',
        '--output', str(dex_dir), *map(str, class_files),
    ]))
    dex = dex_dir / 'classes.dex'
    if not dex.is_file():
        die('D8 produced no classes.dex')
    return dex.read_bytes()


def build_manifest():
    uri = 'http://schemas.android.com/apk/res/android'
    root = ET.fromstring(
        f'<manifest xmlns:android="{uri}" package="{PACKAGE}">'
        '<uses-sdk android:minSdkVersion="21" android:targetSdkVersion="31"/>'
        '<application android:hasCode="true">'
        f'<activity android:name=".{CLASS}" android:exported="true">'
        '<intent-filter>'
        '<action android:name="android.intent.action.MAIN"/>'
        '<category android:name="android.intent.category.LAUNCHER"/>'
        '</intent-filter>'
        '</activity>'
        '</application>'
        '</manifest>'
    )
    maker = runpy.run_path(
        str(ROOT / 'fixtures/migration/native-activity/build_unsigned_fixture.py')
    )['make_manifest']
    return maker(root=root)


def compile_native(tool, source, output, defines):
    argv = [
        str(tool),
        '--target=aarch64-linux-android24',
        '-std=c++17',
        '-O2',
        '-Wall',
        '-Wextra',
        '-Werror',
        '-fno-exceptions',
        '-fno-rtti',
        '-nostdlib',
        '-shared',
        '-fPIC',
        '-fno-stack-protector',
        '-fno-unwind-tables',
        '-fno-asynchronous-unwind-tables',
        '-Wl,--hash-style=sysv',
        '-Wl,--no-undefined',
        f'-Wl,-soname,{SONAME}',
        *defines,
        str(source),
        '-o',
        str(output),
    ]
    checked(f'compile {output.name}', invoke(argv))
    return output


def build_apk(path, manifest, dex, elf):
    members = [
        ('AndroidManifest.xml', manifest),
        ('classes.dex', dex),
        (f'lib/arm64-v8a/{SONAME}', elf.read_bytes()),
    ]
    with zipfile.ZipFile(path, 'x', allowZip64=False,
                         compression=zipfile.ZIP_DEFLATED) as out:
        for name, payload in members:
            info = zipfile.ZipInfo(name, (2000, 1, 1, 0, 0, 0))
            info.create_system = 3
            info.external_attr = 0o100644 << 16
            info.compress_type = zipfile.ZIP_DEFLATED
            out.writestr(info, payload)


def assert_run(runner, library, native_calls, load_requests, guest_logs,
               expect_marker, label):
    result = invoke(
        [str(runner), 'run', 'app', '--wait', '--trusted-owned-mixed-apk'],
        env=library_env(library),
    )
    checked(f'{label} run', result)
    text = combined(result)
    fields, line = summary_fields(text)
    expected = {
        'package': PACKAGE,
        'logical': LIBRARY,
        'native_calls': str(native_calls),
        'finished': 'true',
        'sessions_opened': '1',
        'load_requests_ok': str(load_requests),
        'guest_logs': str(guest_logs),
    }
    for key, want in expected.items():
        if fields.get(key) != want:
            die(f'{label}: summary field {key} expected {want!r}, '
                f'got {fields.get(key)!r}', text)
    logs = guest_log_lines(text)
    marker = f'guest_log tag="{TAG}" message="{MESSAGE}"'
    if expect_marker:
        if logs != [marker]:
            die(f'{label}: expected guest marker {marker!r}, got {logs!r}', text)
    else:
        if logs or marker in text:
            die(f'{label}: unexpected guest marker {logs!r}', text)
    print(f'{label}: {line}')


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('armr', type=Path)
    parser.add_argument('--d8-classpath', required=True, type=Path)
    args = parser.parse_args()
    launcher = args.armr.resolve(strict=True)
    d8_classpath = args.d8_classpath.resolve(strict=True)
    native = runpy.run_path(str(ROOT / 'tests/game/build.py'))['compiler']()

    with tempfile.TemporaryDirectory() as temporary:
        work = Path(temporary)
        dex = compile_java(d8_classpath, work)
        manifest = build_manifest()
        source = work / 'multi_native.cpp'
        source.write_text(NATIVE_SOURCE, encoding='utf-8')
        good_elf = compile_native(native, source, work / 'good.so', [])
        changed_elf = compile_native(native, source, work / 'changed.so',
                                     ['-DADD_BIAS=1'])
        missing_elf = compile_native(native, source, work / 'missing.so',
                                     ['-DMISSING_ADD'])
        good_apk = work / 'good.apk'
        changed_apk = work / 'changed.apk'
        missing_apk = work / 'missing.apk'
        build_apk(good_apk, manifest, dex, good_elf)
        build_apk(changed_apk, manifest, dex, changed_elf)
        build_apk(missing_apk, manifest, dex, missing_elf)

        missing_library = work / 'missing-library'
        missing_prepare = prepare_mixed(launcher, missing_apk, missing_library)
        missing_text = combined(missing_prepare)
        if missing_prepare.returncode == 0 or 'no exact static JNI export' not in missing_text:
            die('missing second export was not specifically refused', missing_text)
        if missing_library.exists():
            die('missing second export created a library before refusal')
        print('missing second export: refused before library creation')

        library = work / 'multi-library'
        prepared = prepare_mixed(launcher, good_apk, library)
        checked('prepare multi-native', prepared)
        paths = installed_paths(combined(prepared), library)
        if (paths['payload'] / 'base.apk').read_bytes() != good_apk.read_bytes():
            die('installed base.apk differs from original')
        assert_run(launcher, library, 3, 2, 1, True, 'good')

        sentinel_data = b'harness-owned multi-native save sentinel'
        sentinel = paths['save'] / 'multi-native-sentinel.txt'
        sentinel.write_bytes(sentinel_data)
        payload_before = tree_digest(paths['payload'])
        save_before = tree_digest(paths['save'])
        base_before = (paths['payload'] / 'base.apk').read_bytes()

        refused = import_installed(launcher, missing_apk, library, True)
        refused_text = combined(refused)
        if refused.returncode == 0 or 'no exact static JNI export' not in refused_text:
            die('force import did not specifically refuse missing second export', refused_text)
        if (paths['payload'] / 'base.apk').read_bytes() != base_before:
            die('refused force import changed installed base.apk')
        if tree_digest(paths['payload']) != payload_before:
            die('refused force import changed payload files')
        if (tree_digest(paths['save']) != save_before
                or sentinel.read_bytes() != sentinel_data):
            die('refused force import changed save data')
        print('missing second export force import: refused; '
              'installed payload and save unchanged')

        changed_import = import_installed(launcher, changed_apk, library, True)
        checked('force import changed native', changed_import)
        if (paths['payload'] / 'base.apk').read_bytes() != changed_apk.read_bytes():
            die('force import did not install changed APK bytes')
        if sentinel.read_bytes() != sentinel_data:
            die('changed force import did not preserve save sentinel')
        assert_run(launcher, library, 3, 2, 0, False, 'changed add offset')


if __name__ == '__main__':
    main()
