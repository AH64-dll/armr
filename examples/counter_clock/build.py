"""Build two original, unsigned arm64-v8a Android timing APKs with the NDK and aapt2."""
from pathlib import Path
import subprocess, tempfile, argparse, zipfile
p=argparse.ArgumentParser();p.add_argument('--ndk',required=True,type=Path);p.add_argument('--aapt2',required=True,type=Path);p.add_argument('--framework',required=True,type=Path);p.add_argument('--out',required=True,type=Path);a=p.parse_args();d=Path(__file__).resolve().parent
cc=a.ndk/'toolchains/llvm/prebuilt/linux-x86_64/bin/aarch64-linux-android24-clang'
a.out.mkdir(parents=True,exist_ok=True)
with tempfile.TemporaryDirectory() as t:
 for mode in ['physical','virtual']:
  so=Path(t)/'libcounterclock.so'; apk=a.out/('counter-'+mode+'.apk')
  if apk.exists():raise SystemExit('refusing to replace '+str(apk))
  subprocess.run([cc,'-std=c11','-D_POSIX_C_SOURCE=200809L','-fPIC','-shared','-O2','-Wl,--hash-style=both','-Wl,--no-undefined','-Wl,-soname,libcounterclock.so',*(['-DUSE_VIRTUAL'] if mode=='virtual' else []),d/'clock.c','-llog','-landroid','-o',so],check=True)
  subprocess.run([a.aapt2,'link','--manifest',d/'AndroidManifest.xml','-I',a.framework,'-o',apk],check=True)
  with zipfile.ZipFile(apk,'a') as z:z.write(so,'lib/arm64-v8a/libcounterclock.so',zipfile.ZIP_STORED)
