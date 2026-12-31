#!/usr/bin/env python3
"""Build the first-party Parcel Tiles NDK guest without network or Gradle."""
import argparse, os, pathlib, subprocess, tempfile, zipfile
import xml.etree.ElementTree as ET
P=pathlib.Path
root=P(__file__).resolve().parent
parser=argparse.ArgumentParser()
parser.add_argument('--ndk', required=True, type=P, help='Android NDK r27d root')
parser.add_argument('--aapt2', required=True, type=P)
parser.add_argument('--android-jar', required=True, type=P)
parser.add_argument('--out',required=True,type=P)
parser.add_argument('--with-wire',action='store_true',help='Build the API 33 Unicode and persisted parcel demonstration.')
parser.add_argument('--require-remote-binder',action='store_true',help='Build an unsupported-symbol negative control; no binder or service is contacted.')
a=parser.parse_args(); a.out=a.out.resolve(); api='33' if a.with_wire else '31'
def run(*args): subprocess.run([str(v) for v in args],check=True)
glue=a.ndk/'sources/android/native_app_glue'
bin=a.ndk/'toolchains/llvm/prebuilt/linux-x86_64/bin'
with tempfile.TemporaryDirectory() as td:
    d=P(td);lib=d/'libnative-activity.so'
    common=['-O2','-fPIC','-ffunction-sections','-fdata-sections','-I',glue]
    run(bin/f'aarch64-linux-android{api}-clang',*common,'-c',glue/'android_native_app_glue.c','-o',d/'glue.o')
    run(bin/f'aarch64-linux-android{api}-clang++','-std=c++20','-DARMR_PARCEL_TILES=1',*(['-DARMR_PARCEL_WIRE=1'] if a.with_wire else []),*(['-DARMR_REQUIRE_REMOTE_BINDER=1'] if a.require_remote_binder else []),*common,'-c',root.parent/'pulse_tiles/main.cpp','-o',d/'app.o')
    run(bin/f'aarch64-linux-android{api}-clang++','-shared','-static-libstdc++',d/'app.o',d/'glue.o',
        '-Wl,--gc-sections,--exclude-libs,ALL,--version-script='+str(root.parent/'pulse_tiles/exports.map')+',-soname,libnative-activity.so',
        '-landroid','-llog','-lbinder_ndk','-o',lib)
    # Gradle normally supplies the package from this sample's applicationId.
    ET.register_namespace('android','http://schemas.android.com/apk/res/android')
    xml=ET.parse(root/'AndroidManifest.xml');xml.getroot().set('package','dev.armr.parceltiles')
    xml.write(d/'AndroidManifest.xml',encoding='utf-8',xml_declaration=True)
    run(a.aapt2,'link','-I',a.android_jar,'--manifest',d/'AndroidManifest.xml','--min-sdk-version',api,
        '--target-sdk-version',api,'-o',a.out)
    with zipfile.ZipFile(a.out,'a') as z: z.write(lib,'lib/arm64-v8a/libnative-activity.so',compress_type=zipfile.ZIP_DEFLATED)
