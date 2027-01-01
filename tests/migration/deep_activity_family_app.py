#!/usr/bin/env python3
"""Exercise real D8 multi-layer Activity construction, dispatch and transactional admission."""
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
from inherited_activity_app import helper_calls
from static_fields_app import read_strings, read_types, read_uleb

ROOT_CLASS = "Ldev/armr/paperlantern/LanternActivity;"
MIDDLE = "Ldev/armr/sharedbase/BaseActivity;"
GRAND = "Ldev/armr/grandbase/GrandActivity;"
PLATFORM = "Landroid/app/Activity;"


def prove_declarations(apk, reverse):
    expected = [ROOT_CLASS, MIDDLE, GRAND]
    if reverse:
        expected.reverse()
    with zipfile.ZipFile(apk) as archive:
        parts = {name: archive.read(name) for name in archive.namelist()}
    for member, owner in zip(("classes.dex", "classes2.dex", "classes3.dex"), expected):
        data = parts[member]
        types = read_types(data, read_strings(data))
        count, offset = struct.unpack_from("<II", data, 0x60)
        classes = [types[struct.unpack_from("<I", data, offset + i * 32)[0]]
                   for i in range(count)]
        if classes != [owner]:
            raise SystemExit(f"Wrong actual D8 declaration in {member}: {classes}")
        print(f"Actual {member} declaration: {owner}")
    return parts


def find_method_access(data, owner, method):
    strings = read_strings(data)
    types = read_types(data, strings)
    count, off = struct.unpack_from("<II", data, 0x58)
    methods = []
    for i in range(count):
        name_owner, _, name = struct.unpack_from("<HHI", data, off + 8 * i)
        methods.append((types[name_owner], strings[name]))
    count, off = struct.unpack_from("<II", data, 0x60)
    matches = []
    for i in range(count):
        item = struct.unpack_from("<8I", data, off + 32 * i)
        at = item[6]
        if types[item[0]] != owner or not at:
            continue
        counts = []
        for _ in range(4):
            number, at = read_uleb(data, at)
            counts.append(number)
        for _ in range(counts[0] + counts[1]):
            for _ in range(2):
                _, at = read_uleb(data, at)
        for n in counts[2:]:
            index = 0
            for _ in range(n):
                delta, at = read_uleb(data, at)
                index += delta
                access_at = at
                access, at = read_uleb(data, at)
                _, at = read_uleb(data, at)
                if methods[index] == (owner, method):
                    matches.append((access_at, access))
    if len(matches) != 1:
        raise SystemExit(f"Expected exact declaration for {owner}.{method}: {matches}")
    return matches[0]


def altered_apk(parts, name, location, value, target):
    changed = bytearray(parts[name])
    replacement = bytes([value]) if isinstance(value, int) else value
    changed[location:location + len(replacement)] = replacement
    changed[12:32] = hashlib.sha1(changed[32:]).digest()
    struct.pack_into("<I", changed, 8, zlib.adler32(changed[12:]) & 0xffffffff)
    with zipfile.ZipFile(target, "x", compression=zipfile.ZIP_DEFLATED) as archive:
        for member, data in parts.items():
            archive.writestr(member, changed if member == name else data)
    return target


def prove_calls_and_controls(parts, work):
    calls = {name: helper_calls(data) for name, data in parts.items() if name.endswith(".dex")}

    def select(owner, method, kind, target, target_method):
        found = [(name, where, opcode) for name, rows in calls.items()
                 for caller, opcode, callee, where in rows
                 if caller == (owner, method)
                 and (opcode - 6 if opcode >= 0x74 else opcode) == kind
                 and callee == (target, target_method)]
        if len(found) != 1:
            raise SystemExit(f"Missing actual D8 call {owner}.{method} -> {target}.{target_method} opcode {kind:#x}: {found}")
        print(f"Actual D8 call {owner}.{method} opcode={found[0][2]:#x} {target}.{target_method}")
        return found[0]

    root_init = select(ROOT_CLASS, "<init>", 0x70, MIDDLE, "<init>")
    middle_init = select(MIDDLE, "<init>", 0x70, GRAND, "<init>")
    select(GRAND, "<init>", 0x70, PLATFORM, "<init>")
    private_call = select(GRAND, "score", 0x70, GRAND, "bump")
    select(GRAND, "viaGrand", 0x6e, GRAND, "score")
    select(MIDDLE, "viaMiddle", 0x6e, MIDDLE, "score")
    select(MIDDLE, "score", 0x6f, GRAND, "score")
    select(ROOT_CLASS, "score", 0x6f, MIDDLE, "score")
    root_call = select(ROOT_CLASS, "onCreate", 0x6f, MIDDLE, "inherited")
    # Real private and superclass constructor invokes changed to the wrong
    # opcode in this self-authored DEX; only its integrity header is refreshed.
    for label, (name, where, opcode), reason in (
        ("grand-private-virtual", private_call, "private virtual helper"),
        ("middle-init-virtual", middle_init, "activity base constructor"),
    ):
        yield label, altered_apk(parts, name, where, opcode - 2, work / (label + ".apk")), reason
    # Rewrite the original onCreate superclass call with the exact real base
    # constructor ID (observed in the original root constructor), changing
    # invoke-super to invoke-direct and preserving the original code layout.
    # The wrong declaring body must be refused even before receiver execution.
    name, where, opcode = root_call
    init_name, init_at, _ = root_init
    if name != init_name:
        raise SystemExit("Unexpected root constructor DEX split")
    data = parts[name]
    actual_init_id = struct.unpack_from("<H", data, init_at + 2)[0]
    label = "root-callback-ancestor-constructor"
    replacement = bytes([opcode + 1, data[where + 1]]) + struct.pack("<H", actual_init_id)
    yield label, altered_apk(parts, name, where, replacement, work / (label + ".apk")), "only the exact child activity constructor may invoke"
    access_at, access = find_method_access(parts["classes3.dex"], GRAND, "score")
    if access != 4 or parts["classes3.dex"][access_at] != access:
        raise SystemExit("Expected real one-byte protected GrandActivity.score access")
    label = "grand-final-override"
    yield label, altered_apk(parts, "classes3.dex", access_at, access | 0x10, work / (label + ".apk")), "invalid activity helper override"


