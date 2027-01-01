#!/usr/bin/env python3
'''Compile and launch a real D8 Activity that reads manifest SDK metadata.'''
import argparse
import os
from pathlib import Path
import re
import runpy
import shutil
import struct
import tempfile
import xml.etree.ElementTree as ET
import zipfile

from managed_range_app import ROOT, checked, combined, invoke

PACKAGE = 'dev.armr.sdkinfo'
CLASS = 'SdkInfoActivity'
URI = 'http://schemas.android.com/apk/res/android'
TARGET_SDK_ATTRIBUTE = 0x01010270

JAVA_STUBS = {
    'android/content/Context.java': (
        'package android.content; public class Context { '
        'public native String getPackageName(); '
        'public native android.content.Context getApplicationContext(); '
        'public native android.content.pm.PackageManager getPackageManager(); '
        'public native android.content.pm.ApplicationInfo getApplicationInfo(); }'
    ),
    'android/app/Activity.java': (
        'package android.app; '
        'public class Activity extends android.content.Context { '
        'public Activity() {} '
        'protected void onCreate(android.os.Bundle state) {} '
        'public void finish() {} }'
    ),
    'android/os/Bundle.java': 'package android.os; public final class Bundle {}',
    'android/util/Log.java': (
        'package android.util; public final class Log { '
        'public static native int i(String tag, String text); }'
    ),
    'android/util/AndroidException.java': (
        'package android.util; public class AndroidException extends Exception {}'
    ),
    'android/content/pm/PackageManager.java': (
        'package android.content.pm; public abstract class PackageManager { '
        'public static class NameNotFoundException '
        'extends android.util.AndroidException {} '
        'public abstract PackageInfo getPackageInfo(String name, int flags) '
        'throws NameNotFoundException; }'
    ),
    'android/content/pm/PackageInfo.java': (
        'package android.content.pm; public class PackageInfo { '
        'public android.content.pm.ApplicationInfo applicationInfo; '
        'public String packageName; public native long getLongVersionCode(); }'
    ),
    'android/content/pm/PackageItemInfo.java': (
        'package android.content.pm; public class PackageItemInfo { '
        'public String packageName; }'
    ),
    'android/content/pm/ApplicationInfo.java': (
        'package android.content.pm; public class ApplicationInfo extends PackageItemInfo { '
        'public int minSdkVersion; public int targetSdkVersion; }'
    ),
}

JAVA_APP = f'''package {PACKAGE};
import android.app.Activity;
import android.content.pm.ApplicationInfo;
import android.content.pm.PackageInfo;
import android.content.pm.PackageManager;
import android.os.Bundle;
import android.util.Log;
public final class {CLASS} extends Activity {{
    @Override protected void onCreate(Bundle state) {{
        super.onCreate(state);
        ApplicationInfo direct = getApplicationInfo();
        ApplicationInfo stable = getApplicationContext().getApplicationInfo();
        PackageInfo info;
        try {{
            info = getPackageManager().getPackageInfo(getPackageName(), 0);
        }} catch (PackageManager.NameNotFoundException error) {{
            Log.i("SDKINFO", "own package unavailable");
            finish();
            return;
        }}
        ApplicationInfo fromPackage = info.applicationInfo;
        int directMin = direct.minSdkVersion;
        int directTarget = direct.targetSdkVersion;
        int stableMin = stable.minSdkVersion;
        int stableTarget = stable.targetSdkVersion;
        int packageMin = fromPackage.minSdkVersion;
        int packageTarget = fromPackage.targetSdkVersion;
        Log.i("SDK_PKG", direct.packageName);
        Log.i("SDK_PKG_CONTEXT", stable.packageName);
        Log.i("SDK_PKG_APP", fromPackage.packageName);
        if (directMin == stableMin && directMin == packageMin
                && directTarget == stableTarget && directTarget == packageTarget) {{
            if (directMin == 21 && directTarget == 31) {{
                Log.i("SDKINFO", "min=21 target=31");
            }} else if (directMin == 21 && directTarget == 21) {{
                Log.i("SDKINFO", "min=21 target=21");
            }} else if (directMin == 1 && directTarget == 1) {{
                Log.i("SDKINFO", "min=1 target=1");
            }} else {{
                Log.i("SDKINFO", "unexpected values");
            }}
        }} else {{
            Log.i("SDKINFO", "inconsistent getters");
        }}
        boolean unavailable = false;
        try {{
            getPackageManager().getPackageInfo("com.google.android.gms", 0);
        }} catch (PackageManager.NameNotFoundException error) {{
            unavailable = true;
        }}
        if (unavailable) {{
            Log.i("SDK_GMS", "unavailable");
        }} else {{
            Log.i("SDK_GMS", "unexpected");
        }}
        finish();
    }}
}}
'''


