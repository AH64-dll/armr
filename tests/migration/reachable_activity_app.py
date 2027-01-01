#!/usr/bin/env python3
"""Real D8 proof for exact bounded direct Activity method selection."""
import argparse
import hashlib
import os
from pathlib import Path
import struct
import sys
import tempfile
import zipfile
import zlib

from managed_range_app import ROOT, checked, combined, invoke
from static_fields_app import read_strings, read_types, read_uleb

PREFIX = "Ldev/armr/paperlantern/"
ACTIVITY = PREFIX + "LanternActivity;"
UTILITY = PREFIX + "ColorMath;"
MUSEUM = PREFIX + "Museum;"
ARCHIVE = PREFIX + "ArchiveOnly;"


def declarations(data):
    """Read actual D8 class_data method declarations, including native/no body."""
    strings = read_strings(data)
    types = read_types(data, strings)
    size, off = struct.unpack_from("<II", data, 0x58)
    ids = []
    for i in range(size):
        owner, _, name = struct.unpack_from("<HHI", data, off + i * 8)
        ids.append((types[owner], strings[name]))
    size, off = struct.unpack_from("<II", data, 0x60)
    result = {}
    for i in range(size):
        item = struct.unpack_from("<8I", data, off + 32 * i)
        owner, at = types[item[0]], item[6]
        methods = {}
        if at:
            counts = []
            for _ in range(4):
                count, at = read_uleb(data, at)
                counts.append(count)
            for _ in range(counts[0] + counts[1]):
                for _ in range(2):
                    _, at = read_uleb(data, at)
            for count in counts[2:]:
                index = 0
                for _ in range(count):
                    diff, at = read_uleb(data, at)
                    index += diff
                    flags, at = read_uleb(data, at)
                    code, at = read_uleb(data, at)
                    method_owner, name = ids[index]
                    if owner != method_owner or name in methods:
                        raise SystemExit("Unexpected owner/overload in owned fixture")
                    methods[name] = (flags, code)
        result[owner] = methods
    return result, ids


def prove_real_declarations(apk, reverse=False):
    expected = [{ACTIVITY}, {UTILITY}, {ARCHIVE, MUSEUM}]
    if reverse:
        expected.reverse()
    with zipfile.ZipFile(apk) as archive:
        for member, owners in zip(("classes.dex", "classes2.dex", "classes3.dex"), expected):
            data = archive.read(member)
            actual, ids = declarations(data)
            if set(actual) != owners:
                raise SystemExit(f"Unexpected D8 class owners in {member}: {set(actual)}")
            if ACTIVITY in actual:
                methods = actual[ACTIVITY]
                dead = [v for k, v in methods.items() if k.startswith("dead")]
                if len(dead) != 80 or any(not (f & 2 and c) for f, c in dead):
                    raise SystemExit("D8 did not retain all 80 actual private dead methods")
                flags, code = methods["dormantNative"]
                if not flags & 0x100 or code:
                    raise SystemExit("Actual dormant native declaration missing")
                at = methods["dormantLoad"][1]
                length = struct.unpack_from("<I", data, at + 12)[0]
                words = struct.unpack_from("<" + "H" * length, data, at + 16)
                # Genuine javac/D8 emitted const-string, invoke-static, and
                # return-void. Verify the real call at its exact boundary.
                if (length != 6 or words[0] & 255 != 0x1a
                        or words[2] & 255 != 0x71
                        or ids[words[3]] != ("Ljava/lang/System;", "loadLibrary")
                        or words[5] != 0x000e):
                    raise SystemExit(f"Unexpected actual dormant library body: {words}")
                obj_at = methods["dormantObject"][1]
                if struct.unpack_from("<H", data, obj_at + 16)[0] & 255 != 0x22:
                    raise SystemExit("Actual dormant ordinary-object allocation missing")
                print(f"{member}: {len(methods)} root declarations, 80 private dead bodies, native/no-body, actual dormant loadLibrary and new-instance")
            elif UTILITY in actual:
                methods = actual[UTILITY]
                dead = [v for k, v in methods.items() if k.startswith("unused") and k != "unusedLoad"]
                if len(dead) != 40 or any(not (f & 8 and c) for f, c in dead):
                    raise SystemExit("D8 did not retain all 40 actual utility dead methods")
                if not methods["<clinit>"][1] or not methods["score"][1]:
                    raise SystemExit("D8 did not preserve actual utility initialization/call")
                print(f"{member}: {len(methods)} utility declarations, 40 dead methods, real class initializer and score")
            else:
                if not actual[MUSEUM]["<clinit>"][1]:
                    raise SystemExit("Dormant field class has no initializer")
                print(f"{member}: actual dormant field classes, including side-effecting initializer")
    print(f"{apk.name} exact archive sha256={hashlib.sha256(apk.read_bytes()).hexdigest()}")


def malformed_destroy_host_count(original, target):
    """Change the real mandatory onDestroy Log.i call's encoded count."""
    with zipfile.ZipFile(original) as archive:
        parts = {n: archive.read(n) for n in archive.namelist()}
    changed = bytearray(parts["classes.dex"])
    methods, ids = declarations(changed)
    code = methods[ACTIVITY]["onDestroy"][1]
    count = struct.unpack_from("<I", changed, code+12)[0]
    words = struct.unpack_from("<" + "H"*count, changed, code+16)
    if (count != 11 or words[0]&255 != 0x6f or words[3]&255 != 0x1a
            or words[5]&255 != 0x1a or words[7]&255 != 0x71
            or words[7]>>12 != 2 or ids[words[8]] != ("Landroid/util/Log;", "i")
            or words[10] != 0x000e):
        raise SystemExit(f"Unexpected genuine onDestroy call layout: {words}")
    struct.pack_into("<H", changed, code+16+2*7, (words[7]&0x0fff)|0x1000)
    changed[12:32] = hashlib.sha1(changed[32:]).digest()
    struct.pack_into("<I", changed, 8, zlib.adler32(changed[12:]) & 0xffffffff)
    with zipfile.ZipFile(target, "x", compression=zipfile.ZIP_DEFLATED) as archive:
        for name, data in parts.items():
            archive.writestr(name, changed if name == "classes.dex" else data)


