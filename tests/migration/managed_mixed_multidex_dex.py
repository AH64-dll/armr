import shutil
import struct
from pathlib import Path

from managed_multi_native_app import (
    CLASS,
    JAVA_APP,
    JAVA_STUBS,
    PACKAGE,
    checked,
    die,
    invoke,
)

HELPER = 'Helper'


def _helper_source(result):
    return f'''package {PACKAGE};
public final class Helper {{
    public Helper() {{}}
    public static int adjust(int x) {{
        return {result};
    }}
}}
'''


def _compile_java(work, tag, owned_sources):
    java_root = work / f'{tag}-java'
    files = dict(JAVA_STUBS)
    files.update(owned_sources)
    paths = []
    for name, source in files.items():
        path = java_root / name
        path.parent.mkdir(parents=True, exist_ok=True)
        path.write_text(source, encoding='utf-8')
        paths.append(path)
    classes = work / f'{tag}-classes'
    classes.mkdir(parents=True, exist_ok=True)
    compiler = (['javac'] if shutil.which('javac')
                else ['java', '-m', 'jdk.compiler/com.sun.tools.javac.Main'])
    checked(f'javac {tag} managed mixed classes', invoke([
        *compiler, '-source', '8', '-target', '8', '-Xlint:-options', '-g:none',
        '-d', str(classes), *map(str, paths),
    ]))
    return classes


def _compile_dex(d8_classpath, work, tag, class_files):
    for path in class_files:
        if not path.is_file():
            die(f'javac produced no owned {tag} class')
    dex_dir = work / f'{tag}-dex'
    dex_dir.mkdir(parents=True, exist_ok=True)
    checked(f'D8 {tag} managed mixed classes', invoke([
        'java', '-cp', str(d8_classpath), 'com.android.tools.r8.D8',
        '--release', '--min-api', '21', '--no-desugaring',
        '--output', str(dex_dir), *map(str, class_files),
    ]))
    dex = dex_dir / 'classes.dex'
    if not dex.is_file():
        die(f'D8 produced no classes.dex for {tag}')
    return dex.read_bytes()


def _class_definitions(dex):
    # Independent receipt for the compiler outputs, not runtime admission.
    if len(dex) < 112 or dex[:4] != b'dex\n' or len(dex) > 4 * 1024 * 1024:
        die('invalid D8 receipt header')
    def table(length_at, width):
        count, offset = struct.unpack_from('<II', dex, length_at)
        if offset > len(dex) or count > (len(dex) - offset) // width:
            die('D8 receipt table out of bounds')
        return count, offset
    strings, strings_at = table(56, 4)
    types, types_at = table(64, 4)
    classes, classes_at = table(96, 32)
    names = set()
    for i in range(classes):
        (type_id,) = struct.unpack_from('<I', dex, classes_at + 32 * i)
        if type_id >= types:
            die('invalid D8 class type index')
        (str_id,) = struct.unpack_from('<I', dex, types_at + 4 * type_id)
        if str_id >= strings:
            die('invalid D8 descriptor string index')
        (pos,) = struct.unpack_from('<I', dex, strings_at + 4 * str_id)
        for _ in range(5):  # skip bounded UTF-16 count ULEB128
            if pos >= len(dex):
                die('truncated D8 receipt descriptor')
            byte = dex[pos]
            pos += 1
            if not byte & 0x80:
                break
        else:
            die('invalid D8 receipt descriptor length')
        end = dex.find(b'\0', pos, min(len(dex), pos + 1024))
        if end < 0:
            die('unterminated D8 receipt descriptor')
        names.add(dex[pos:end].decode('ascii'))
    if len(names) != classes:
        die('duplicate D8 class descriptor in receipt')
    return names


def compile_dex_pair(d8_classpath, work):
    work = Path(work)
    owned = PACKAGE.replace('.', '/')
    activity_source = JAVA_APP.replace(
        'int second = add(3);',
        'int second = add(Helper.adjust(3));',
    )
    if activity_source == JAVA_APP:
        die('managed multi-native Activity template changed')
    base_classes = _compile_java(work, 'base', {
        owned + '/' + CLASS + '.java': activity_source,
        owned + '/' + HELPER + '.java': _helper_source('x'),
    })
    primary = _compile_dex(d8_classpath, work, 'helper', [
        base_classes / owned / (HELPER + '.class'),
    ])
    activity = _compile_dex(d8_classpath, work, 'activity', [
        base_classes / owned / (CLASS + '.class'),
    ])
    changed_classes = _compile_java(work, 'changed', {
        owned + '/' + HELPER + '.java': _helper_source('x + 1'),
    })
    changed_primary = _compile_dex(d8_classpath, work, 'changed-helper', [
        changed_classes / owned / (HELPER + '.class'),
    ])
    if changed_primary == primary:
        die('changed Helper DEX unexpectedly matches primary DEX')
    helper_descriptor = 'L' + owned + '/' + HELPER + ';'
    activity_descriptor = 'L' + owned + '/' + CLASS + ';'
    if (_class_definitions(primary) != {helper_descriptor}
            or _class_definitions(changed_primary) != {helper_descriptor}
            or _class_definitions(activity) != {activity_descriptor}):
        die('D8 compiler did not produce the separate intended class definitions')
    print('Actual D8 definitions:', helper_descriptor, 'in classes.dex;',
          activity_descriptor, 'in classes2.dex; changed helper only', flush=True)
    return primary, activity, changed_primary


def compile_unused_parts(d8_classpath, work):
    """Three individually compiler-produced, distinct unused classes."""
    owned = PACKAGE.replace('.', '/')
    names = ('ExtraThree', 'ExtraFour', 'ExtraFive')
    classes = _compile_java(work, 'extra', {
        owned + '/' + name + '.java':
            f'package {PACKAGE}; public final class {name} {{}}'
        for name in names
    })
    out = []
    for name in names:
        dex = _compile_dex(d8_classpath, work, name.lower(), [
            classes / owned / (name + '.class'),
        ])
        if _class_definitions(dex) != {'L' + owned + '/' + name + ';'}:
            die('unexpected extra class definition')
        out.append(dex)
    return out