def die(message, text=None):
    if text is None:
        raise SystemExit(message)
    raise SystemExit(message + os.linesep + text)


def compile_java(d8_classpath, work, android_framework=None, *, app_source=JAVA_APP, package=PACKAGE, class_name=CLASS):
    java_root = work / 'java'
    files = {} if android_framework else dict(JAVA_STUBS)
    files[package.replace('.', '/') + '/' + class_name + '.java'] = app_source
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
    checked('javac SDK info Activity', invoke([
        *compiler, '-source', '8', '-target', '8', '-Xlint:-options', '-g:none',
        *(['-classpath', str(android_framework)] if android_framework else []),
        '-d', str(classes), *map(str, paths),
    ]))
    dex_dir = work / 'dex'
    dex_dir.mkdir()
    owned = classes / package.replace('.', '/')
    class_files = sorted(owned.glob('*.class'))
    if not class_files:
        die('javac produced no owned SDK info class')
    checked('D8 SDK info Activity', invoke([
        'java', '-cp', str(d8_classpath), 'com.android.tools.r8.D8',
        '--release', '--min-api', '21', '--no-desugaring',
        *(['--lib', str(android_framework)] if android_framework else []),
        '--output', str(dex_dir), *map(str, class_files),
    ]))
    dex = dex_dir / 'classes.dex'
    if not dex.is_file():
        die('D8 produced no classes.dex')
    return dex.read_bytes()


