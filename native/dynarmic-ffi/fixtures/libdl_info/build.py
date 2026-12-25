"""Generate original ELF introspection test DSOs with an explicit offline compiler."""
import argparse
from pathlib import Path
import hashlib, subprocess, tempfile
p=argparse.ArgumentParser(description=__doc__)
for k in ("clang","lld","out"):p.add_argument("--"+k,required=True,type=Path)
a=p.parse_args()
if a.out.exists():p.error("refusing to overwrite output")
with tempfile.TemporaryDirectory() as t:
    d=Path(t)
    def elf(source,name,extra=()):
        obj=d/(name+".o")
        subprocess.run([str(a.clang),"--target=aarch64-linux-android26","-ffreestanding","-nostdinc","-fno-builtin","-fno-stack-protector","-fPIC","-O1","-Wall","-Wextra","-Werror","-std=c11","-c",source,"-o",obj],check=True)
        subprocess.run([str(a.lld),"-shared","--hash-style=sysv","-z","max-page-size=4096","-soname",name,obj,*extra,"-o",d/name],check=True)
    (d/"dep.c").write_text("int dependency_value(void){return 11;}\n",encoding="ascii")
    # Link-time imports only. The runner supplies exact guest trampolines; it
    # does not admit this dummy DSO or load any host libdl.
    (d/"decl.c").write_text("int dl_iterate_phdr(void){return -1;} int dladdr(void){return 0;}\n",encoding="ascii")
    elf(d/"dep.c","dep.so");elf(d/"decl.c","libdl.so")
    elf(Path(__file__).with_name("guest.c"),"root.so",[d/"dep.so",d/"libdl.so"])
    a.out.mkdir()
    for name in ["root.so","dep.so"]:
        b=(d/name).read_bytes();(a.out/name).write_bytes(b);print(name,hashlib.sha256(b).hexdigest())
