#!/usr/bin/env python3
'''Compile and launch a real two-DSO ARM64 JNI Activity from source-only APKs.'''
import argparse
from pathlib import Path
import runpy
import re
import struct
import tempfile
import zipfile

import managed_multi_native_app as base
from auto_mixed_library import (
    ROOT, checked, combined, invoke, installed_paths,
    tree_digest, prepare_mixed, import_installed,
)

DEP_SONAME = 'libarmr_graphdep.so'
UNKNOWN_SONAME = 'libarmr_unknown.so'
EXTRA_SONAME = 'libarmr_extra.so'

DEP_SOURCE = '''#ifdef DEP_CONSTRUCTOR
static volatile int state = 0;
#else
static int state = 0;
#endif
#ifndef ADD_BIAS
#define ADD_BIAS 0
#endif
extern "C" int armr_graphdep_set(int value) {
    state = value;
    return state;
}
#ifdef DEP_UNRESOLVED
extern "C" int armr_unprovided_function(int value);
#endif
extern "C" int armr_graphdep_add(int value) {
#ifdef DEP_UNRESOLVED
    value = armr_unprovided_function(value);
#endif
    state = state + value + ADD_BIAS;
    return state;
}
#ifdef DEP_CONSTRUCTOR
__attribute__((constructor)) static void armr_graphdep_constructor() {
    state = 424242;
}
#endif
#ifdef DEP_HOOK
extern "C" int JNI_OnLoad(void*, void*) {
    return 0;
}
#endif
'''.replace('@SET@', base.JNI_SET).replace('@ADD@', base.JNI_ADD)

ROOT_SOURCE = '''extern "C" int armr_graphdep_set(int value);
extern "C" int armr_graphdep_add(int value);
extern "C" int @SET@(void*, void*, int value) {
    return armr_graphdep_set(value);
}
#ifndef MISSING_ROOT_ADD
extern "C" int @ADD@(void*, void*, int value) {
    return armr_graphdep_add(value);
}
#endif
'''.replace('@SET@', base.JNI_SET).replace('@ADD@', base.JNI_ADD)

SELF_ROOT_SOURCE = '''static int state = 0;
extern "C" int @SET@(void*, void*, int value) {
    state = value;
    return state;
}
extern "C" int @ADD@(void*, void*, int value) {
    state = state + value;
    return state;
}
'''.replace('@SET@', base.JNI_SET).replace('@ADD@', base.JNI_ADD)

EXTRA_SOURCE = '''extern "C" int armr_extra_marker() {
    return 1;
}
'''


def die(message, text=None):
    raise SystemExit(message if text is None else message + '\n' + text)


def compile_native(tool, source, output, soname, defines=(), links=(), require_defined=True):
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
        *(['-Wl,--no-undefined'] if require_defined else []),
        f'-Wl,-soname,{soname}',
        *defines,
        str(source),
        *links,
        '-o',
        str(output),
    ]
    checked(f'compile {output.name}', invoke(argv))
    return output


def elf_dynamic_metadata(path):
    data = Path(path).read_bytes()
    if len(data) < 64 or data[:4] != bytes((127, 69, 76, 70)) or data[4] != 2 or data[5] != 1:
        die(f'not a little-endian ELF64 file: {path}')
    e_type, machine = struct.unpack_from('<HH', data, 16)
    if e_type != 3 or machine != 183:
        die(f'not an AArch64 ET_DYN fixture: {path}')
    phoff, = struct.unpack_from('<Q', data, 0x20)
    phentsize, phnum = struct.unpack_from('<HH', data, 0x36)
    if phentsize < 56 or phoff + phentsize * phnum > len(data):
        die(f'invalid ELF program header table: {path}')
    dynamic = None
    for index in range(phnum):
        offset = phoff + index * phentsize
        p_type, _, p_offset, _, _, p_filesz, _, _ = struct.unpack_from(
            '<IIQQQQQQ', data, offset)
        if p_offset + p_filesz > len(data):
            die(f'out-of-bounds ELF segment: {path}')
        if p_type == 2:
            if dynamic is not None or p_filesz % 16:
                die(f'invalid ELF PT_DYNAMIC: {path}')
            dynamic = (p_offset, p_filesz)
    if dynamic is None:
        die(f'ELF has no PT_DYNAMIC: {path}')
    names = {
        12: 'INIT', 13: 'FINI', 25: 'INIT_ARRAY', 26: 'FINI_ARRAY',
        27: 'INIT_ARRAYSZ', 28: 'FINI_ARRAYSZ',
    }
    result = {name: 0 for name in names.values()}
    d_offset, d_size = dynamic
    limit = d_offset + d_size
    offset = d_offset
    while offset + 16 <= limit:
        tag, value = struct.unpack_from('<qQ', data, offset)
        offset += 16
        if tag == 0:
            return result
        name = names.get(tag)
        if name is not None:
            result[name] = value
    die(f'ELF PT_DYNAMIC lacks a terminator: {path}')