def manifest_bytes(make_manifest, min_sdk, target_sdk):
    attrs = []
    if min_sdk is not None:
        attrs.append(f'android:minSdkVersion="{min_sdk}"')
    if target_sdk is not None:
        attrs.append(f'android:targetSdkVersion="{target_sdk}"')
    uses_sdk = '<uses-sdk ' + ' '.join(attrs) + '/>' if attrs else ''
    root = ET.fromstring(
        f'<manifest xmlns:android="{URI}" package="{PACKAGE}">'
        f'{uses_sdk}'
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
    return make_manifest(root=root)


def unresolved_target_manifest(data):
    data = bytearray(data)
    pos, name_index, found = 8, None, 0
    while pos < len(data):
        ty, head, size = struct.unpack_from('<HHI', data, pos)
        if size < head or pos + size > len(data):
            raise ValueError('invalid owned manifest chunk')
        if ty == 0x0180:
            ids = struct.unpack_from('<'
                                     + 'I' * ((size - head) // 4), data, pos + head)
            name_index = ids.index(TARGET_SDK_ATTRIBUTE)
        elif ty == 0x0102 and name_index is not None:
            attr_start, attr_size, count = struct.unpack_from('<HHH', data,
                                                              pos + head + 8)
            for i in range(count):
                off = pos + head + attr_start + i * attr_size
                _, name = struct.unpack_from('<II', data, off)
                if name == name_index:
                    struct.pack_into('<I', data, off + 8, 0xffffffff)
                    struct.pack_into('<B', data, off + 15, 1)
                    struct.pack_into('<I', data, off + 16, 0x7f010bad)
                    found += 1
        pos += size
    if found != 1:
        raise ValueError('expected exactly one owned targetSdkVersion attribute')
    return bytes(data)


def write_apk(path, manifest, dex):
    with zipfile.ZipFile(path, 'x', allowZip64=False,
                         compression=zipfile.ZIP_DEFLATED) as archive:
        for name, payload in (
            ('AndroidManifest.xml', manifest),
            ('classes.dex', dex),
        ):
            info = zipfile.ZipInfo(name, (2000, 1, 1, 0, 0, 0))
            info.create_system = 3
            info.external_attr = 0o100644 << 16
            info.compress_type = zipfile.ZIP_DEFLATED
            archive.writestr(info, payload)


def log_messages(output, tag):
    pattern = r'android_log_info tag="' + re.escape(tag) + r'" message="([^"\r\n]*)"'
    return re.findall(pattern, output)


def prepare_and_run(launcher, apk, library, label):
    checked(f'{label} prepare', invoke([
        str(launcher), 'prepare-managed', '--trusted-owned-apk',
        str(apk), str(library),
    ]))
    result = invoke([
        str(launcher), 'run', 'app', '--wait', '--trusted-owned-apk',
    ], env={**os.environ, 'ARMR_HOME': str(library)})
    return checked(f'{label} run', result), combined(result)


def assert_sdk_output(output, expected, label):
    for tag in ('SDK_PKG', 'SDK_PKG_CONTEXT', 'SDK_PKG_APP'):
        values = log_messages(output, tag)
        if values != [PACKAGE]:
            die(f'{label}: expected {tag} package {PACKAGE!r}, got {values!r}',
                output)
    values = log_messages(output, 'SDKINFO')
    if values != [expected]:
        die(f'{label}: expected SDKINFO {expected!r}, got {values!r}', output)
    values = log_messages(output, 'SDK_GMS')
    if values != ['unavailable']:
        die(f'{label}: Google package expected unavailable, got {values!r}',
            output)
    if 'phase=destroyed_after_finish' not in output:
        die(f'{label}: Activity did not finish normally', output)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('armr', type=Path)
    parser.add_argument('--d8-classpath', required=True, type=Path)
    parser.add_argument('--android-framework', type=Path, help='installed official android.jar (preferred; no platform code shipped)')
    args = parser.parse_args()
    launcher = args.armr.resolve(strict=True)
    d8_classpath = args.d8_classpath.resolve(strict=True)
    make_manifest = runpy.run_path(
        str(ROOT / 'fixtures/migration/native-activity/build_unsigned_fixture.py')
    )['make_manifest']

    with tempfile.TemporaryDirectory() as temporary:
        work = Path(temporary)
        dex = compile_java(d8_classpath, work, args.android_framework.resolve(strict=True) if args.android_framework else None)
        literal_manifest = manifest_bytes(make_manifest, 21, 31)

        for label, min_sdk, target_sdk, expected in (
            ('literal', 21, 31, 'min=21 target=31'),
            ('target-default', 21, None, 'min=21 target=21'),
            ('both-default', None, None, 'min=1 target=1'),
        ):
            manifest = (literal_manifest if label == 'literal'
                        else manifest_bytes(make_manifest, min_sdk, target_sdk))
            apk = work / f'sdkinfo-{label}.apk'
            write_apk(apk, manifest, dex)
            library = work / f'library-{label}'
            _, output = prepare_and_run(launcher, apk, library, label)
            assert_sdk_output(output, expected, label)
            print(f'actual D8 SDK info {label}: {expected}; '
                  f'package={PACKAGE}; Google package unavailable')

        unresolved_apk = work / 'sdkinfo-unresolved-target.apk'
        write_apk(unresolved_apk, unresolved_target_manifest(literal_manifest), dex)
        unresolved_library = work / 'library-unresolved-target'
        result = invoke([
            str(launcher), 'prepare-managed', '--trusted-owned-apk',
            str(unresolved_apk), str(unresolved_library),
        ])
        output = combined(result)
        if (result.returncode == 0 or unresolved_library.exists()
                or 'SDK metadata' not in output):
            die('unresolved target SDK was not refused before staging', output)
        print('actual same-DEX unresolved targetSdkVersion: explicitly refused before staging')


if __name__ == '__main__':
    main()