def run(launcher, library, updated=False):
    result = checked("run actual reachable Activity", invoke(
        [launcher, "run", "app", "--wait", "--trusted-owned-apk"],
        {**os.environ, "ARMR_HOME": str(library)}))
    output = combined(result)
    marker = 'android_log_info tag="REACHABLE" message="' + (
        "updated exact reachable closure" if updated else "exact reachable closure") + '"'
    destroy = 'android_log_info tag="REACHABLE" message="destroy"'
    states = [line for line in output.splitlines() if line.startswith("managed_class=")]
    if (output.splitlines().count(marker) != 1 or output.splitlines().count(destroy) != 1
            or "UNREACHABLE" in output or "WRONG" in output or len(states) != 1
            or "phase=destroyed_after_finish" not in states[0]):
        raise SystemExit("Actual selected Activity result or lifecycle failed:\n" + output)
    print(marker + " " + states[0] + "; destroy marker observed")


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("armr", type=Path)
    parser.add_argument("--d8-classpath", required=True, type=Path)
    args = parser.parse_args()
    launcher = str(args.armr.resolve(strict=True))
    compiler = str(args.d8_classpath.resolve(strict=True))
    negatives = (
        ("reachable-active-load", "java/lang/system.loadlibrary"),
        ("reachable-untaken-load", "java/lang/system.loadlibrary"),
        ("reachable-active-native", "active class has an abstract or native method"),
        ("reachable-active-object", "unsupported managed opcode"),
        ("reachable-active-clinit", "unsupported class initializer opcode"),
        ("reachable-active-field", "unsupported class initializer opcode"),
        ("reachable-external-callback", "only concrete static or private activity helpers supported"),
        ("reachable-active-budget", "more than 16 selected executable methods"),
        ("reachable-framework-override", "unmodeled framework method override"),
    )
    with tempfile.TemporaryDirectory() as temp:
        work = Path(temp)
        variants = {}
        for variant in ("reachable-activity", "reachable-activity-reverse", "reachable-activity-update",
                        *(v for v, _ in negatives)):
            apk = work / (variant + ".apk")
            checked("compile actual D8 " + variant, invoke([
                sys.executable, str(ROOT / "fixtures/migration/dex-activity/build_d8_app.py"),
                "--d8-classpath", compiler, "--variant", variant, "--output", str(apk)]))
            variants[variant] = apk
            if variant.startswith("reachable-activity"):
                prove_real_declarations(apk, variant.endswith("-reverse"))
                report = checked("actual bounded layout report", invoke([launcher, "inspect-routes", str(apk)]))
                lines = [line for line in combined(report).splitlines() if line.startswith("managed_pilot=")]
                if len(lines)!=1 or "managed_pilot=layout_candidate " not in lines[0] or "checked_method_bodies=7 " not in lines[0]:
                    raise SystemExit("Expected exactly seven actual checked bodies: " + combined(report))
                print(lines[0])
        bad = work / "reachable-malformed-destroy-count.apk"
        malformed_destroy_host_count(variants["reachable-activity"], bad)
        variants["reachable-malformed-destroy-count"] = bad
        negatives += (("reachable-malformed-destroy-count", "modeled host call argument count"),)
        first = work / "library"
        reverse = work / "reverse"
        for variant, library in (("reachable-activity", first), ("reachable-activity-reverse", reverse)):
            checked("prepare real reachable D8 closure", invoke([
                launcher, "prepare-managed", "--trusted-owned-apk", str(variants[variant]), str(library)]))
            run(launcher, library)
            run(launcher, library)
        payload = first / "payload" / "base.apk"
        save = first / "saves" / "مسار-🐟.bin"
        save.write_bytes(b"reachable-owner-save\x00\xff")
        before, held = payload.read_bytes(), save.read_bytes()
        env = {**os.environ, "ARMR_HOME": str(first)}
        for variant, reason in negatives:
            apk = variants[variant]
            rejected = work / ("refused-" + variant)
            result = invoke([launcher, "prepare-managed", "--trusted-owned-apk", str(apk), str(rejected)])
            if result.returncode == 0 or rejected.exists() or reason not in combined(result).lower():
                raise SystemExit(f"{variant} not precisely refused:\n{combined(result)}")
            forced = invoke([launcher, "import", "app", str(apk), "--force"], env)
            if (forced.returncode == 0 or reason not in combined(forced).lower()
                    or payload.read_bytes() != before or save.read_bytes() != held):
                raise SystemExit(f"{variant} force did not preserve payload and save:\n{combined(forced)}")
            print(f"{variant}: cold and forced refusal retained original payload/save; {reason}")
        run(launcher, first)
        updated = variants["reachable-activity-update"]
        checked("force exact changed reachable utility", invoke([launcher, "import", "app", str(updated), "--force"], env))
        if payload.read_bytes() != updated.read_bytes() or save.read_bytes() != held:
            raise SystemExit("Exact changed APK or save mismatch")
        run(launcher, first, True)
        run(launcher, first, True)
        print("Reachable D8 closure update: exact changed utility and fresh static state, Unicode save retained.")


if __name__ == "__main__":
    main()
