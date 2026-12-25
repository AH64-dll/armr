"""Compile one original versioned ARM64 program with three genuine hash styles."""
import argparse
import hashlib
import subprocess
import tempfile
from pathlib import Path

here = Path(__file__).resolve().parent
p = argparse.ArgumentParser(description=__doc__)
for name in ('clang', 'lld', 'out'):
    p.add_argument('--' + name, required=True, type=Path)
a = p.parse_args()
if a.out.exists():
    p.error('output already exists')
with tempfile.TemporaryDirectory() as t:
    d = Path(t)
    for stem in ('provider', 'root', 'empty'):
        subprocess.run([str(a.clang), '--target=aarch64-linux-android35',
                        '-ffreestanding', '-nostdinc', '-fno-builtin',
                        '-fno-stack-protector', '-fPIC', '-O1', '-Wall',
                        '-Wextra', '-Werror', '-std=c11', '-c', here/(stem+'.c'),
                        '-o', d/(stem+'.o')], check=True)
    a.out.mkdir()
    for style in ('sysv','gnu','both'):
        sub = a.out/style
        sub.mkdir()
        provider = sub/'provider.so'
        root = sub/'root.so'
        empty = sub/'empty.so'
        common = [str(a.lld), '-shared', '--hash-style='+style, '-z',
                  'max-page-size=4096', '-z', 'relro', '-z', 'now']
        subprocess.run([*common, '-soname', 'provider.so', '--version-script',
                        here/'provider.map', d/'provider.o', '-o', provider],check=True)
        subprocess.run([*common, '-soname','root.so',d/'root.o',provider,'-o',root],check=True)
        subprocess.run([*common, '-soname','empty.so',d/'empty.o','-o',empty],check=True)
        for f in (provider,root,empty):
            print(style+'/'+f.name,hashlib.sha256(f.read_bytes()).hexdigest())
