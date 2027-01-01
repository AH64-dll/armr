#!/usr/bin/env python3
"""Compile and launch an original D8 Activity through the packaged Linux ARMR."""
import argparse
import os
from pathlib import Path
import re
import tempfile
import struct
import zipfile

from managed_range_app import ROOT, checked, combined, invoke


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("armr", type=Path)
    parser.add_argument("--d8-classpath", required=True, type=Path)
    args = parser.parse_args()
    import sys
    launcher = args.armr.resolve(strict=True)
    compiler = args.d8_classpath.resolve(strict=True)
    with tempfile.TemporaryDirectory() as temporary:
        work = Path(temporary)
        original_dex = None
        for label, extra, version_event in (
            ("literal", [], "release-41"),
            ("omitted", ["--omit-catalog-version-name"], "no manifest version name"),
        ):
            apk = work / f"context-{label}.apk"
            library = work / f"library-{label}"
            checked(f"compile Android Activity {label}", invoke([
                sys.executable, str(ROOT / "fixtures/migration/dex-activity/build_d8_app.py"),
                "--d8-classpath", str(compiler), "--variant", "context-catalog", *extra,
                "--output", str(apk)]))
            with zipfile.ZipFile(apk) as z:
                dex = z.read("classes.dex")
                if original_dex is None:
                    original_dex = dex
                    members = [(i.filename, z.read(i.filename)) for i in z.infolist()]
                elif dex != original_dex:
                    raise SystemExit("Omitted-version control changed the DEX")
            checked(f"normal APK preparation {label}", invoke([
                str(launcher), "prepare-managed", "--trusted-owned-apk", str(apk), str(library)]))
            result = checked(f"normal launch {label}", invoke([
                str(launcher), "run", "app", "--wait", "--trusted-owned-apk"],
                {**os.environ, "ARMR_HOME": str(library)}))
            output = combined(result)
            identities = re.findall(
                r'android_log_info tag="identity" message="([^"\r\n]+)"', output)
            events = re.findall(r'android_log_info tag="CATALOG" message="([^"\r\n]+)"', output)
            expected = ["distinct stable application context", "my manifest version is 41",
                        version_event, "Play services not installed", "app chose offline mode"]
            if (identities != ["dev.armr.paperlantern"] or events != expected
                    or "phase=destroyed_after_finish" not in output):
                raise SystemExit(
                    f"Incorrect {label} Activity identity {identities!r}, events {events!r}, "
                    f"or lifecycle:\n{output}")
            print(f"Actual D8 Activity {label} lifecycle ended normally; identity="
                  + identities[0] + "; " + " | ".join(events))

        # Change only the authored manifest attribute's typed value to an
        # explicit unresolved application resource reference; keep the original
        # DEX and do not synthesize any missing resource table.
        def unresolved_manifest(data):
            data = bytearray(data)
            pos, name_index, found = 8, None, 0
            while pos < len(data):
                ty, head, size = struct.unpack_from("<HHI", data, pos)
                if size < head or pos + size > len(data):
                    raise ValueError("invalid owned manifest chunk")
                if ty == 0x0180:
                    ids = struct.unpack_from("<" + "I" * ((size-head)//4), data, pos+head)
                    name_index = ids.index(0x0101021c)
                elif ty == 0x0102 and name_index is not None:
                    attr_start, attr_size, count = struct.unpack_from("<HHH", data, pos+head+8)
                    for i in range(count):
                        off = pos+head+attr_start+i*attr_size
                        _, name = struct.unpack_from("<II", data, off)
                        if name == name_index:
                            struct.pack_into("<I", data, off+8, 0xffffffff)
                            struct.pack_into("<B", data, off+15, 1)
                            struct.pack_into("<I", data, off+16, 0x7f010bad)
                            found += 1
                pos += size
            if found != 1:
                raise ValueError("expected exactly one owned versionName attribute")
            return bytes(data)

        unresolved = work / "context-unresolved.apk"
        with zipfile.ZipFile(unresolved, "x", allowZip64=False) as z:
            for name, data in members:
                z.writestr(name, unresolved_manifest(data) if name == "AndroidManifest.xml" else data)
        library = work / "library-unresolved"
        checked("unresolved reference preparation", invoke([
            str(launcher), "prepare-managed", "--trusted-owned-apk", str(unresolved), str(library)]))
        result = invoke([str(launcher), "run", "app", "--wait", "--trusted-owned-apk"],
                        {**os.environ, "ARMR_HOME": str(library)})
        output = combined(result)
        if result.returncode == 0 or "unresolved PackageInfo.versionName" not in output:
            raise SystemExit("Unresolved metadata was not explicitly refused:\n" + output)
        if "release-41" in output or "no manifest version name" in output:
            raise SystemExit("Unresolved versionName was reported as literal/null")
        print("Actual same-DEX unresolved versionName: explicitly refused")


if __name__ == "__main__":
    main()
