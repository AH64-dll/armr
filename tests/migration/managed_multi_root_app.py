#!/usr/bin/env python3
'''Real D8+NDK acceptance for two explicit JNI roots over three DSOs.'''
import argparse
import os
import re
import runpy
import shutil
import tempfile
import zipfile
import xml.etree.ElementTree as ET
from pathlib import Path

from managed_multi_dso_app import elf_dynamic, elf_dynsym, strong_undefined_symbol, defined_symbol
from auto_mixed_library import (
    ROOT, checked, combined, invoke, summary_fields, guest_log_lines,
    library_env, installed_paths, tree_digest, prepare_mixed, import_installed,
)

PACKAGE = 'dev.armr.multiroot'
CLASS = 'MultiRootActivity'
TAG = 'ARMR_MULTIROOT'
ROOT_A = 'armr_root_a'
ROOT_B = 'armr_root_b'
DEP = 'armr_shared'
SONAME_DEP = 'libarmr_shared.so'
SONAME_A = 'libarmr_root_a.so'
SONAME_B = 'libarmr_root_b.so'
JNI_SET = f'Java_{PACKAGE.replace(".", "_")}_{CLASS}_set'
JNI_ADD = f'Java_{PACKAGE.replace(".", "_")}_{CLASS}_add'
MESSAGE = 'set=5 add=8 add=12'
UPD_MESSAGE = 'set=5 add=108 add=212'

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


def die(message, text=None):
    raise SystemExit(message if text is None else message + '\n' + text)


def make_java(second=8, third=12, message=MESSAGE, mode='good'):
    if mode == 'early':
        loads = (
            f'System.loadLibrary("{ROOT_A}");\n'
            '        int early = set(5);\n'
            f'        System.loadLibrary("{ROOT_B}");'
        )
    elif mode == 'wrong':
        loads = (
            f'System.loadLibrary("{ROOT_A}");\n'
            '        System.loadLibrary("armr_wrong");'
        )
    elif mode == 'partial_finish':
        loads = f'System.loadLibrary("{ROOT_A}");'
    elif mode == 'reverse':
        loads = (f'System.loadLibrary("{ROOT_B}");\n'
                 f'        System.loadLibrary("{ROOT_B}");\n'
                 f'        System.loadLibrary("{ROOT_A}");')
    else:
        loads = (
            f'System.loadLibrary("{ROOT_A}");\n'
            f'        System.loadLibrary("{ROOT_B}");'
        )
    calls = "" if mode in ('partial_finish','both_no_calls') else f'''
        int first = set(5);
        int second = add(3);
        int third = add(4);
        if (first == 5 && second == {second} && third == {third}) {{
            Log.i("{TAG}", "{message}");
        }}
    '''
    return f'''package {PACKAGE};
import android.app.Activity;
import android.os.Bundle;
import android.util.Log;
public final class {CLASS} extends Activity {{
    private static native int set(int value);
    private static native int add(int value);
    @Override protected void onCreate(Bundle state) {{
        super.onCreate(state);
        {loads}
        {calls}
        finish();
    }}
}}
'''


SHARED_SOURCE = '''static int state = 0;
#ifndef SHARED_BIAS
#define SHARED_BIAS 0
#endif
extern "C" int armr_shared_set(int value) {
    state += value; // first result detects stale state across a fresh process
    return state;
}
extern "C" int armr_shared_add(int value) {
    state = state + value + SHARED_BIAS;
    return state;
}
'''

ROOT_A_SOURCE = f'''extern "C" int armr_shared_set(int);
extern "C" int {JNI_SET}(void*, void*, int value) {{
    return armr_shared_set(value);
}}
'''

ROOT_B_SOURCE = f'''extern "C" int armr_shared_add(int);
extern "C" int {JNI_ADD}(void*, void*, int value) {{
    return armr_shared_add(value);
}}
'''

