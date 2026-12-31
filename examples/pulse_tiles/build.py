#!/usr/bin/env python3
"""Build the first-party Pulse Tiles NDK guest without network or Gradle."""
import argparse, os, pathlib, subprocess, tempfile, zipfile
import xml.etree.ElementTree as ET
P=pathlib.Path
root=P(__file__).resolve().parent
parser=argparse.ArgumentParser()
parser.add_argument('--ndk', required=True, type=P, help='Android NDK r27d root')
parser.add_argument('--aapt2', required=True, type=P)
parser.add_argument('--android-jar', required=True, type=P)
parser.add_argument('--out',required=True,type=P)
parser.add_argument('--contact-probe',action='store_true',help='Log public NDK input values from the controlled demonstration, never the host desktop.')
parser.add_argument("--cookie-probe",action="store_true",help="Exercise real Android funopen callbacks inside the app.")
parser.add_argument("--memory-level",choices=["warm","cool"],help="Draw the palette loaded from an Android in-memory level record.")
parser.add_argument('--directory-save',choices=['libc','syscall'],help='Publish a game save using held Android directory descriptors.')
a=parser.parse_args(); a.out=a.out.resolve()
def run(*args): subprocess.run([str(v) for v in args],check=True)
glue=a.ndk/'sources/android/native_app_glue'
bin=a.ndk/'toolchains/llvm/prebuilt/linux-x86_64/bin'
with tempfile.TemporaryDirectory() as td:
    d=P(td);lib=d/'libnative-activity.so'
    common=['-O2','-fPIC','-ffunction-sections','-fdata-sections','-I',glue]
    run(bin/'aarch64-linux-android29-clang',*common,'-c',glue/'android_native_app_glue.c','-o',d/'glue.o')
    run(bin/'aarch64-linux-android29-clang++', '-std=c++20',*(['-DARMR_DIRECTORY_SAVE='+str(int(a.directory_save=='syscall'))] if a.directory_save else []),*(['-DARMR_CONTACT_PROBE'] if a.contact_probe else []),*(['-DARMR_COOKIE_PROBE'] if a.cookie_probe else []),*(['-DARMR_MEMORY_LEVEL='+str(int(a.memory_level=='cool'))] if a.memory_level else []),*common,'-c',root/'main.cpp','-o',d/'app.o')
    run(bin/'aarch64-linux-android29-clang++','-shared','-static-libstdc++',d/'app.o',d/'glue.o',
        '-Wl,--gc-sections,--exclude-libs,ALL,--version-script='+str(root/'exports.map')+',-soname,libnative-activity.so',
        '-landroid','-llog','-o',lib)
    # Gradle normally supplies the package from this sample's applicationId.
    ET.register_namespace('android','http://schemas.android.com/apk/res/android')
    xml=ET.parse(root/'AndroidManifest.xml');xml.getroot().set('package','dev.armr.pulsetiles')
    xml.write(d/'AndroidManifest.xml',encoding='utf-8',xml_declaration=True)
    run(a.aapt2,'link','-I',a.android_jar,'--manifest',d/'AndroidManifest.xml','--min-sdk-version','29',
        '--target-sdk-version','31','-o',a.out)
    with zipfile.ZipFile(a.out,'a') as z: z.write(lib,'lib/arm64-v8a/libnative-activity.so',compress_type=zipfile.ZIP_DEFLATED)
