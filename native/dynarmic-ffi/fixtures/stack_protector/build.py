"""Compile one original strong global-stack-protected ARM64 DSO.
Link-only placeholders are not published, copied into the catalog or run.
"""
from pathlib import Path
import argparse, hashlib, subprocess, tempfile
here=Path(__file__).resolve().parent
p=argparse.ArgumentParser(description=__doc__)
for name in ('clang','lld','out'):
    p.add_argument('--'+name,required=True,type=Path)
a=p.parse_args()
if a.out.exists():p.error('output exists')
with tempfile.TemporaryDirectory() as t:
    d=Path(t)
    (d/'libc.c').write_text('typedef __UINT64_TYPE__ u64; u64 __stack_chk_guard; __attribute__((noreturn)) void __stack_chk_fail(void){for(;;){}}\n',encoding='ascii')
    (d/'libc.map').write_text('LIBC { global: __stack_chk_guard; __stack_chk_fail; local: *; };\n',encoding='ascii')
    (d/'probe.c').write_text('typedef __UINT64_TYPE__ u64;u64 armr_guard_checkpoint(const volatile unsigned char *p,u64 n){(void)p;(void)n;return 0;}\n',encoding='ascii')
    def compile(src,obj,options):
        subprocess.run([str(a.clang),'--target=aarch64-linux-android35','-ffreestanding','-nostdinc','-fPIC','-fno-builtin','-O1','-Wall','-Wextra','-Werror','-std=c11',*options,'-c',src,'-o',obj],check=True)
    def link(obj,name,soname,options=()):
        subprocess.run([str(a.lld),'-shared','--hash-style=both','-z','max-page-size=4096','-z','relro','-z','now','-soname',soname,obj,*options,'-o',d/name],check=True)
    compile(d/'libc.c',d/'libc.o',['-fno-stack-protector'])
    link(d/'libc.o','libc.so','libc.so',['--version-script',d/'libc.map'])
    compile(d/'probe.c',d/'probe.o',['-fno-stack-protector'])
    link(d/'probe.o','fixtureprobe.so','fixtureprobe.so')
    for mode,opts in (
        ('global',['-DGLOBAL_GUARD','-mstack-protector-guard=global']),
    ):
        obj=d/(mode+'.o')
        compile(here/'root.c',obj,['-fstack-protector-strong',*opts])
        link(obj,mode+'.so','root.so',[d/'libc.so',d/'fixtureprobe.so'])
    a.out.mkdir()
    for name in ('global.so',):
        data=(d/name).read_bytes();(a.out/name).write_bytes(data)
        print(name,hashlib.sha256(data).hexdigest())
