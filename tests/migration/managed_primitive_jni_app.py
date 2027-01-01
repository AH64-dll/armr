#!/usr/bin/env python3
'''Compile and launch a real D8 Activity through descriptor-aware primitive JNI.'''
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

PACKAGE = 'dev.armr.primitive'
CLASS = 'PrimitiveActivity'
LIBRARY = 'armr_primitive'
SONAME = 'libarmr_primitive.so'
TAG = 'ARMR_PRIMITIVE'
MESSAGE = 'primitive bridge ok'
CALL_COUNT = 9
MISSING_REASON = 'no exact static JNI export'
UNSUPPORTED_REASON = 'unsupported static JNI signature'
UNSUPPORTED_DESCRIPTOR = '(Ljava/lang/Object;)Ljava/lang/Object;'

OWNER = PACKAGE.replace('.', '/')
JNI_PREFIX = f'Java_{OWNER.replace("/", "_")}_{CLASS}_'
METHODS = ('fixed', 'inspect', 'produce', 'combine', 'setWide', 'mutate', 'legacy', 'pair')
JNI = {name: JNI_PREFIX + name for name in METHODS}

JAVA_APP = '''package dev.armr.primitive;
import android.app.Activity;
import android.os.Bundle;
import android.util.Log;
public final class PrimitiveActivity extends Activity {
    private static native int fixed();
    private static native int inspect(long value);
    private static native long produce();
    private static native long combine(long value, int selector);
    private static native void setWide(long value);
    private static native void mutate();
    private static native int legacy(int value);
    private static native int pair(int left, int right);
@EXTRA@    @Override protected void onCreate(Bundle state) {
        super.onCreate(state);
        System.loadLibrary("armr_primitive");
        int fixed = fixed();
        int inspectedArgument = inspect(0x8000000000000001L);
        long produced = produce();
        long combined = combine(produced, 17);
        int inspectedCombined = inspect(combined);
        setWide(0x8000000100000002L);
        mutate();
        int legacyResult = legacy(0x11111111);
        int pairResult = pair(-19, 23);
        if (fixed == 0x10203040
                && inspectedArgument == 0x11223344
                && inspectedCombined == 0x55667788
                && legacyResult == 0x0BADF00D
                && pairResult == -123456789) {
            Log.i("ARMR_PRIMITIVE", "primitive bridge ok");
        }
        finish();
    }
}
'''

FORBIDDEN_DECLARATION = (
    '    private static native Object forbidden(Object value);\n'
)

NATIVE_SOURCE = '''static unsigned int mutated = 0;
extern "C" int @FIXED@(void*, void*) {
#ifdef BREAK_MARKER
    return 0;
#else
    return 0x10203040;
#endif
}
extern "C" int @INSPECT@(void*, void*, unsigned long long value) {
    if (value == 0x8000000000000001ULL) {
        return 0x11223344;
    }
    if (value == 0x8000000100000002ULL) {
        return 0x55667788;
    }
    return 0;
}
extern "C" unsigned long long @PRODUCE@(void*, void*) {
    return 0xFFFFFFFF0000002AULL;
}
#ifndef MISSING_COMBINE
extern "C" unsigned long long @COMBINE@(
        void*, void*, unsigned long long value, int selector) {
    if (value == 0xFFFFFFFF0000002AULL && selector == 17) {
        return 0x8000000100000002ULL;
    }
    return 0;
}
#endif
extern "C" void @SETWIDE@(void*, void*, unsigned long long value) {
    mutated = value == 0x8000000100000002ULL ? 0x5A5A5A59 : 0;
}
extern "C" void @MUTATE@(void*, void*) {
    ++mutated;
}
extern "C" int @LEGACY@(void*, void*, int value) {
    if (value == 0x11111111 && mutated == 0x5A5A5A5A) {
        return 0x0BADF00D;
    }
    return 0;
}
extern "C" int @PAIR@(void*, void*, int left, int right) {
    if (left == -19 && right == 23) {
        return -123456789;
    }
    return 0;
}
#ifdef UNSUPPORTED_REF
extern "C" void* @FORBIDDEN@(void*, void*, void*) {
    return 0;
}
#endif
'''
for name, symbol in JNI.items():
    NATIVE_SOURCE = NATIVE_SOURCE.replace('@' + name.upper() + '@', symbol)
NATIVE_SOURCE = NATIVE_SOURCE.replace('@FORBIDDEN@', JNI_PREFIX + 'forbidden')
assert all(symbol in NATIVE_SOURCE for symbol in JNI.values()), 'fixture source missing expected JNI export'