def readelf_text(tool, *args):
    return checked('llvm-readelf ' + ' '.join(map(str, args)),
                   invoke([str(tool), *map(str, args)])).stdout


def bracket_value(line):
    start = line.find('[')
    end = line.find(']', start + 1) if start != -1 else -1
    if start == -1 or end == -1:
        return None
    return line[start + 1:end].strip()


def elf_dynamic(tool, path):
    needed = []
    sonames = []
    for line in readelf_text(tool, '--dynamic', '--wide', path).splitlines():
        if 'NEEDED' in line and 'Shared library:' in line:
            value = bracket_value(line)
            if value:
                needed.append(value)
        if 'SONAME' in line and 'Library soname:' in line:
            value = bracket_value(line)
            if value:
                sonames.append(value)
    return needed, sonames


def elf_dynsym(tool, path):
    table = {}
    for line in readelf_text(tool, '--dyn-syms', '--wide', path).splitlines():
        parts = line.split()
        if (len(parts) >= 8 and parts[0].endswith(':')
                and parts[0][:-1].isdigit()):
            table.setdefault(parts[7], []).append((parts[4], parts[6]))
    return table


def defined_symbol(table, name):
    return any(bind != 'LOCAL' and ndx != 'UND'
               for bind, ndx in table.get(name, ()))


def strong_undefined_symbol(table, name):
    return any(bind == 'GLOBAL' and ndx == 'UND'
               for bind, ndx in table.get(name, ()))


def build_apk(path, manifest, dex, libraries):
    members = [
        ('AndroidManifest.xml', manifest),
        ('classes.dex', dex),
    ]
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


def apk_dsos(path):
    with zipfile.ZipFile(path, 'r') as archive:
        return (
            archive.read(f'lib/arm64-v8a/{base.SONAME}'),
            archive.read(f'lib/arm64-v8a/{DEP_SONAME}'),
        )


def installed_dsos(paths):
    return apk_dsos(paths['payload'] / 'base.apk')


def snapshot(paths):
    root, dep = installed_dsos(paths)
    return {
        'apk': (paths['payload'] / 'base.apk').read_bytes(),
        'root': root,
        'dep': dep,
        'payload': tree_digest(paths['payload']),
        'save': tree_digest(paths['save']),
    }


def assert_refused_before_stage(launcher, apk, work, slug, label, reason):
    library = work / f'refused-{slug}'
    result = prepare_mixed(launcher, apk, library)
    if result.returncode == 0:
        die(f'{label}: invalid APK was accepted during prepare',
            combined(result))
    if library.exists():
        die(f'{label}: refusal created a staged library', combined(result))
    if not re.search(reason, combined(result), re.I):
        die(f'{label}: incorrect admission diagnostic', combined(result))
    print(f'{label}: refused before staging')


