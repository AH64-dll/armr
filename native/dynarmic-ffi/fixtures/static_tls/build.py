"""Generate original ARM64 static initial-exec TLS DSOs with an explicit toolchain."""
from pathlib import Path
import argparse, hashlib, subprocess,tempfile
p=argparse.ArgumentParser(description=__doc__)
for k in ("clang","lld","out"):p.add_argument("--"+k,type=Path,required=True)
a=p.parse_args();here=Path(__file__).resolve().parent
if a.out.exists():p.error("output exists")
with tempfile.TemporaryDirectory() as t:
    d=Path(t)
    def elf(src,name,extra=()):
        obj=d/(name+".o")
        subprocess.run([str(a.clang),"--target=aarch64-linux-android35","-ffreestanding","-nostdinc","-fno-builtin","-fno-stack-protector","-fno-emulated-tls","-ftls-model=initial-exec","-fPIC","-O1","-Wall","-Wextra","-Werror","-std=c11","-c",src,"-o",obj],check=True)
        subprocess.run([str(a.lld),"-shared","--hash-style=sysv","-z","max-page-size=4096","-soname",name,obj,*extra,"-o",d/name],check=True)
    elf(here/"provider.c","provider.so");elf(here/"root.c","root.so",[d/"provider.so"])
    a.out.mkdir()
    for name in ["provider.so","root.so"]:
        b=(d/name).read_bytes();(a.out/name).write_bytes(b);print(name,hashlib.sha256(b).hexdigest())