# Ambiguity lives in the already needed shared DSO; neither root alone
# exports the entire declaration list, so this tests the new partition.
DUP_DEP_SOURCE = SHARED_SOURCE + f'''
extern "C" int {JNI_ADD}(void*, void*, int value) {{
    return value - 99;
}}
'''

# The earlier sorted root exports a symbol NOT in B's dependency scope.
# Legacy global ready-order lookup could have bound B's import to A.
CROSS_A_SOURCE = ROOT_A_SOURCE + '''extern "C" int armr_root_a_only(int value) {
    return value + 1;
}
'''
CROSS_B_SOURCE = f'''extern "C" int armr_shared_add(int);
extern "C" int armr_root_a_only(int);
extern "C" int {JNI_ADD}(void*, void*, int value) {{
    return armr_shared_add(armr_root_a_only(value));
}}
'''

EXTRA_SOURCE = '''extern "C" int armr_extra_marker() {
    return 1;
}
'''


def compile_java(d8_classpath, work, slug, source):
    base = work / f'java-{slug}'
    java_root = base / 'src'
    files = dict(JAVA_STUBS)
    files[PACKAGE.replace('.', '/') + '/' + CLASS + '.java'] = source
    paths = []
    for name, text in files.items():
        path = java_root / name
        path.parent.mkdir(parents=True, exist_ok=True)
        path.write_text(text, encoding='utf-8')
        paths.append(path)
    classes = base / 'classes'
    classes.mkdir(parents=True)
    compiler = (['javac'] if shutil.which('javac')
                else ['java', '-m', 'jdk.compiler/com.sun.tools.javac.Main'])
    checked(f'javac {slug}', invoke([
        *compiler, '-source', '8', '-target', '8', '-Xlint:-options', '-g:none',
        '-d', str(classes), *map(str, paths),
    ]))
    dex_dir = base / 'dex'
    dex_dir.mkdir()
    owned = classes / PACKAGE.replace('.', '/')
    class_files = sorted(owned.glob('*.class'))
    if not class_files:
        die(f'javac {slug} produced no owned class')
    checked(f'D8 {slug}', invoke([
        'java', '-cp', str(d8_classpath), 'com.android.tools.r8.D8',
        '--release', '--min-api', '21', '--no-desugaring',
        '--output', str(dex_dir), *map(str, class_files),
    ]))
    dex = dex_dir / 'classes.dex'
    if not dex.is_file():
        die(f'D8 {slug} produced no classes.dex')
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


def compile_native(tool, source, output, soname, defines=(), links=(),
                   require_defined=True):
    output.parent.mkdir(parents=True, exist_ok=True)
    src = output.with_suffix('.cpp')
    src.write_text(source, encoding='utf-8')
    argv = [
        str(tool),
        '--target=aarch64-linux-android24',
        '-std=c++17', '-O2', '-Wall', '-Wextra', '-Werror',
        '-fno-exceptions', '-fno-rtti', '-nostdlib', '-shared', '-fPIC',
        '-fno-stack-protector', '-fno-unwind-tables',
        '-fno-asynchronous-unwind-tables', '-Wl,--hash-style=sysv',
        *(['-Wl,--no-undefined'] if require_defined else []),
        f'-Wl,-soname,{soname}', *defines, str(src), *links,
        '-o', str(output),
    ]
    checked(f'compile {output.name}', invoke(argv))
    return output


def build_apk(path, manifest, dex, libraries):
    members = [('AndroidManifest.xml', manifest), ('classes.dex', dex)]
    for name, payload in libraries:
        if not name or name in ('.', '..') or Path(name).name != name:
            die(f'non-canonical library member {name!r}')
        members.append((f'lib/arm64-v8a/{name}', payload))
    with zipfile.ZipFile(path, 'x', allowZip64=False,
                         compression=zipfile.ZIP_DEFLATED) as out:
        for name, payload in members:
            info = zipfile.ZipInfo(name, (2000, 1, 1, 0, 0, 0))
            info.create_system = 3
            info.external_attr = 0o100644 << 16
            info.compress_type = zipfile.ZIP_DEFLATED
            out.writestr(info, payload)


