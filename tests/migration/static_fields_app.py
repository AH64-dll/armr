#!/usr/bin/env python3
"""Prove actual D8 static encoded values and class initialization through packaged CLI."""
import argparse
import hashlib
import os
import struct
import sys
import tempfile
import zipfile
import zlib
from pathlib import Path
from managed_range_app import ROOT, checked, combined, invoke

DESCRIPTOR_TYPES = {
    "I": "int",
    "J": "long",
    "Z": "boolean",
    "B": "byte",
    "C": "char",
    "S": "short",
}
EXPECTED_ENCODED = {
    "NEG": ("int", -7),
    "WIDE": ("long", 0x100000002),
    "FLAG": ("boolean", True),
    "BYTE": ("byte", -5),
    "LETTER": ("char", 0xA5A5),
    "SHORT": ("short", -300),
    "zzDefault": ("int", 0),
}


def read_uleb(dex, at):
    value = 0
    shift = 0
    while True:
        byte = dex[at]
        at += 1
        value |= (byte & 0x7F) << shift
        if not byte & 0x80:
            return value, at
        shift += 7
        if shift > 35:
            raise SystemExit("invalid DEX uleb128")


def read_strings(dex):
    size, off = struct.unpack_from("<II", dex, 0x38)
    result = []
    for index in range(size):
        data_off = struct.unpack_from("<I", dex, off + index * 4)[0]
        _, at = read_uleb(dex, data_off)
        end = dex.index(0, at)
        result.append(dex[at:end].decode("utf-8", "replace"))
    return result


def read_types(dex, strings):
    size, off = struct.unpack_from("<II", dex, 0x40)
    return [strings[struct.unpack_from("<I", dex, off + index * 4)[0]]
            for index in range(size)]


def read_fields(dex, strings, types):
    size, off = struct.unpack_from("<II", dex, 0x50)
    result = []
    for index in range(size):
        class_idx, type_idx, name_idx = struct.unpack_from(
            "<HHI", dex, off + index * 8)
        result.append((types[class_idx], strings[name_idx], types[type_idx]))
    return result


def find_class(dex, types, descriptor):
    size, off = struct.unpack_from("<II", dex, 0x60)
    for index in range(size):
        item = struct.unpack_from("<8I", dex, off + index * 32)
        if types[item[0]] == descriptor:
            return item
    raise SystemExit(f"DEX has no class {descriptor}")


def read_static_fields(dex, class_data_off, fields):
    if class_data_off == 0:
        return []
    at = class_data_off
    counts = []
    for _ in range(4):
        value, at = read_uleb(dex, at)
        counts.append(value)
    result = []
    field_idx = 0
    for _ in range(counts[0]):
        diff, at = read_uleb(dex, at)
        _, at = read_uleb(dex, at)
        field_idx += diff
        result.append(fields[field_idx])
    return result


def read_encoded_array(dex, offset):
    size, at = read_uleb(dex, offset)
    values = []
    encoded_names = {
        0x00: "byte",
        0x02: "short",
        0x03: "char",
        0x04: "int",
        0x06: "long",
    }
    for _ in range(size):
        header = dex[at]
        at += 1
        value_type = header & 0x1F
        value_arg = (header >> 5) & 7
        if value_type == 0x1F:
            values.append(("boolean", value_arg != 0))
            continue
        if value_type not in encoded_names:
            raise SystemExit(f"unexpected encoded value type 0x{value_type:02x}")
        width = 1 if value_type == 0x00 else value_arg + 1
        raw = dex[at:at + width]
        if len(raw) != width:
            raise SystemExit("truncated encoded static value")
        at += width
        values.append((
            encoded_names[value_type],
            int.from_bytes(raw, "little", signed=value_type != 0x03),
        ))
    return values


def verify_encoded_values(apk):
    with zipfile.ZipFile(apk) as archive:
        dex = archive.read("classes.dex")
    strings = read_strings(dex)
    types = read_types(dex, strings)
    fields = read_fields(dex, strings, types)
    item = find_class(dex, types, "Ldev/armr/paperlantern/ColorMath;")
    declared = read_static_fields(dex, item[6], fields)
    static_values_off = item[7]
    if static_values_off == 0:
        raise SystemExit("D8 fixture has no encoded static_values array")
    values = read_encoded_array(dex, static_values_off)
    if len(values) > len(declared):
        raise SystemExit("encoded static values exceed declared static fields")
    seen = set()
    for index, (_, name, descriptor) in enumerate(declared):
        expected = EXPECTED_ENCODED.get(name)
        if expected is None:
            raise SystemExit(f"unexpected ColorMath static field: {name}")
        expected_type, expected_value = expected
        if DESCRIPTOR_TYPES.get(descriptor) != expected_type:
            raise SystemExit(f"unexpected descriptor for {name}: {descriptor}")
        if index < len(values):
            actual_type, actual_value = values[index]
        else:
            actual_type = expected_type
            actual_value = False if expected_type == "boolean" else 0
        if (actual_type, actual_value) != (expected_type, expected_value):
            raise SystemExit(
                f"encoded value mismatch for {name}: expected "
                f"{expected_type} {expected_value!r}, got "
                f"{actual_type} {actual_value!r}"
            )
        seen.add(name)
    if seen != set(EXPECTED_ENCODED):
        raise SystemExit(
            "ColorMath static fields missing: "
            + ", ".join(sorted(set(EXPECTED_ENCODED) - seen))
        )



