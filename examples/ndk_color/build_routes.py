#!/usr/bin/env python3
"""Package variants of one unchanged, Apache-2.0 Android native-activity source."""
import argparse,hashlib,pathlib,subprocess,tempfile,zipfile,xml.etree.ElementTree as E
P=pathlib.Path
p=argparse.ArgumentParser()
for n in ('ndk','aapt2','android-jar','out'):p.add_argument('--'+n,type=P,required=True)
a=p.parse_args();root=P(__file__).resolve().parent/'upstream';a.out.mkdir(parents=True,exist_ok=True)
assert hashlib.sha256((root/'main.cpp').read_bytes()).hexdigest()=='3dd6c4877b0922d4f3175a0569267efc564a1e8a98e8074cfc0cff1641d2f56b'
def run(*args):subprocess.run(list(map(str,args)),check=True)
ns='http://schemas.android.com/apk/res/android';A='{'+ns+'}';E.register_namespace('android',ns)
bin=a.ndk/'toolchains/llvm/prebuilt/linux-x86_64/bin';glue=a.ndk/'sources/android/native_app_glue'
with tempfile.TemporaryDirectory() as td:
 d=P(td);opts=['-O2','-fPIC','-ffunction-sections','-fdata-sections','-I',glue]
 run(bin/'aarch64-linux-android24-clang',*opts,'-c',glue/'android_native_app_glue.c','-o',d/'glue.o')
 run(bin/'aarch64-linux-android24-clang++',*opts,'-std=c++20','-c',root/'main.cpp','-o',d/'app.o')
 run(bin/'aarch64-linux-android24-clang++','-shared','-static-libstdc++',d/'app.o',d/'glue.o','-Wl,--gc-sections,--exclude-libs,ALL,--version-script='+str(root/'src/main/cpp/libnative-activity.map.txt')+',-soname,libmain.so','-landroid','-llog','-o',d/'libmain.so')
 run(a.aapt2,'compile','--dir',root/'src/main/res','-o',d/'orig.zip')
 for kind in ('default','invariant','configured','bad-id','absent','resource-id'):
  v=d/kind;v.mkdir();res=v/'res';(res/'values').mkdir(parents=True);x=E.parse(root/'AndroidManifest.xml');x.getroot().set('package','com.example.native_activity')
  activity=x.find('application/activity');meta=activity.find('meta-data')
  if kind in ('default','absent'):activity.remove(meta)
  else:
   meta.set(A+'value','@string/start_lib')
   if kind=='resource-id':
    del meta.attrib[A+'value'];meta.set(A+'resource','@string/start_lib')
   E.SubElement(activity,'meta-data',{A+'name':'android.app.func_name',A+'value':'@string/start_func'})
  leaf='not.a.library' if kind=='bad-id' else 'main'
  (res/'values/entry.xml').write_text('<resources><string name="start_lib">@string/lib_alias</string><string name="lib_alias">'+leaf+'</string><string name="start_func">ANativeActivity_onCreate</string></resources>')
  if kind=='configured':
   (res/'values-fr').mkdir();(res/'values-fr/entry.xml').write_text('<resources><string name="lib_alias">autre</string></resources>')
  run(a.aapt2,'compile','--dir',res,'-o',v/'extra.zip');x.write(v/'AndroidManifest.xml',encoding='utf-8',xml_declaration=True)
  apk=a.out/(kind+'.apk')
  run(a.aapt2,'link','-I',a.android_jar,'--manifest',v/'AndroidManifest.xml','--min-sdk-version','24','--target-sdk-version','31','-o',apk,d/'orig.zip',v/'extra.zip')
  with zipfile.ZipFile(apk,'a') as z:z.write(d/'libmain.so','lib/arm64-v8a/'+('libdecoy.so' if kind=='absent' else 'libmain.so'),compress_type=zipfile.ZIP_DEFLATED)
