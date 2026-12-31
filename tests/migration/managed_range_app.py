#!/usr/bin/env python3
"""Run the source-built control, range, high-move, shift and unused-ARM64 fixtures via armr.

Usage: python3 tests/migration/managed_range_app.py PATH/TO/built/armr
No downloads. A pass needs actual log-marker output and a lifecycle finish
from each run, not just preparation or process status. The unused-ARM64 case
must still explicitly fail when its active DEX requests that native library.
"""
import hashlib
import os
import re
import struct
import subprocess
import sys
import tempfile
import zipfile
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
BUILDER = ROOT / "fixtures/migration/dex-activity/build_fixture.py"
ANSI = re.compile(r"\x1b\[[0-?]*[ -/]*[@-~]")
EXPECTED = {"log:ARMR_DEX_OWNED:onCreate executed", "lifecycle:finished"}
TIMEOUT = 120
LARGE_ASSET_COUNT = 9
LARGE_ASSET_SIZE = 1024 * 1024
TINY_ASSET_COUNT = 128
LARGE_ASSET_PREFIX = "assets/armr_unused_bulk/asset_"
TINY_ASSET_PREFIX = "assets/armr_unused_tiny/entry_"


def stored_info(name):
    info = zipfile.ZipInfo(name, (2000, 1, 1, 0, 0, 0))
    info.compress_type = zipfile.ZIP_STORED
    info.external_attr = 0o100644 << 16
    return info