def malformed_control(source, target, attack):
    with zipfile.ZipFile(source) as original:
        dex = bytearray(original.read("classes.dex"))
        # This is a deliberately malformed owned compiler output, *not* a
        # publisher APK or signature bypass. Recompute only the DEX integrity
        # header so the parser reaches the exact structural control.
        strings = read_strings(dex)
        types = read_types(dex, strings)
        count, class_off = struct.unpack_from("<II", dex, 0x60)
        idx = next(i for i in range(count) if
                   types[struct.unpack_from("<I", dex, class_off + i * 32)[0]]
                   == "Ldev/armr/paperlantern/ColorMath;")
        field_offset = class_off + idx * 32 + 28
        array_off = struct.unpack_from("<I", dex, field_offset)[0]
        if attack == "interior":
            struct.pack_into("<I", dex, field_offset, array_off + 1)
        elif attack == "wrong-type":
            _, at = read_uleb(dex, array_off)
            # VALUE_BYTE -5 becomes VALUE_INT -5 with the same width.
            # The stored type must still exactly match B.
            if dex[at] != 0:
                raise SystemExit("unexpected actual D8 first ColorMath encoded field")
            dex[at] = 0x04
        else:
            raise AssertionError(attack)
        dex[12:32] = hashlib.sha1(dex[32:]).digest()
        struct.pack_into("<I", dex, 8, zlib.adler32(dex[12:]))
        with zipfile.ZipFile(target, "x", compression=zipfile.ZIP_DEFLATED) as out:
            for info in original.infolist():
                out.writestr(info.filename, dex if info.filename == "classes.dex" else original.read(info))

def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("armr", type=Path)
    parser.add_argument("--d8-classpath", required=True, type=Path)
    args = parser.parse_args()
    launcher = str(args.armr.resolve(strict=True))
    compiler = str(args.d8_classpath.resolve(strict=True))
    marker = 'android_log_info tag="STATIC_FIELDS" message="encoded values, once-only initialization, distinct slots"'
    with tempfile.TemporaryDirectory() as temp:
        work = Path(temp)
        def compile_variant(variant):
            target = work / (variant + ".apk")
            checked("D8 compile " + variant, invoke([
                sys.executable, str(ROOT / "fixtures/migration/dex-activity/build_d8_app.py"),
                "--d8-classpath", compiler, "--variant", variant, "--output", str(target)]))
            return target
        apk = compile_variant("family-static-fields")
        verify_encoded_values(apk)
        library = work / "static-library"
        checked("prepare actual static field fixture", invoke([
            launcher, "prepare-managed", "--trusted-owned-apk", str(apk), str(library)]))
        for launch in (1, 2):
            run = checked(f"run actual static fixture launch {launch}", invoke(
                [launcher, "run", "app", "--wait", "--trusted-owned-apk"],
                {**os.environ, "ARMR_HOME": str(library)}))
            output = combined(run)
            if output.splitlines().count(marker) != 1 or "phase=destroyed_after_finish" not in output:
                raise SystemExit(f"Static proof failed launch {launch}:\n{output}")
            print(f"Actual D8 static primitive defaults/encoded values/once-only root+utility initialization and reset passed launch {launch}")
        controls = []
        for variant in ("family-static-init", "family-static-host-clinit"):
            controls.append((compile_variant(variant), "unsupported class initializer opcode"))
        for attack, reason in (("interior", "not an encoded-array boundary"), ("wrong-type", "static value type does not match")):
            target = work / (attack + ".apk")
            malformed_control(apk, target, attack)
            controls.append((target, reason))
        for candidate, reason in controls:
            refused = work / (candidate.stem + "-refused")
            details = invoke([launcher, "prepare-managed", "--trusted-owned-apk", str(candidate), str(refused)])
            if details.returncode == 0 or refused.exists() or reason not in combined(details).lower():
                raise SystemExit(f"Unsafe static initializer control not refused with '{reason}':\n{combined(details)}")
            print(f"Actual DEX control refused before staging: {candidate.stem}: {reason}")

if __name__ == "__main__":
    main()
