"""Build the SQLite level-persistence APK offline from the verified official C source."""
import argparse,hashlib,subprocess,tempfile,zipfile
from pathlib import Path
import xml.etree.ElementTree as ET
p=argparse.ArgumentParser()
for param in ['ndk','aapt2','android-jar','sqlite-source','out']:p.add_argument('--'+param,required=True,type=Path)
a=p.parse_args(); a.out=a.out.resolve()
if a.out.exists():raise SystemExit('Choose a new output path')
s=a.sqlite_source.resolve()
for name,h in {'sqlite3.c':'d16663a4682aed21b2e595c68d94758b94c1efba655636093cf18f12b4c1df5a','sqlite3.h':'40f64c4288bb9ec835d5f8926bfcbb610e715af625d4041a4d82beaaa3945ed6'}.items():
 if hashlib.sha256((s/name).read_bytes()).hexdigest()!=h:raise SystemExit('Source does not match SQLite 3.55.0')
root=Path(__file__).resolve().parent.parent/'pulse_tiles';ndk=a.ndk.resolve()
b=ndk/'toolchains/llvm/prebuilt/linux-x86_64/bin';cc=b/'aarch64-linux-android29-clang';cpp=b/'aarch64-linux-android29-clang++';glue=ndk/'sources/android/native_app_glue';run=lambda *xs:subprocess.run([str(x)for x in xs],check=True)
with tempfile.TemporaryDirectory()as t:
 d=Path(t);sq=d/'libarmr_sqlite.so';lib=d/'libnative-activity.so'
 run(cc,'-std=c11','-O2','-fPIC','-shared','-DSQLITE_OMIT_LOAD_EXTENSION','-DSQLITE_THREADSAFE=1','-DHAVE_FDATASYNC=1','-Wl,-soname,libarmr_sqlite.so,-z,defs',s/'sqlite3.c','-lm','-ldl','-o',sq)
 run(cc,'-O2','-fPIC','-I',glue,'-c',glue/'android_native_app_glue.c','-o',d/'glue.o')
 run(cpp,'-std=c++20','-O2','-fPIC','-DARMR_SQLITE_SAVE','-I',glue,'-I',s,'-c',root/'main.cpp','-o',d/'game.o')
 run(cpp,'-shared','-static-libstdc++',d/'game.o',d/'glue.o','-Wl,--gc-sections,--exclude-libs,ALL,--version-script='+str(root/'exports.map')+',-soname,libnative-activity.so','-L',d,'-larmr_sqlite','-landroid','-llog','-o',lib)
 ET.register_namespace('android','http://schemas.android.com/apk/res/android');xml=ET.parse(root/'AndroidManifest.xml');xml.getroot().set('package','dev.armr.lunarsaves');xml.write(d/'AndroidManifest.xml',encoding='utf-8',xml_declaration=True)
 run(a.aapt2.resolve(),'link','-I',a.android_jar.resolve(),'--manifest',d/'AndroidManifest.xml','--min-sdk-version','29','--target-sdk-version','31','-o',a.out)
 with zipfile.ZipFile(a.out,'a',compression=zipfile.ZIP_DEFLATED) as z:
  for f in [sq,lib]:z.write(f,'lib/arm64-v8a/'+f.name)