def assert_run(runner, library, message, label, loads=2):
    result = invoke(
        [str(runner), 'run', 'app', '--wait', '--trusted-owned-mixed-apk'],
        env=library_env(library),
    )
    checked(f'{label} run', result)
    text = combined(result)
    fields, line = summary_fields(text)
    expected = {
        'package': PACKAGE,
        'logical': ROOT_A,
        'native_calls': '3',
        'finished': 'true',
        'sessions_opened': '1',
        'load_requests_ok': str(loads),
        'native_roots': '2',
        'guest_logs': '1',
    }
    for key, want in expected.items():
        if fields.get(key) != want:
            die(f'{label}: summary field {key} expected {want!r}, '
                f'got {fields.get(key)!r}', text)
    marker = f'guest_log tag="{TAG}" message="{message}"'
    logs = guest_log_lines(text)
    if logs != [marker]:
        die(f'{label}: expected guest marker {marker!r}, got {logs!r}', text)
    print(f'{label}: {line}')


def assert_prepare_refused(launcher, apk, work, slug, label, reason):
    library = work / f'refused-{slug}'
    result = prepare_mixed(launcher, apk, library)
    text = combined(result)
    if result.returncode == 0:
        die(f'{label}: invalid APK accepted during prepare', text)
    if library.exists():
        die(f'{label}: refusal created a staged library', text)
    if not re.search(reason, text, re.I):
        die(f'{label}: incorrect admission diagnostic', text)
    print(f'{label}: refused before staging')


def assert_run_refused(launcher, library, label, reason=None):
    result = invoke(
        [str(launcher), 'run', 'app', '--wait', '--trusted-owned-mixed-apk'],
        env=library_env(library),
    )
    text = combined(result)
    if guest_log_lines(text) or f'tag="{TAG}"' in text:
        die(f'{label}: unexpected guest marker', text)
    if result.returncode == 0:
        die(f'{label}: run falsely succeeded', text)
    if any('ARMR_OWNED_MIXED_RUN observed' in line for line in text.splitlines()):
        die(f'{label}: unexpected success summary', text)
    if reason and not re.search(reason, text, re.I):
        die(f'{label}: missing refusal diagnostic', text)
    print(f'{label}: refused')