def run_app(launcher, library, updated=False):
    result = checked("run actual three-layer Activity", invoke(
        [launcher, "run", "app", "--wait", "--trusted-owned-apk"],
        {**os.environ, "ARMR_HOME": str(library)}))
    output = combined(result)
    message = ("updated grand constructor and full class dispatch matched" if updated else
               "three layer constructors, static order, private virtual and super dispatch matched")
    marker = f'android_log_info tag="DEEP_FAMILY" message="{message}"'
    states = [line for line in output.splitlines() if line.startswith("managed_class=")]
    if output.splitlines().count(marker) != 1 or len(states) != 1 or "phase=destroyed_after_finish" not in states[0]:
        raise SystemExit("Actual deep Activity dispatch did not match:\n" + output)
    print(marker + " " + states[0])


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("armr", type=Path)
    parser.add_argument("--d8-classpath", required=True, type=Path)
    args = parser.parse_args()
    launcher = str(args.armr.resolve(strict=True))
    compiler = str(args.d8_classpath.resolve(strict=True))
    with tempfile.TemporaryDirectory() as temp:
        work = Path(temp)
        variants = {}
        original_parts = None
        for suffix in ("", "-reverse", "-update", "-host-override"):
            variant = "inherited-activity-family" + suffix
            apk = work / (variant + ".apk")
            checked("D8 compile " + variant, invoke([
                sys.executable, str(ROOT / "fixtures/migration/dex-activity/build_d8_app.py"),
                "--d8-classpath", compiler, "--variant", variant, "--output", str(apk)]))
            parts = prove_declarations(apk, suffix == "-reverse")
            if not suffix:
                original_parts = parts
            variants[suffix] = apk
            print(f"Actual {variant} sha256={hashlib.sha256(apk.read_bytes()).hexdigest()}")
        negatives = [("grand-host-override", variants["-host-override"], "activity base may contain"),
                     *prove_calls_and_controls(original_parts, work)]
        first = work / "family-library"
        reverse = work / "family-reverse-library"
        for library, apk in ((first, variants[""]), (reverse, variants["-reverse"])):
            checked("prepare three-layer Activity", invoke([
                launcher, "prepare-managed", "--trusted-owned-apk", str(apk), str(library)]))
            run_app(launcher, library)
            run_app(launcher, library)
        payload = first / "payload" / "base.apk"
        save = first / "saves" / "مسار-🐟.bin"
        save.write_bytes(b"deep-family-save\x00\xff")
        before, held = payload.read_bytes(), save.read_bytes()
        env = {**os.environ, "ARMR_HOME": str(first)}
        for label, apk, reason in negatives:
            rejected = work / ("refused-" + label)
            result = invoke([launcher, "prepare-managed", "--trusted-owned-apk", str(apk), str(rejected)])
            if result.returncode == 0 or rejected.exists() or reason not in combined(result).lower():
                raise SystemExit(f"{label} was not precisely refused:\n{combined(result)}")
            forced = invoke([launcher, "import", "app", str(apk), "--force"], env)
            if forced.returncode == 0 or reason not in combined(forced).lower() or payload.read_bytes() != before or save.read_bytes() != held:
                raise SystemExit(f"{label} forced update did not retain prior files with the same precise reason:\n{combined(forced)}")
            print(f"{label}: cold and forced refusal retained payload/save; reason={reason}")
        run_app(launcher, first)
        updated = variants["-update"]
        checked("force changed grand constructor", invoke([launcher, "import", "app", str(updated), "--force"], env))
        if payload.read_bytes() != updated.read_bytes() or save.read_bytes() != held:
            raise SystemExit("Updated exact payload or saved bytes mismatch")
        run_app(launcher, first, True)
        run_app(launcher, first, True)
        print("Three-layer D8 update verified: exact changed APK, Unicode save retained, reset on every launch.")


if __name__ == "__main__":
    main()
