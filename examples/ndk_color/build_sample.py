#!/usr/bin/env python3
"""Package the unchanged, vendored Apache-2.0 NDK sample. No network or Gradle needed."""
import argparse, os, pathlib, subprocess, tempfile, zipfile
import xml.etree.ElementTree as ET
P=pathlib.Path
root=P(__file__).resolve().parent
parser=argparse.ArgumentParser()
parser.add_argument('--ndk', required=True, type=P, help='Android NDK r27d root')
parser.add_argument('--aapt2', required=True, type=P)
parser.add_argument('--android-jar', required=True, type=P)
parser.add_argument('--out',required=True,type=P)
a=parser.parse_args(); a.out=a.out.resolve()
def run(*args): subprocess.run([str(v) for v in args],check=True)
src=root/'upstream';glue=a.ndk/'sources/android/native_app_glue'
bin=a.ndk/'toolchains/llvm/prebuilt/linux-x86_64/bin'
with tempfile.TemporaryDirectory() as td:
    d=P(td);lib=d/'libnative-activity.so'
    common=['-O2','-fPIC','-ffunction-sections','-fdata-sections','-I',glue]
    run(bin/'aarch64-linux-android24-clang',*common,'-c',glue/'android_native_app_glue.c','-o',d/'glue.o')
    run(bin/'aarch64-linux-android24-clang++','-std=c++20',*common,'-c',src/'main.cpp','-o',d/'app.o')
    run(bin/'aarch64-linux-android24-clang++','-shared','-static-libstdc++',d/'app.o',d/'glue.o',
        '-Wl,--gc-sections,--exclude-libs,ALL,--version-script='+str(src/'src/main/cpp/libnative-activity.map.txt')+',-soname,libnative-activity.so',
        '-landroid','-llog','-o',lib)
    # Gradle normally supplies the package from this sample's applicationId.
    ET.register_namespace('android','http://schemas.android.com/apk/res/android')
    xml=ET.parse(src/'AndroidManifest.xml');xml.getroot().set('package','com.example.native_activity')
    xml.write(d/'AndroidManifest.xml',encoding='utf-8',xml_declaration=True)
    run(a.aapt2,'compile','--dir',src/'src/main/res','-o',d/'res.zip')
    run(a.aapt2,'link','-I',a.android_jar,'--manifest',d/'AndroidManifest.xml','--min-sdk-version','24',
        '--target-sdk-version','31','-o',a.out,d/'res.zip')
    with zipfile.ZipFile(a.out,'a') as z: z.write(lib,'lib/arm64-v8a/libnative-activity.so',compress_type=zipfile.ZIP_DEFLATED)
