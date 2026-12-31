"""Regenerate the owned binary manifest and resource table, using an explicit local AAPT2.

No SDK or tool download, signing, or external app is performed here. The
checked-in compiled fixtures avoid requiring AAPT2 for every NDK-only build.
"""
from argparse import ArgumentParser
from pathlib import Path
import subprocess
import tempfile
from zipfile import ZipFile

HERE = Path(__file__).resolve().parent


def main():
    ap = ArgumentParser(description=__doc__)
    ap.add_argument('--aapt2', required=True, type=Path)
    ap.add_argument('--framework', required=True, type=Path)
    args = ap.parse_args()
    with tempfile.TemporaryDirectory() as temporary:
        tmp = Path(temporary)
        compiled, linked = tmp / 'compiled.zip', tmp / 'resources.apk'
        subprocess.run([str(args.aapt2.resolve()), 'compile', '--dir', str(HERE / 'res'), '-o', str(compiled)], check=True)
        subprocess.run([str(args.aapt2.resolve()), 'link', '-I', str(args.framework.resolve()),
                        '--manifest', str(HERE.parent / 'AndroidManifest.xml'),
                        '--no-resource-removal', '--stable-ids', str(HERE / 'stable-ids.txt'),
                        str(compiled), '-o', str(linked)], check=True)
        with ZipFile(linked) as package:
            manifest = package.read('AndroidManifest.xml')
            resources = package.read('resources.arsc')
        # Independently link the mixed fixture's real hasCode=true manifest.
        # Resource bytes must remain identical; only its manifest is different.
        subprocess.run([str(args.aapt2.resolve()), 'link', '-I', str(args.framework.resolve()),
                        '--manifest', str(HERE.parent / 'dex/AndroidManifest.xml'),
                        '--no-resource-removal', '--stable-ids', str(HERE / 'stable-ids.txt'),
                        str(compiled), '-o', str(linked)], check=True)
        with ZipFile(linked) as package:
            dex_manifest = package.read('AndroidManifest.xml')
            if package.read('resources.arsc') != resources:
                raise ValueError('mixed fixture changed the resource table')
        (HERE / 'AndroidManifest.xml.bin').write_bytes(manifest)
        (HERE / 'AndroidManifest.dex.xml.bin').write_bytes(dex_manifest)
        (HERE / 'resources.arsc').write_bytes(resources)


if __name__ == '__main__':
    main()