def die(message, text=None):
    if text is None:
        raise SystemExit(message)
    raise SystemExit(message + '\n' + text)

def compile_java(d8_classpath, work, include_forbidden):
    java_root = work / 'java'
    files = dict(base.JAVA_STUBS)
    extra = FORBIDDEN_DECLARATION if include_forbidden else ''
    source = JAVA_APP.replace('@EXTRA@', extra)
    files[OWNER + '/' + CLASS + '.java'] = source
    paths = []
    for name, text in files.items():
        path = java_root / name
        path.parent.mkdir(parents=True, exist_ok=True)
        path.write_text(text, encoding='utf-8')
        paths.append(path)
    classes = work / ('classes-forbidden' if include_forbidden else 'classes')
    classes.mkdir()
    compiler = (['javac'] if shutil.which('javac')
                else ['java', '-m', 'jdk.compiler/com.sun.tools.javac.Main'])
    checked('javac primitive Activity', invoke([
        *compiler, '-source', '8', '-target', '8', '-Xlint:-options', '-g:none',
        '-d', str(classes), *map(str, paths),
    ]))
    dex_dir = work / ('dex-forbidden' if include_forbidden else 'dex')
    dex_dir.mkdir()
    owned = classes / OWNER
    class_files = sorted(owned.glob('*.class'))
    if not class_files:
        die('javac produced no owned class')
    checked('D8 primitive Activity', invoke([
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
        dex = compile_java(d8_classpath, work, False)
        unsupported_dex = compile_java(d8_classpath, work, True)
        manifest = build_manifest()
        source = work / 'primitive_jni.cpp'
        source.write_text(NATIVE_SOURCE, encoding='utf-8')
        good_elf = compile_native(native, source, work / 'good.so', [])
        changed_elf = compile_native(native, source, work / 'changed.so',
                                     ['-DBREAK_MARKER'])
        missing_elf = compile_native(native, source, work / 'missing.so',
                                     ['-DMISSING_COMBINE'])
        forbidden_elf = compile_native(native, source, work / 'forbidden.so',
                                       ['-DUNSUPPORTED_REF'])
        if good_elf.read_bytes() == changed_elf.read_bytes():
            die('changed native build did not alter ELF bytes')
        good_apk = work / 'good.apk'
        changed_apk = work / 'changed.apk'
        missing_apk = work / 'missing.apk'
        forbidden_apk = work / 'forbidden.apk'
        build_apk(good_apk, manifest, dex, good_elf)
        build_apk(changed_apk, manifest, dex, changed_elf)
        build_apk(missing_apk, manifest, dex, missing_elf)
        build_apk(forbidden_apk, manifest, unsupported_dex, forbidden_elf)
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
        verify_symbols(native, missing_elf, [symbol for name, symbol in JNI.items() if name != 'combine'], 'missing-combine ELF')
        if JNI['combine'] in elf_defined_symbols(native, missing_elf):
            die('missing-export control still exports combine')
        verify_symbols(native, forbidden_elf,
                       list(JNI.values()) + [JNI_PREFIX + 'forbidden'],
                       'unsupported ELF')

        cold_refusal(launcher, missing_apk, work / 'cold-missing',
                     'cold missing export', (MISSING_REASON,))
        cold_refusal(
            launcher, forbidden_apk, work / 'cold-unsupported',
            'cold unsupported reference',
            (UNSUPPORTED_REASON, UNSUPPORTED_DESCRIPTOR),
        )

        library = work / 'primitive-library'
        prepared = checked(
            'prepare primitive Activity',
            prepare_mixed(launcher, good_apk, library),
        )
        paths = installed_paths(combined(prepared), library)
        if (paths['payload'] / 'base.apk').read_bytes() != good_apk.read_bytes():
            die('installed base.apk differs from original')
        assert_run(launcher, library, True, 'good')

        sentinel_data = b'harness-owned primitive JNI save sentinel'
        sentinel = paths['save'] / 'primitive-sentinel.txt'
        sentinel.write_bytes(sentinel_data)
        payload_before = tree_digest(paths['payload'])
        save_before = tree_digest(paths['save'])
        base_before = (paths['payload'] / 'base.apk').read_bytes()

        force_refusal(
            launcher, missing_apk, library, paths, sentinel, sentinel_data,
            payload_before, save_before, base_before,
            'forced missing export', (MISSING_REASON,),
        )
        force_refusal(
            launcher, forbidden_apk, library, paths, sentinel, sentinel_data,
            payload_before, save_before, base_before,
            'forced unsupported reference',
            (UNSUPPORTED_REASON, UNSUPPORTED_DESCRIPTOR),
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