def write_large_stored(archive, name, index):
    pattern = f"ARMR deterministic unused asset {index:02d}\n".encode("ascii")
    block = (pattern * (65536 // len(pattern) + 1))[:65536]
    with archive.open(stored_info(name), "w") as member:
        remaining = LARGE_ASSET_SIZE
        while remaining:
            chunk = block[:min(remaining, len(block))]
            member.write(chunk)
            remaining -= len(chunk)


def build_large_apk(control_apk, output):
    with zipfile.ZipFile(control_apk) as source:
        control_dex = source.read("classes.dex")
        members = [(info.filename, source.read(info.filename))
                   for info in source.infolist()]
    with zipfile.ZipFile(output, "x", allowZip64=False) as archive:
        for name, data in members:
            archive.writestr(stored_info(name), data)
        for index in range(LARGE_ASSET_COUNT):
            write_large_stored(
                archive, f"{LARGE_ASSET_PREFIX}{index:02d}.bin", index
            )
        for index in range(TINY_ASSET_COUNT):
            archive.writestr(
                stored_info(f"{TINY_ASSET_PREFIX}{index:03d}.txt"),
                f"ARMR deterministic tiny asset {index:03d}\n".encode("ascii"),
            )
    with zipfile.ZipFile(output) as archive:
        infos = archive.infolist()
        if len(infos) <= 128:
            raise SystemExit(
                f"large fixture has only {len(infos)} central members"
            )
        large = [info for info in infos
                 if info.filename.startswith(LARGE_ASSET_PREFIX)]
        if (len(large) != LARGE_ASSET_COUNT
                or sum(info.file_size for info in large) <= 8 * 1024 * 1024):
            raise SystemExit(
                "large fixture does not carry more than 8MiB of STORED assets"
            )
        if any(info.compress_type != zipfile.ZIP_STORED for info in large):
            raise SystemExit("large fixture assets are not STORED")
        if archive.read("classes.dex") != control_dex:
            raise SystemExit("large fixture DEX differs from the owned control")


def streaming_sha256(path):
    digest = hashlib.sha256()
    with path.open("rb") as source:
        while True:
            chunk = source.read(1024 * 1024)
            if not chunk:
                break
            digest.update(chunk)
    return digest.hexdigest()


def retained_base_apk(library):
    matches = [path for path in library.rglob("base.apk") if path.is_file()]
    if len(matches) != 1:
        raise SystemExit(
            f"expected one retained base.apk under {library}, got {matches}"
        )
    return matches[0]


def assert_no_unpacked_unused_assets(library):
    reserved = {"armr_unused_bulk", "armr_unused_tiny"}
    basenames = {
        f"asset_{index:02d}.bin" for index in range(LARGE_ASSET_COUNT)
    }
    basenames.update(
        f"entry_{index:03d}.txt" for index in range(TINY_ASSET_COUNT)
    )
    unpacked = []
    for path in library.rglob("*"):
        if not path.is_file():
            continue
        relative = path.relative_to(library)
        if path.name in basenames or any(
                part in reserved for part in relative.parts):
            unpacked.append(str(relative))
    if unpacked:
        raise SystemExit(
            "unused archive assets were unpacked: " +
            ", ".join(sorted(unpacked))
        )


def invoke(argv, env=None):
    try:
        return subprocess.run(argv, env=env, text=True, encoding="utf-8",
                              errors="replace", capture_output=True, timeout=TIMEOUT)
    except (OSError, subprocess.TimeoutExpired) as exc:
        raise SystemExit(f"could not complete {argv!r}: {exc}")


def combined(result):
    return result.stdout + "\n" + result.stderr


def checked(stage, result):
    if result.returncode != 0:
        raise SystemExit(f"{stage} failed ({result.returncode})\n{combined(result)}")
    return result


def assert_unused_arm64(apk, requests_native):
    with zipfile.ZipFile(apk) as archive:
        dex = archive.read("classes.dex")
        elf = archive.read("lib/arm64-v8a/libarmr_unused.so")
    if (elf[:4] != b"\x7fELF" or elf[4:6] != b"\x02\x01"
            or struct.unpack_from("<H", elf, 16)[0] != 3
            or struct.unpack_from("<H", elf, 18)[0] != 183):
        raise SystemExit(f"{apk}: unused library is not an ARM64 ELF shared object")
    requested = b"loadLibrary" in dex and b"armr_unused" in dex
    if requested != requests_native:
        raise SystemExit(f"{apk}: native-request fixture mismatch")


def observed_signals(text):
    lines = ANSI.sub("", text).splitlines()
    exact = 'android_log_info tag="ARMR_DEX_OWNED" message="onCreate executed"'
    found = {"log:ARMR_DEX_OWNED:onCreate executed"} if lines.count(exact) == 1 else set()
    states = [line for line in lines if line.startswith("managed_class=")]
    if (len(states) == 1 and " phase=destroyed_after_finish " in states[0]
            and states[0].endswith(" backend=rust_bounded_pilot")
            and re.search(r" dex_instructions=[1-9][0-9]* ", states[0])):
        found.add("lifecycle:finished")
    return found


def main():
    if len(sys.argv) != 2:
        raise SystemExit(f"usage: {Path(sys.argv[0]).name} PATH_TO_BUILT_ARMR")
    armr = Path(sys.argv[1]).resolve()
    if not armr.is_file() or not BUILDER.is_file():
        raise SystemExit(f"need built armr executable and {BUILDER}")

    with tempfile.TemporaryDirectory(prefix="armr-managed-range-") as raw:
        tmp = Path(raw)
        libraries = {}
        for mode, extra in (("control", []), ("range", ["--invoke-range"]),
                            ("moves", ["--high-moves"]),
                            ("shifts", ["--int-shifts"]),
                            ("unused", ["--unused-arm64"])):
            apk_dir = tmp / f"{mode}-apk"
            checked(f"{mode} fixture build", invoke(
                [sys.executable, str(BUILDER), "--out", str(apk_dir), *extra]))
            apk = apk_dir / "owned-dex.apk"
            if not apk.is_file():
                raise SystemExit(f"{mode} fixture build produced no APK")
            if mode == "unused":
                assert_unused_arm64(apk, False)
            library = tmp / f"{mode}-library"
            checked(f"{mode} prepare", invoke(
                [str(armr), "prepare-managed", "--trusted-owned-apk",
                 str(apk), str(library)]))
            libraries[mode] = library
        results = {}
        for mode, library in libraries.items():
            env = os.environ.copy()
            env["ARMR_HOME"] = str(library.resolve())
            result = checked(f"{mode} run", invoke(
                [str(armr), "run", "app", "--wait", "--trusted-owned-apk"], env))
            signals = observed_signals(combined(result))
            if signals != EXPECTED:
                raise SystemExit(
                    f"{mode} run missing required observations: "
                    f"expected={sorted(EXPECTED)} observed={sorted(signals)}\n"
                    + combined(result))
            results[mode] = signals
            print(f"{mode}: observed {sorted(signals)}")
        if any(signals != results["control"] for signals in results.values()):
            raise SystemExit("control, range, moves, shifts and unused observations differ")

        large_apk = tmp / "large-unused-assets.apk"
        build_large_apk(tmp / "control-apk" / "owned-dex.apk", large_apk)
        large_library = tmp / "large-unused-library"
        checked("large-unused-assets prepare", invoke(
            [str(armr), "prepare-managed", "--trusted-owned-apk",
             str(large_apk), str(large_library)]))
        env = os.environ.copy()
        env["ARMR_HOME"] = str(large_library.resolve())
        result = checked("large-unused-assets run", invoke(
            [str(armr), "run", "app", "--wait", "--trusted-owned-apk"], env))
        signals = observed_signals(combined(result))
        if signals != EXPECTED:
            raise SystemExit(
                "large-unused-assets run missing required observations: "
                f"expected={sorted(EXPECTED)} observed={sorted(signals)}\n"
                + combined(result))
        retained = retained_base_apk(large_library)
        source_hash = streaming_sha256(large_apk)
        retained_hash = streaming_sha256(retained)
        if retained_hash != source_hash:
            raise SystemExit(
                "retained large base.apk is not byte-identical: "
                f"source={source_hash} retained={retained_hash}")
        assert_no_unpacked_unused_assets(large_library)
        print("large-unused-assets: observed " + str(sorted(signals)) +
              f" retained_base_apk_sha256={retained_hash} "
              "unpacked_unused_assets=0")

        negative_dir = tmp / "native-request-apk"
        checked("native-request fixture build", invoke(
            [sys.executable, str(BUILDER), "--out", str(negative_dir),
             "--unused-arm64", "--request-native"]))
        negative_apk = negative_dir / "owned-dex.apk"
        assert_unused_arm64(negative_apk, True)
        negative_library = tmp / "native-request-library"
        prepare = invoke([str(armr), "prepare-managed", "--trusted-owned-apk",
                          str(negative_apk), str(negative_library)])
        outcome = combined(prepare)
        if prepare.returncode == 0 or negative_library.exists():
            raise SystemExit("native-request must be refused before staging or execution")
        expected = "unmodeled call: java/lang/System.loadLibrary(Ljava/lang/String;)V"
        if expected not in outcome:
            raise SystemExit(f"native-request failed for an unrelated reason:\n{outcome}")
        signals = observed_signals(outcome)
        if signals:
            raise SystemExit(
                "native-request fixture emitted managed success observations: "
                f"{sorted(signals)}\n{outcome}")
        print("native-request: explicitly failed without success observations")


if __name__ == "__main__":
    main()