def assert_force_refused_preserves(launcher, apk, library, paths, before,
                                   sentinel, sentinel_data, label, reason):
    result = import_installed(launcher, apk, library, True)
    if result.returncode == 0:
        die(f'{label}: invalid APK was accepted by forced import',
            combined(result))
    if not re.search(reason, combined(result), re.I):
        die(f'{label}: incorrect forced-import diagnostic', combined(result))
    payload = paths['payload']
    save = paths['save']
    if (payload / 'base.apk').read_bytes() != before['apk']:
        die(f'{label}: refused forced import changed installed APK')
    root, dep = installed_dsos(paths)
    if root != before['root'] or dep != before['dep']:
        die(f'{label}: refused forced import changed root or dependency')
    if tree_digest(payload) != before['payload']:
        die(f'{label}: refused forced import changed payload files')
    if tree_digest(save) != before['save']:
        die(f'{label}: refused forced import changed save data')
    if sentinel.read_bytes() != sentinel_data:
        die(f'{label}: refused forced import changed save sentinel')
    print(f'{label}: forced import refused; root, dependency, '
          'payload and save retained')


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
        dex = base.compile_java(d8_classpath, work)
        manifest = base.build_manifest()
        dep_source = work / 'graphdep.cpp'
        dep_source.write_text(DEP_SOURCE, encoding='utf-8')
        root_source = work / 'root.cpp'
        root_source.write_text(ROOT_SOURCE, encoding='utf-8')
        self_root_source = work / 'self_root.cpp'
        self_root_source.write_text(SELF_ROOT_SOURCE, encoding='utf-8')
        extra_source = work / 'extra.cpp'
        extra_source.write_text(EXTRA_SOURCE, encoding='utf-8')
        legacy_ctor_source = work / 'legacy_ctor.cpp'
        legacy_text = DEP_SOURCE.replace('''#ifdef DEP_CONSTRUCTOR
static volatile int state = 0;
#else
static int state = 0;
#endif
''', '''static int state = 0;
''')
        if legacy_text == DEP_SOURCE:
            die('could not derive optimized constructor control source')
        legacy_ctor_source.write_text(legacy_text, encoding='utf-8')

        dep_elf = compile_native(
            native, dep_source, work / 'libarmr_graphdep.so', DEP_SONAME)
        root_elf = compile_native(
            native, root_source, work / 'libarmr_multinative.so', base.SONAME,
            links=('-Wl,--no-as-needed', str(dep_elf.resolve(strict=True))),
        )
        changed_dep = compile_native(
            native, dep_source, work / 'changed_dep.so', DEP_SONAME,
            defines=('-DADD_BIAS=1',),
        )
        legacy_ctor_dep = compile_native(
            native, legacy_ctor_source, work / 'legacy_ctor_dep.so', DEP_SONAME,
            defines=('-DDEP_CONSTRUCTOR',),
        )
        ctor_dep = compile_native(
            native, dep_source, work / 'ctor_dep.so', DEP_SONAME,
            defines=('-DDEP_CONSTRUCTOR',),
        )
        legacy_ctor_meta = elf_dynamic_metadata(legacy_ctor_dep)
        ctor_meta = elf_dynamic_metadata(ctor_dep)
        print('DEP_CONSTRUCTOR ELF proof (original optimized control):',
              legacy_ctor_meta, flush=True)
        print('DEP_CONSTRUCTOR ELF proof (corrected volatile ctor):',
              ctor_meta, flush=True)
        if not (ctor_meta['INIT'] or
                (ctor_meta['INIT_ARRAY'] and ctor_meta['INIT_ARRAYSZ'] >= 8
                 and ctor_meta['INIT_ARRAYSZ'] % 8 == 0)):
            die('corrected constructor has no nonempty ELF init metadata: '
                + repr(ctor_meta))
        hook_dep = compile_native(
            native, dep_source, work / 'hook_dep.so', DEP_SONAME,
            defines=('-DDEP_HOOK',),
        )
        # A legitimate linked pair with a reciprocal DT_NEEDED edge, and a
        # graph with one unresolved strong relocation (no external dependency).
        cycle_dep = compile_native(
            native, dep_source, work / 'cycle_dep.so', DEP_SONAME,
            links=('-Wl,--no-as-needed', str(root_elf.resolve(strict=True))),
        )
        unresolved_dep = compile_native(
            native, dep_source, work / 'unresolved_dep.so', DEP_SONAME,
            defines=('-DDEP_UNRESOLVED',), require_defined=False,
        )
        unknown_dep = compile_native(
            native, dep_source, work / 'libarmr_unknown.so', UNKNOWN_SONAME)
        unknown_root = compile_native(
            native, root_source, work / 'unknown_root.so', base.SONAME,
            links=('-Wl,--no-as-needed',
                   str(unknown_dep.resolve(strict=True))),
        )
        missing_export_root = compile_native(
            native, root_source, work / 'missing_export_root.so', base.SONAME,
            defines=('-DMISSING_ROOT_ADD',),
            links=('-Wl,--no-as-needed', str(dep_elf.resolve(strict=True))),
        )
        disconnected_root = compile_native(
            native, self_root_source, work / 'disconnected_root.so',
            base.SONAME,
        )
        extra_elf = compile_native(
            native, extra_source, work / 'libarmr_extra.so', EXTRA_SONAME)

        readelf_candidates = [
            native.with_name('llvm-readelf.exe'
                             if native.name.lower().endswith('.exe')
                             else 'llvm-readelf'),
            native.with_name('llvm-readelf.exe'),
            native.with_name('llvm-readelf'),
        ]
        readelf = next(
            (path for path in readelf_candidates if path.is_file()), None)
        if readelf is None:
            die(f'installed sibling llvm-readelf not found next to {native}')

        root_needed, root_sonames = elf_dynamic(readelf, root_elf)
        dep_needed, dep_sonames = elf_dynamic(readelf, dep_elf)
        changed_needed, changed_sonames = elf_dynamic(readelf, changed_dep)
        cycle_needed, cycle_sonames = elf_dynamic(readelf, cycle_dep)
        unknown_dep_sonames = elf_dynamic(readelf, unknown_dep)[1]
        unknown_root_needed = elf_dynamic(readelf, unknown_root)[0]
        missing_needed, missing_sonames = elf_dynamic(
            readelf, missing_export_root)
        disconnected_sonames = elf_dynamic(readelf, disconnected_root)[1]

        if root_needed != [DEP_SONAME] or root_sonames != [base.SONAME]:
            die(f'good root dynamic identity is wrong: '
                f'{root_sonames}/{root_needed}')
        if (dep_needed or changed_needed
                or dep_sonames != [DEP_SONAME]
                or changed_sonames != [DEP_SONAME]):
            die('good/changed dependency dynamic identity is wrong')
        if (base.SONAME not in cycle_needed
                or cycle_sonames != [DEP_SONAME]):
            die(f'cycle dependency lacks reciprocal DT_NEEDED: '
                f'{cycle_sonames}/{cycle_needed}')
        if (UNKNOWN_SONAME not in unknown_root_needed
                or unknown_dep_sonames != [UNKNOWN_SONAME]):
            die(f'unknown dependency fixture is wrong: '
                f'{unknown_dep_sonames}/{unknown_root_needed}')
        if (DEP_SONAME not in missing_needed
                or missing_sonames != [base.SONAME]
                or disconnected_sonames != [base.SONAME]):
            die('missing export or duplicate root fixture SONAME/needed is wrong')

        root_syms = elf_dynsym(readelf, root_elf)
        good_dep_syms = elf_dynsym(readelf, dep_elf)
        hook_syms = elf_dynsym(readelf, hook_dep)
        unresolved_syms = elf_dynsym(readelf, unresolved_dep)
        missing_syms = elf_dynsym(readelf, missing_export_root)
        disconnected_syms = elf_dynsym(readelf, disconnected_root)

        if not strong_undefined_symbol(
                unresolved_syms, 'armr_unprovided_function'):
            die('unresolved fixture lacks strong undefined symbol')
        if not defined_symbol(hook_syms, 'JNI_OnLoad'):
            die('hook dependency does not define JNI_OnLoad')
        if defined_symbol(good_dep_syms, 'JNI_OnLoad'):
            die('good dependency unexpectedly defines JNI_OnLoad')
        if not (defined_symbol(root_syms, base.JNI_SET)
                and defined_symbol(root_syms, base.JNI_ADD)):
            die('good root lacks JNI exports')
        if not (defined_symbol(missing_syms, base.JNI_SET)
                and not defined_symbol(missing_syms, base.JNI_ADD)):
            die('missing export fixture does not omit only JNI_ADD')
        if not (defined_symbol(disconnected_syms, base.JNI_SET)
                and defined_symbol(disconnected_syms, base.JNI_ADD)):
            die('duplicate root fixture lacks both JNI exports')

        print('Actual NDK ELF graph receipts: needed=', root_needed,
              'cycle_needed=', cycle_needed, 'unknown_root_needed=', unknown_root_needed,
              'strong undefined, JNI hook, missing/duplicate root exports verified',
              flush=True)
        root_bytes = root_elf.read_bytes()
        dep_bytes = dep_elf.read_bytes()
        changed_dep_bytes = changed_dep.read_bytes()
        good_apk = work / 'good.apk'
        changed_apk = work / 'changed.apk'
        missing_dep_apk = work / 'missing_dep.apk'
        ctor_apk = work / 'ctor.apk'
        hook_apk = work / 'hook.apk'
        unknown_apk = work / 'unknown.apk'
        disconnected_apk = work / 'disconnected.apk'
        extra_apk = work / 'extra.apk'
        missing_export_apk = work / 'missing_export.apk'
        ambiguous_apk = work / 'ambiguous.apk'
        cycle_apk = work / 'cycle.apk'
        unresolved_apk = work / 'unresolved.apk'

        build_apk(good_apk, manifest, dex, [
            (base.SONAME, root_bytes), (DEP_SONAME, dep_bytes),
        ])
        build_apk(changed_apk, manifest, dex, [
            (base.SONAME, root_bytes), (DEP_SONAME, changed_dep_bytes),
        ])
        build_apk(missing_dep_apk, manifest, dex, [
            (base.SONAME, root_bytes),
        ])
        build_apk(ctor_apk, manifest, dex, [
            (base.SONAME, root_bytes), (DEP_SONAME, ctor_dep.read_bytes()),
        ])
        build_apk(hook_apk, manifest, dex, [
            (base.SONAME, root_bytes), (DEP_SONAME, hook_dep.read_bytes()),
        ])
        build_apk(unknown_apk, manifest, dex, [
            (base.SONAME, unknown_root.read_bytes()),
            (DEP_SONAME, dep_bytes),
        ])
        build_apk(disconnected_apk, manifest, dex, [
            (base.SONAME, disconnected_root.read_bytes()),
            (DEP_SONAME, dep_bytes),
        ])
        build_apk(extra_apk, manifest, dex, [
            (base.SONAME, root_bytes), (DEP_SONAME, dep_bytes),
            (EXTRA_SONAME, extra_elf.read_bytes()),
        ])
        build_apk(missing_export_apk, manifest, dex, [
            (base.SONAME, missing_export_root.read_bytes()),
            (DEP_SONAME, dep_bytes),
        ])

        build_apk(ambiguous_apk, manifest, dex, [
            (base.SONAME, root_bytes), (DEP_SONAME, disconnected_root.read_bytes()),
        ])

        build_apk(cycle_apk, manifest, dex, [
            (base.SONAME, root_bytes), (DEP_SONAME, cycle_dep.read_bytes()),
        ])
        build_apk(unresolved_apk, manifest, dex, [
            (base.SONAME, root_bytes), (DEP_SONAME, unresolved_dep.read_bytes()),
        ])

        good_root, good_dep = apk_dsos(good_apk)
        changed_root, changed_dep_in_apk = apk_dsos(changed_apk)
        if (good_root != root_bytes or changed_root != root_bytes
                or good_root != changed_root):
            die('good/changed APKs do not carry exact identical root bytes')
        if (good_dep != dep_bytes or changed_dep_in_apk != changed_dep_bytes
                or good_dep == changed_dep_in_apk):
            die('good/changed APKs do not carry exact dependency bytes')

        invalid = [
            (missing_dep_apk, 'missing-dependency', 'missing dependency', r'declares external dependencies'),
            (ctor_apk, 'dependency-constructor', 'dependency constructor', r'unsupported hooks or initializers'),
            (hook_apk, 'dependency-hook', 'dependency hook', r'unsupported hooks or initializers'),
            (unknown_apk, 'unknown-dependency', 'unknown dependency', r'dependency graph has missing'),
            (disconnected_apk, 'disconnected-dependency', 'disconnected dependency', r'dependency graph has missing'),
            (extra_apk, 'extra-root-library', 'extra root library', r'dependency graph has missing'),
            (missing_export_apk, 'missing-root-export', 'missing root export', r'no root library with all exact static JNI exports'),
            (ambiguous_apk, 'ambiguous-root', 'ambiguous JNI root', r'exactly one ARM64 library root'),
            (cycle_apk, 'cycle', 'reciprocal dependency', r'dependency graph has missing'),
            (unresolved_apk, 'unresolved', 'strong unresolved relocation', r'unresolved imports or relocations'),
        ]
        for apk, slug, label, reason in invalid:
            assert_refused_before_stage(launcher, apk, work, slug, label, reason)

        library = work / 'two-dso-library'
        prepared = prepare_mixed(launcher, good_apk, library)
        checked('prepare two-DSO native', prepared)
        paths = installed_paths(combined(prepared), library)
        if (paths['payload'] / 'base.apk').read_bytes() != good_apk.read_bytes():
            die('installed base.apk differs from original good APK')
        installed_root, installed_dep = installed_dsos(paths)
        if installed_root != root_bytes or installed_dep != dep_bytes:
            die('installed root or dependency bytes differ from source build')
        base.assert_run(launcher, library, 3, 2, 1, True, 'good')

        sentinel_data = b'two-DSO managed save sentinel'
        sentinel = paths['save'] / 'multi-dso-sentinel.txt'
        sentinel.write_bytes(sentinel_data)
        before = snapshot(paths)

        for apk, slug, label, reason in invalid:
            assert_force_refused_preserves(
                launcher, apk, library, paths, before, sentinel,
                sentinel_data, f'forced {label}', reason,
            )

        changed_import = import_installed(launcher, changed_apk, library, True)
        checked('force import changed dependency', changed_import)
        if ((paths['payload'] / 'base.apk').read_bytes()
                != changed_apk.read_bytes()):
            die('force import did not install changed dependency APK bytes')
        changed_root_installed, changed_dep_installed = installed_dsos(paths)
        if changed_root_installed != before['root']:
            die('changed dependency import replaced root bytes')
        if changed_dep_installed != changed_dep_bytes:
            die('changed dependency import did not install exact dependency bytes')
        if sentinel.read_bytes() != sentinel_data:
            die('changed dependency import did not preserve save sentinel')
        base.assert_run(launcher, library, 3, 2, 0, False,
                        'changed dependency bias')


if __name__ == '__main__':
    main()