def snapshot(paths, sentinel):
    return {
        'apk': (Path(paths['payload']) / 'base.apk').read_bytes(),
        'payload': tree_digest(Path(paths['payload'])),
        'save': tree_digest(Path(paths['save'])),
        'sentinel': sentinel.read_bytes(),
    }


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
        manifest = build_manifest()
        dex_good = compile_java(d8_classpath, work, 'good', make_java())
        dex_updated = compile_java(
            d8_classpath, work, 'updated',
            make_java(108, 212, UPD_MESSAGE),
        )
        dex_early = compile_java(
            d8_classpath, work, 'early', make_java(mode='early'))
        dex_wrong = compile_java(
            d8_classpath, work, 'wrong', make_java(mode='wrong'))
        dex_reverse = compile_java(d8_classpath,work,'reverse',make_java(mode='reverse'))
        dex_partial = compile_java(d8_classpath,work,'partial_finish',make_java(mode='partial_finish'))
        dex_no_calls = compile_java(d8_classpath,work,'both_no_calls',make_java(mode='both_no_calls'))

        binaries = work / 'binaries'
        shared = compile_native(
            native, SHARED_SOURCE, binaries / 'shared.so', SONAME_DEP)
        shared_updated = compile_native(
            native, SHARED_SOURCE, binaries / 'shared_updated.so', SONAME_DEP,
            defines=['-DSHARED_BIAS=100'])
        root_a = compile_native(
            native, ROOT_A_SOURCE, binaries / 'root_a.so', SONAME_A,
            links=[str(shared)])
        root_b = compile_native(
            native, ROOT_B_SOURCE, binaries / 'root_b.so', SONAME_B,
            links=[str(shared)])
        dup_dep = compile_native(native,DUP_DEP_SOURCE,binaries/'dup_dep.so',SONAME_DEP)
        cross_a = compile_native(native,CROSS_A_SOURCE,binaries/'cross_a.so',SONAME_A,links=[str(shared)])
        cross_b = compile_native(native,CROSS_B_SOURCE,binaries/'cross_b.so',SONAME_B,
                                 links=[str(shared)],require_defined=False)
        dependent_b = compile_native(native,CROSS_B_SOURCE,binaries/'dependent_b.so',SONAME_B,
                                     links=[str(shared),str(cross_a)])
        readelf=native.parent/('llvm-readelf.exe' if os.name=='nt' else 'llvm-readelf')
        if not readelf.is_file():
            die('NDK llvm-readelf unavailable')
        for image in (root_a,root_b,cross_a,cross_b):
            needed, _ = elf_dynamic(readelf,image)
            if needed != [SONAME_DEP]:
                die(f'{image.name}: incorrect real DT_NEEDED scope {needed}')
        if not defined_symbol(elf_dynsym(readelf,cross_a),'armr_root_a_only') or not strong_undefined_symbol(elf_dynsym(readelf,cross_b),'armr_root_a_only'):
            die('Cross-root control lacks its real earlier-export/later-unresolved symbol')
        if set(elf_dynamic(readelf,dependent_b)[0]) != {SONAME_DEP,SONAME_A}:
            die('Dependent-root control lacks real root DT_NEEDED')
        extra = compile_native(
            native, EXTRA_SOURCE, binaries / 'extra.so', 'libarmr_extra.so')

        def triple(dep, a, b):
            return [
                (SONAME_DEP, dep.read_bytes()),
                (SONAME_A, a.read_bytes()),
                (SONAME_B, b.read_bytes()),
            ]

        apk_dir = work / 'apk'
        apk_dir.mkdir()
        good_apk = apk_dir / 'good.apk'
        updated_apk = apk_dir / 'updated.apk'
        dup_apk = apk_dir / 'duplicate.apk'
        missing_dep_apk = apk_dir / 'missing-dep.apk'
        missing_root_apk = apk_dir / 'missing-root.apk'
        extra_apk = apk_dir / 'extra.apk'
        cross_apk = apk_dir / 'cross.apk'
        early_apk = apk_dir / 'early.apk'
        wrong_apk = apk_dir / 'wrong.apk'
        reverse_apk=apk_dir/'reverse.apk'
        dependent_apk=apk_dir/'dependent.apk'
        partial_apk=apk_dir/'partial.apk'
        no_calls_apk=apk_dir/'no-calls.apk'
        build_apk(good_apk, manifest, dex_good, triple(shared, root_a, root_b))
        build_apk(updated_apk, manifest, dex_updated,
                  triple(shared_updated, root_a, root_b))
        build_apk(dup_apk, manifest, dex_good, triple(dup_dep, root_a, root_b))
        build_apk(missing_dep_apk, manifest, dex_good, [
            (SONAME_A, root_a.read_bytes()),
            (SONAME_B, root_b.read_bytes()),
        ])
        build_apk(missing_root_apk, manifest, dex_good, [
            (SONAME_DEP, shared.read_bytes()),
            (SONAME_A, root_a.read_bytes()),
        ])
        build_apk(extra_apk, manifest, dex_good,
                  triple(shared, root_a, root_b)
                  + [('libarmr_extra.so', extra.read_bytes())])
        build_apk(cross_apk, manifest, dex_good,
                  triple(shared, cross_a, cross_b))
        build_apk(early_apk, manifest, dex_early,
                  triple(shared, root_a, root_b))
        build_apk(wrong_apk, manifest, dex_wrong,
                  triple(shared, root_a, root_b))
        build_apk(reverse_apk,manifest,dex_reverse,triple(shared,root_a,root_b))
        build_apk(dependent_apk,manifest,dex_good,triple(shared,cross_a,dependent_b))
        build_apk(partial_apk,manifest,dex_partial,triple(shared,root_a,root_b))
        build_apk(no_calls_apk,manifest,dex_no_calls,triple(shared,root_a,root_b))

        library = work / 'library'
        prepared = prepare_mixed(launcher, good_apk, library)
        checked('prepare good multi-root APK', prepared)
        paths = installed_paths(combined(prepared), library)
        payload = Path(paths['payload'])
        save = Path(paths['save'])
        save.mkdir(parents=True, exist_ok=True)
        sentinel = save / 'armr_multiroot_sentinel.bin'
        sentinel_data = b'multi-root save sentinel\x00\xff'
        sentinel.write_bytes(sentinel_data)

        assert_run(launcher, library, MESSAGE, 'good run')
        assert_run(launcher, library, MESSAGE, 'good run fresh restart')

        before = snapshot(paths, sentinel)
        negatives=[
            (dup_apk,'duplicate','ambiguous duplicate exact export',r'ambiguous|invalid'),
            (missing_dep_apk,'missing-dep','missing dependency',r'missing|dependency'),
            (missing_root_apk,'missing-root','missing root/export',r'no root library with all exact static JNI exports|missing'),
            (extra_apk,'extra','unreachable extra DSO',r'unreachable|dependency'),
            (cross_apk,'cross','later root imports earlier unrelated export',r'unresolved imports|relocations'),
            (dependent_apk,'dependent','root depends on other root',r'dependent roots|dependency graph|missing|cyclic'),
        ]
        for apk,slug,label,reason in negatives:
            assert_prepare_refused(launcher,apk,work,slug,label,reason)
            refused=import_installed(launcher,apk,library,True)
            if refused.returncode==0 or not re.search(reason,combined(refused),re.I):
                die(f'{label}: forced invalid update accepted or wrong diagnostic',combined(refused))
            if snapshot(paths,sentinel)!=before:
                die(f'{label}: refused forced update changed installed library or saves')
            print(f'{label}: forced update refused, payload and save byte-identical')

        assert_run(launcher, library, MESSAGE, 'post-refusal good run')
        save_before = tree_digest(save)
        updated = import_installed(launcher, updated_apk, library, True)
        checked('forced update with changed shared dependency', updated)
        if sentinel.read_bytes() != sentinel_data:
            die('successful forced update changed save sentinel')
        if tree_digest(save) != save_before:
            die('successful forced update changed save data')
        installed_apk = payload / 'base.apk'
        if installed_apk.read_bytes() != updated_apk.read_bytes():
            die('successful forced update did not install updated APK')
        with zipfile.ZipFile(installed_apk, 'r') as archive:
            if archive.read(f'lib/arm64-v8a/{SONAME_DEP}') != shared_updated.read_bytes():
                die('successful forced update did not replace shared dependency')
        print('forced update: changed dependency installed; saves preserved')
        assert_run(launcher, library, UPD_MESSAGE, 'updated dependency run')

        reverse_library=work/'reverse-library'
        checked('prepare reverse order',prepare_mixed(launcher,reverse_apk,reverse_library))
        assert_run(launcher,reverse_library,MESSAGE,'reverse and duplicate load order',loads=3)

        early_library=work/'early-library'
        checked('prepare early-call graph',prepare_mixed(launcher,early_apk,early_library))
        assert_run_refused(launcher,early_library,'early native call before second load',
                           r'native call before all declared root libraries were loaded')
        wrong_library=work/'wrong-library'
        checked('prepare wrong-request graph',prepare_mixed(launcher,wrong_apk,wrong_library))
        assert_run_refused(launcher,wrong_library,'wrong logical load request',r'unexpected native library')
        for apk,label in [(partial_apk,'partial finish'),(no_calls_apk,'both loads but no call')]:
            dest=work/('runtime-refused-'+apk.stem)
            checked(label+' prepare',prepare_mixed(launcher,apk,dest))
            assert_run_refused(launcher,dest,label,r'did not open one shared native session and execute native calls')


if __name__ == '__main__':
    main()
