"""Build original AArch64 versioned ELF oracle and deliberately wrong provider."""
from pathlib import Path
import argparse, tempfile, subprocess, hashlib
p=argparse.ArgumentParser(description=__doc__)
for k in ("clang","lld","out"): p.add_argument("--"+k,type=Path,required=True)
a=p.parse_args(); here=Path(__file__).resolve().parent
if a.out.exists():p.error("output exists")
with tempfile.TemporaryDirectory() as t:
    d=Path(t)
    def elf(src,name,extra=(),soname=None):
        obj=d/(name+".o")
        subprocess.run([str(a.clang),"--target=aarch64-linux-android26","-ffreestanding","-nostdinc","-fno-builtin","-fno-stack-protector","-fPIC","-O1","-Wall","-Wextra","-Werror","-std=c11","-c",src,"-o",obj],check=True)
        subprocess.run([str(a.lld),"-shared","--hash-style=both","-z","max-page-size=4096","-soname",soname or name,obj,*extra,"-o",d/name],check=True)
    elf(here/"provider.c","provider.so",["--version-script",here/"provider.map"])
    elf(here/"root.c","root.so",[d/"provider.so"])
    (d/"wrong.c").write_text("unsigned long contract_value(void){return 99;}\n",encoding="ascii")
    elf(d/"wrong.c","wrong-provider.so",soname="provider.so")
    a.out.mkdir()
    for name in ["root.so","provider.so","wrong-provider.so"]:
        b=(d/name).read_bytes();(a.out/name).write_bytes(b);print(name,hashlib.sha256(b).hexdigest())
