#!/usr/bin/env python3
"""Launch genuine separately compiled D8 classes across a real NDK DSO graph."""
import argparse
from pathlib import Path
import runpy
import tempfile
import zipfile

import managed_multi_dso_app as graph
import managed_multi_native_app as base
from auto_mixed_library import (
    ROOT, checked, combined, installed_paths, tree_digest,
    prepare_mixed, import_installed,
)
from managed_mixed_multidex_dex import compile_dex_pair, compile_unused_parts


def build_apk(path, manifest, parts, libraries):
    members = [('AndroidManifest.xml', manifest), *parts]
    members.extend((f'lib/arm64-v8a/{name}', payload) for name, payload in libraries)
    with zipfile.ZipFile(path, 'x', allowZip64=False) as out:
        for name, payload in members:
            info = zipfile.ZipInfo(name, (2000, 1, 1, 0, 0, 0))
            info.create_system = 3
            info.external_attr = 0o100644 << 16
            info.compress_type = zipfile.ZIP_DEFLATED
            out.writestr(info, payload)
    with zipfile.ZipFile(path) as verify:
        if verify.namelist() != [name for name, _ in members]:
            raise SystemExit(f'{path.name}: APK membership changed')
        for name, payload in members:
            if verify.read(name) != payload:
                raise SystemExit(f'{path.name}: APK member changed: {name}')
    return path


def run_case(launcher, apk, home, label, success=True):
    result = checked(f'prepare {label}', prepare_mixed(launcher, apk, home))
    paths = installed_paths(combined(result), home)
    if (paths['payload'] / 'base.apk').read_bytes() != apk.read_bytes():
        raise SystemExit(f'{label}: installed base.apk is not the selected source APK')
    base.assert_run(launcher, home, 3, 2, int(success), success, label)
    return paths


def exercise(launcher, d8, work):
    tool = runpy.run_path(str(ROOT / 'tests/game/build.py'))['compiler']()
    root_source = work / 'root.cpp'
    dep_source = work / 'dependency.cpp'
    root_source.write_text(graph.ROOT_SOURCE, encoding='utf-8')
    dep_source.write_text(graph.DEP_SOURCE, encoding='utf-8')
    dep = graph.compile_native(tool, dep_source, work / graph.DEP_SONAME,
                               graph.DEP_SONAME)
    root = graph.compile_native(tool, root_source, work / base.SONAME,
                                base.SONAME,
                                links=('-Wl,--no-as-needed', str(dep.resolve())))
    # Independent NDK readelf receipt: this is genuinely the same two-DSO
    # topology as the already accepted graph fixture.
    readelf = tool.with_name('llvm-readelf.exe' if tool.suffix == '.exe'
                             else 'llvm-readelf')
    needed, sonames = graph.elf_dynamic(readelf, root)
    if needed != [graph.DEP_SONAME] or sonames != [base.SONAME]:
        raise SystemExit(f'wrong actual DSO graph: {needed!r}/{sonames!r}')
    libraries = ((base.SONAME, root.read_bytes()),
                 (graph.DEP_SONAME, dep.read_bytes()))
    manifest = base.build_manifest()
    primary, activity, changed_primary = compile_dex_pair(d8, work)
    extra3, extra4, extra5 = compile_unused_parts(d8, work)
    if primary == changed_primary:
        raise SystemExit('changed-only Helper DEX did not change')

    def apk(slug, parts):
        return build_apk(work / (slug + '.apk'), manifest, parts, libraries)

    pair = [('classes.dex', primary), ('classes2.dex', activity)]
    triple = pair + [('classes3.dex', extra3)]
    quad = triple + [('classes4.dex', extra4)]
    good = apk('good', pair)
    changed = apk('changed-helper-only', [('classes.dex', changed_primary),
                                          ('classes2.dex', activity)])
    reverse = apk('activity-in-primary', [('classes.dex', activity),
                                          ('classes2.dex', primary)])
    three = apk('three-real-dex', triple)
    four = apk('four-real-dex', quad)
    malformed = b'BAD!' + primary[4:]
    invalid = [
        (apk('missing-helper', [('classes.dex', activity)]),
         'missing-helper', 'missing Helper',
         r'unmodeled call: dev/armr/multinative/Helper\.adjust\(I\)I'),
        (apk('missing-activity', [('classes.dex', primary)]),
         'missing-activity', 'missing Activity', r'manifest Activity not declared by DEX'),
        (apk('duplicate-class', [('classes.dex', primary),
                                 ('classes2.dex', primary),
                                 ('classes3.dex', activity)]),
         'duplicate-class', 'duplicate Helper across real DEX files',
         r'duplicate class definition across DEX files'),
        (apk('noncontiguous', [('classes.dex', primary),
                               ('classes3.dex', activity)]),
         'noncontiguous', 'missing canonical classes2.dex',
         r'contiguous, canonical root DEX entries'),
        (apk('case-alias', [('classes.dex', primary),
                            ('Classes2.dex', activity)]),
         'case-alias', 'noncanonical DEX casing',
         r'contiguous, canonical root DEX entries'),
        (apk('corrupt-dex', [('classes.dex', malformed),
                             ('classes2.dex', activity)]),
         'corrupt-dex', 'malformed DEX magic', r'managed app requires bounded DEX 035/038'),
        (apk('five-real-dex', quad + [('classes5.dex', extra5)]),
         'five-real-dex', 'five DEX bound',
         r'contiguous, canonical root DEX entries'),
    ]
    for payload, slug, label, reason in invalid:
        graph.assert_refused_before_stage(launcher, payload, work, slug, label, reason)

    home = work / 'main-library'
    paths = run_case(launcher, good, home, 'two DEX: native Activity in classes2')
    run_case(launcher, reverse, work / 'reverse-library',
             'two DEX: native Activity in classes.dex')
    run_case(launcher, three, work / 'three-library', 'three real DEX')
    run_case(launcher, four, work / 'four-library', 'four real DEX')

    sentinel_data = b'owned mixed multidex save sentinel'
    sentinel = paths['save'] / 'multidex-sentinel.txt'
    sentinel.write_bytes(sentinel_data)
    before = graph.snapshot(paths)
    for payload, slug, label, reason in invalid:
        graph.assert_force_refused_preserves(
            launcher, payload, home, paths, before, sentinel,
            sentinel_data, f'forced {label}', reason)

    checked('valid changed-only Helper import',
            import_installed(launcher, changed, home, True))
    if (paths['payload'] / 'base.apk').read_bytes() != changed.read_bytes():
        raise SystemExit('valid update did not install the exact changed-only Helper APK')
    if graph.installed_dsos(paths) != tuple(value for _, value in libraries):
        raise SystemExit('valid changed-only Helper update altered native images')
    with zipfile.ZipFile(paths['payload'] / 'base.apk') as z:
        if z.read('classes.dex') != changed_primary or z.read('classes2.dex') != activity:
            raise SystemExit('valid update did not preserve the exact unchanged Activity DEX')
    if sentinel.read_bytes() != sentinel_data or tree_digest(paths['save']) != before['save']:
        raise SystemExit('valid update altered app save data')
    base.assert_run(launcher, home, 3, 2, 0, False, 'changed-only Helper')
    print('Actual mixed multi-DEX / two-DSO acceptance passed', flush=True)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('armr', type=Path)
    parser.add_argument('--d8-classpath', required=True, type=Path)
    args = parser.parse_args()
    with tempfile.TemporaryDirectory() as temporary:
        exercise(args.armr.resolve(strict=True),
                 args.d8_classpath.resolve(strict=True), Path(temporary))


if __name__ == '__main__':
    main()
