"""Build four real relocation encodings from identical original ARM64 sources."""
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
    for stem in ('provider', 'root'):
        subprocess.run([str(a.clang), '--target=aarch64-linux-android35',
                        '-ffreestanding', '-nostdinc', '-fno-builtin',
                        '-fno-stack-protector', '-fPIC', '-O1', '-Wall',
                        '-Wextra', '-Werror', '-std=c11', '-c', here / (stem+'.c'),
                        '-o', d / (stem+'.o')], check=True)
    def elf(stem, name, options, deps=()):
        subprocess.run([str(a.lld), '-shared', '--hash-style=sysv', '-z',
                        'max-page-size=4096', '-z', 'relro', '-z', 'now',
                        '-soname', stem+'.so', d / (stem+'.o'), *options,
                        *deps, '-o', d/name], check=True)
    elf('provider', 'provider.so', [])
    formats = [
        ('root-rela.so', ['--pack-dyn-relocs=none']),
        ('root-aps2.so', ['--pack-dyn-relocs=android']),
        ('root-relr.so', ['--pack-dyn-relocs=android+relr']),
        ('root-android-relr.so', ['--pack-dyn-relocs=android+relr', '--use-android-relr-tags']),
    ]
    for name, opts in formats:
        elf('root', name, opts, [d/'provider.so'])
    a.out.mkdir()
    for name in ['provider.so'] + [fmt[0] for fmt in formats]:
        data = (d/name).read_bytes()
        (a.out/name).write_bytes(data)
        print(name, hashlib.sha256(data).hexdigest())
