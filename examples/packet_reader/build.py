"""Build the unsigned, single-ABI Packet Reader development APK without network access."""
from pathlib import Path
import argparse, subprocess, tempfile, zipfile
p=argparse.ArgumentParser()
for key in ('ndk','framework','aapt2','out'): p.add_argument('--'+key,required=True,type=Path)
a=p.parse_args()
if a.out.exists(): raise SystemExit("Refusing to replace an existing APK")
d=Path(__file__).resolve().parent
cc=a.ndk/'toolchains/llvm/prebuilt/linux-x86_64/bin/aarch64-linux-android24-clang'
with tempfile.TemporaryDirectory() as temp:
    so=Path(temp)/'libpacketreader.so'
    subprocess.run([cc,'-std=c11','-O2','-fPIC','-shared','-Wl,--no-undefined','-Wl,-soname,libpacketreader.so',d/'packet.c','-llog','-landroid','-o',so],check=True)
    subprocess.run([a.aapt2,'link','--manifest',d/'AndroidManifest.xml','-I',a.framework,'-o',a.out],check=True)
    with zipfile.ZipFile(a.out,'a') as z: z.write(so,'lib/arm64-v8a/libpacketreader.so',zipfile.ZIP_STORED)
