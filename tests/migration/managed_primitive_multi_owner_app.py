#!/usr/bin/env python3
'''Compile and launch a real D8 Activity that calls one JNI method name on two owners.'''
import argparse
from pathlib import Path
import runpy
import shutil
import tempfile
import xml.etree.ElementTree as ET
import zipfile

import managed_multi_native_app as base
from auto_mixed_library import (
    ROOT, checked, combined, invoke, summary_fields, guest_log_lines,
    library_env, installed_paths, tree_digest, prepare_mixed, import_installed,
)

PACKAGE = 'dev.armr.primitiveowners'
CLASS = 'OwnersActivity'
LIBRARY = 'armr_primitive_owners'
SONAME = 'libarmr_primitive_owners.so'
TAG = 'ARMR_PRIMITIVE_OWNERS'
MESSAGE = 'primitive owners ok'
CALL_COUNT = 2
MISSING_REASON = 'no exact static JNI export'

OWNER = PACKAGE.replace('.', '/')
ALPHA = 'AlphaOwner'
BETA = 'BetaOwner'
JNI_PREFIX = f'Java_{OWNER.replace("/", "_")}_'
JNI = {
    'alpha_same': JNI_PREFIX + ALPHA + '_same',
    'beta_same': JNI_PREFIX + BETA + '_same',
}

JAVA_ALPHA = '''package dev.armr.primitiveowners;
public final class AlphaOwner {
    private AlphaOwner() {}
    public static native int same(int value);
}
'''

JAVA_BETA = '''package dev.armr.primitiveowners;
public final class BetaOwner {
    private BetaOwner() {}
    public static native int same(int value);
}
'''

JAVA_ACTIVITY = '''package dev.armr.primitiveowners;
import android.app.Activity;
import android.os.Bundle;
import android.util.Log;
public final class OwnersActivity extends Activity {
    @Override protected void onCreate(Bundle state) {
        super.onCreate(state);
        System.loadLibrary("armr_primitive_owners");
        int alpha = AlphaOwner.same(0x11111111);
        int beta = BetaOwner.same(0x22222222);
        if (alpha == 0x10203040 && beta == 0x55667788) {
            Log.i("ARMR_PRIMITIVE_OWNERS", "primitive owners ok");
        }
        finish();
    }
}
'''

NATIVE_SOURCE = '''#include <jni.h>
static unsigned int state = 0;
static bool owner_matches(JNIEnv* env, jclass actual, const char* name) {
    jclass expected = env->FindClass(name);
    if (expected == nullptr) return false;
    const bool same = env->IsSameObject(actual, expected) == JNI_TRUE;
    env->DeleteLocalRef(expected);
    return same;
}
extern "C" jint @ALPHA_SAME@(JNIEnv* env, jclass actual, jint value) {
    if (!owner_matches(env, actual, "dev/armr/primitiveowners/AlphaOwner")) return 0;
    state = 0xA1A1A1A1u ^ static_cast<unsigned int>(value);
#ifdef BREAK_MARKER
    return 0;
#else
    return 0x10203040;
#endif
}
#ifndef MISSING_BETA_SAME
extern "C" jint @BETA_SAME@(JNIEnv* env, jclass actual, jint value) {
    if (owner_matches(env, actual, "dev/armr/primitiveowners/BetaOwner")
            && value == 0x22222222
            && state == (0xA1A1A1A1u ^ 0x11111111u)) {
        return 0x55667788;
    }
    return 0;
}
#endif
'''
for key, symbol in JNI.items():
    NATIVE_SOURCE = NATIVE_SOURCE.replace('@' + key.upper() + '@', symbol)
assert all(symbol in NATIVE_SOURCE for symbol in JNI.values()), 'fixture source missing expected JNI export'

def die(message, text=None):
    if text is None:
        raise SystemExit(message)
    raise SystemExit(message + '\n' + text)

def compile_java(d8_classpath, work):
    java_root = work / 'java'
    files = dict(base.JAVA_STUBS)
    files[OWNER + '/' + CLASS + '.java'] = JAVA_ACTIVITY
    files[OWNER + '/' + ALPHA + '.java'] = JAVA_ALPHA
    files[OWNER + '/' + BETA + '.java'] = JAVA_BETA
    paths = []
    for name, text in files.items():
        path = java_root / name
        path.parent.mkdir(parents=True, exist_ok=True)
        path.write_text(text, encoding='utf-8')
        paths.append(path)
    classes = work / 'classes'
    classes.mkdir()
    compiler = (['javac'] if shutil.which('javac')
                else ['java', '-m', 'jdk.compiler/com.sun.tools.javac.Main'])
    checked('javac primitive owners Activity', invoke([
        *compiler, '-source', '8', '-target', '8', '-Xlint:-options', '-g:none',
        '-d', str(classes), *map(str, paths),
    ]))
    dex_dir = work / 'dex'
    dex_dir.mkdir()
    owned = classes / OWNER
    class_files = sorted(owned.glob('*.class'))
    if not class_files:
        die('javac produced no owned classes')
    checked('D8 primitive owners Activity', invoke([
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

def compile_native(tool, source, output, defines=()):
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
    with zipfile.ZipFile(path, 'x', allowZip64=False) as out:
        for name, payload in members:
            info = zipfile.ZipInfo(name, (2000, 1, 1, 0, 0, 0))
            info.create_system = 3
            info.external_attr = 0o100644 << 16
            info.compress_type = zipfile.ZIP_DEFLATED
            out.writestr(info, payload)
    with zipfile.ZipFile(path) as verify:
        if verify.namelist() != [name for name, _ in members]:
            die(f'{path.name}: APK membership changed')
        for name, payload in members:
            if verify.read(name) != payload:
                die(f'{path.name}: APK member changed: {name}')

def elf_defined_symbols(tool, path):
    readelf = tool.with_name(
        'llvm-readelf.exe' if tool.suffix == '.exe' else 'llvm-readelf')
    if not readelf.is_file():
        die(f'Expected NDK llvm-readelf for actual ELF symbol receipt: {readelf}')
    output = checked(f'llvm-readelf {path.name}',
                     invoke([str(readelf), '--dyn-syms', '--wide', str(path)]))
    defined = set()
    for line in output.stdout.splitlines():
        parts = line.split()
        if (len(parts) >= 8 and parts[0].endswith(':')
                and parts[0][:-1].isdigit()
                and parts[4] != 'LOCAL' and parts[6] != 'UND'):
            defined.add(parts[7])
    return defined

def verify_symbols(tool, path, names, label):
    defined = elf_defined_symbols(tool, path)
    missing = sorted(name for name in names if name not in defined)
    if missing:
        die(f'{label}: ELF lacks defined symbols {missing!r}')
    print(f'{label}: llvm-readelf verified {len(names)} JNI symbols')

def assert_run(runner, library, expect_marker, label):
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
        'native_calls': str(CALL_COUNT),
        'finished': 'true',
        'sessions_opened': '1',
        'load_requests_ok': '1',
        'guest_logs': str(int(expect_marker)),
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
    elif logs or marker in text:
        die(f'{label}: unexpected guest marker {logs!r}', text)
    print(f'{label}: {line}')

def require_refusal(text, label, required):
    for token in required:
        if token not in text:
            die(f'{label}: missing expected diagnostic {token!r}', text)

def cold_refusal(launcher, apk, home, label, required):
    result = prepare_mixed(launcher, apk, home)
    text = combined(result)
    if result.returncode == 0:
        die(f'{label}: unexpectedly prepared', text)
    require_refusal(text, label, required)
    if home.exists():
        die(f'{label}: created a library before refusal')
    print(f'{label}: refused before library creation')

def force_refusal(launcher, apk, home, paths, sentinel, sentinel_data,
                  payload_before, save_before, base_before, label, required):
    result = import_installed(launcher, apk, home, True)
    text = combined(result)
    if result.returncode == 0:
        die(f'{label}: unexpectedly imported', text)
    require_refusal(text, label, required)
    if (paths['payload'] / 'base.apk').read_bytes() != base_before:
        die(f'{label}: refused force import changed installed base.apk')
    if tree_digest(paths['payload']) != payload_before:
        die(f'{label}: refused force import changed payload files')
    if (tree_digest(paths['save']) != save_before
            or sentinel.read_bytes() != sentinel_data):
        die(f'{label}: refused force import changed save data')
    print(f'{label}: refused; installed payload and save unchanged')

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
        source = work / 'primitive_owners_jni.cpp'
        source.write_text(NATIVE_SOURCE, encoding='utf-8')
        good_elf = compile_native(native, source, work / 'good.so', [])
        changed_elf = compile_native(native, source, work / 'changed.so',
                                     ['-DBREAK_MARKER'])
        missing_elf = compile_native(native, source, work / 'missing.so',
                                     ['-DMISSING_BETA_SAME'])
        if good_elf.read_bytes() == changed_elf.read_bytes():
            die('changed native build did not alter ELF bytes')
        good_apk = work / 'good.apk'
        changed_apk = work / 'changed.apk'
        missing_apk = work / 'missing.apk'
        build_apk(good_apk, manifest, dex, good_elf)
        build_apk(changed_apk, manifest, dex, changed_elf)
        build_apk(missing_apk, manifest, dex, missing_elf)
        with zipfile.ZipFile(good_apk) as good, zipfile.ZipFile(changed_apk) as changed:
            if good.namelist() != changed.namelist():
                die('changed APK membership differs from source APK')
            for name in good.namelist():
                same = good.read(name) == changed.read(name)
                if name == f'lib/arm64-v8a/{SONAME}':
                    if same:
                        die('changed APK did not change native bytes')
                elif not same:
                    die(f'changed APK altered non-native member {name}')

        verify_symbols(native, good_elf, list(JNI.values()), 'good ELF')
        verify_symbols(native, missing_elf, [JNI['alpha_same']],
                       'missing-beta ELF')
        if JNI['beta_same'] in elf_defined_symbols(native, missing_elf):
            die('missing-beta control still exports beta owner same')

        cold_refusal(
            launcher, missing_apk, work / 'cold-missing-beta',
            'cold missing beta owner export', (MISSING_REASON,),
        )

        library = work / 'primitive-owners-library'
        prepared = checked(
            'prepare primitive owners Activity',
            prepare_mixed(launcher, good_apk, library),
        )
        paths = installed_paths(combined(prepared), library)
        if (paths['payload'] / 'base.apk').read_bytes() != good_apk.read_bytes():
            die('installed base.apk differs from original')
        assert_run(launcher, library, True, 'good')

        sentinel_data = b'harness-owned primitive owners save sentinel'
        sentinel = paths['save'] / 'primitive-owners-sentinel.txt'
        sentinel.write_bytes(sentinel_data)
        payload_before = tree_digest(paths['payload'])
        save_before = tree_digest(paths['save'])
        base_before = (paths['payload'] / 'base.apk').read_bytes()

        force_refusal(
            launcher, missing_apk, library, paths, sentinel, sentinel_data,
            payload_before, save_before, base_before,
            'forced missing beta owner export', (MISSING_REASON,),
        )

        changed_import = import_installed(
            launcher, changed_apk, library, True)
        checked('force import changed native', changed_import)
        if (paths['payload'] / 'base.apk').read_bytes() != changed_apk.read_bytes():
            die('force import did not install exact changed APK')
        if (tree_digest(paths['save']) != save_before
                or sentinel.read_bytes() != sentinel_data):
            die('changed force import did not preserve save data')
        assert_run(launcher, library, False, 'changed native')

if __name__ == '__main__':
    main()
