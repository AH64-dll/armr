#!/usr/bin/env python3
"""Functional gates for automatic mixed-library selection in owned_mixed_run.

Usage: python3 tests/migration/auto_mixed_library.py PATH/TO/owned_mixed_run

The runner must accept `--trusted-owned-apk APK` without a logical library
argument. No binary fixtures are committed; all APKs are derived in a temporary
directory from the existing source fixture builder.
"""
import re
import subprocess
import sys
import tempfile
import zipfile
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
BUILDER = ROOT / "fixtures/migration/dex-activity/build_fixture.py"
ANSI = re.compile(r"\x1b\[[0-?]*[ -/]*[@-~]")
TIMEOUT = 120
SUMMARY = "ARMR_OWNED_MIXED_RUN "
ARM64_MEMBER = "lib/arm64-v8a/libarmr_arithmetic.so"
ADDED_MEMBER = "lib/arm64-v8a/libadded_aux.so"

IDENTITIES = {
    "original": {
        "package": "dev.armr.dexfixture",
        "tag": "ARMR_DEX_OWNED",
        "logical": "armr_arithmetic",
    },
    "alternate": {
        "package": "org.armr.calcprobe",
        "tag": "ARMR_ALT_ARITH_OK",
        "logical": "armr_calcprobe",
    },
}


def invoke(argv):
    try:
        return subprocess.run(
            argv,
            text=True,
            encoding="utf-8",
            errors="replace",
            capture_output=True,
            timeout=TIMEOUT,
        )
    except (OSError, subprocess.TimeoutExpired) as exc:
        raise SystemExit(f"could not complete {argv!r}: {exc}")


def combined(result):
    return result.stdout + "\n" + result.stderr


def clean_lines(text):
    return ANSI.sub("", text).splitlines()


def checked(stage, result):
    if result.returncode != 0:
        raise SystemExit(
            f"{stage} failed ({result.returncode})\n{combined(result)}"
        )
    return result


def summary_fields(text):
    lines = [line for line in clean_lines(text) if line.startswith(SUMMARY)]
    if len(lines) != 1:
        raise SystemExit(
            f"expected exactly one {SUMMARY.strip()} summary, got {len(lines)}\n"
            + text
        )
    fields = {}
    for match in re.finditer(r'(\w+)=("(?:[^"\\]|\\.)*"|\S+)', lines[0]):
        key, value = match.groups()
        if value.startswith('"') and value.endswith('"'):
            value = value[1:-1]
        fields[key] = value
    return fields, lines[0]


def guest_log_lines(text):
    return [line for line in clean_lines(text) if line.startswith("guest_log ")]


def success_marker(tag):
    return f'guest_log tag="{tag}" message="onCreate executed"'


def write_apk(path, members):
    with zipfile.ZipFile(path, "x", allowZip64=False) as archive:
        for name, data in members:
            info = zipfile.ZipInfo(name, (2000, 1, 1, 0, 0, 0))
            info.compress_type = zipfile.ZIP_STORED
            info.external_attr = 0o100644 << 16
            archive.writestr(info, data)


def build_fixture(tmp, name, flags):
    directory = tmp / name
    checked(
        f"{name} fixture build",
        invoke([sys.executable, str(BUILDER), "--out", str(directory), *flags]),
    )
    apk = directory / "owned-dex.apk"
    if not apk.is_file():
        raise SystemExit(f"{name} fixture build produced no APK")
    return apk


def run_auto(runner, apk):
    result = invoke([str(runner), "--trusted-owned-apk", str(apk)])
    return result, combined(result)


def assert_markers_absent(text, label):
    logs = guest_log_lines(text)
    if logs:
        raise SystemExit(f"{label} produced guest logs: {logs}\n{text}")
    for identity in IDENTITIES.values():
        if success_marker(identity["tag"]) in text:
            raise SystemExit(f"{label} produced a success marker\n{text}")


def assert_auto_success(runner, apk, identity, label):
    result, text = run_auto(runner, apk)
    if result.returncode != 0:
        raise SystemExit(
            f"{label} auto run failed ({result.returncode})\n{text}"
        )
    fields, line = summary_fields(text)
    expected = {
        "package": identity["package"],
        "logical": identity["logical"],
        "native_calls": "2",
        "finished": "true",
        "sessions_opened": "1",
        "load_requests_ok": "1",
        "guest_logs": "1",
    }
    for key, want in expected.items():
        if fields.get(key) != want:
            raise SystemExit(
                f"{label} summary field {key} expected {want!r}, "
                f"got {fields.get(key)!r}\n{text}"
            )
    logs = guest_log_lines(text)
    want_log = success_marker(identity["tag"])
    if logs != [want_log]:
        raise SystemExit(
            f"{label} guest markers expected [{want_log!r}], got {logs!r}\n{text}"
        )
    for other in IDENTITIES.values():
        if other["tag"] != identity["tag"] and success_marker(other["tag"]) in text:
            raise SystemExit(
                f"{label} emitted the wrong identity marker {other['tag']!r}\n{text}"
            )
    print(f"{label}: {line}")


def main():
    if len(sys.argv) != 2:
        raise SystemExit(
            f"usage: {Path(sys.argv[0]).name} PATH/TO/owned_mixed_run"
        )
    runner = Path(sys.argv[1]).resolve()
    if not runner.is_file() or not BUILDER.is_file():
        raise SystemExit(f"need built owned_mixed_run and {BUILDER}")

    with tempfile.TemporaryDirectory(prefix="armr-auto-mixed-") as raw:
        tmp = Path(raw)
        normal_apk = build_fixture(
            tmp, "normal-apk", ["--mixed-call"]
        )
        alternate_apk = build_fixture(
            tmp,
            "alternate-apk",
            ["--mixed-call", "--mixed-identity", "alternate"],
        )
        altered_apk = build_fixture(
            tmp,
            "altered-apk",
            ["--mixed-call", "--mixed-addend", "18"],
        )

        with zipfile.ZipFile(normal_apk) as normal_zip, \
             zipfile.ZipFile(altered_apk) as altered_zip:
            if normal_zip.read("classes.dex") != altered_zip.read("classes.dex"):
                raise SystemExit(
                    "altered immediate control changed DEX bytes unexpectedly"
                )
            normal_elf = normal_zip.read(ARM64_MEMBER)
            altered_elf = altered_zip.read(ARM64_MEMBER)
            if normal_elf == altered_elf:
                raise SystemExit(
                    "altered immediate control did not change the native ELF instruction"
                )

        assert_auto_success(runner, normal_apk, IDENTITIES["original"], "normal")
        assert_auto_success(
            runner, alternate_apk, IDENTITIES["alternate"], "alternate"
        )

        result, text = run_auto(runner, altered_apk)
        if result.returncode != 0:
            raise SystemExit(
                f"altered immediate control failed ({result.returncode})\n{text}"
            )
        fields, line = summary_fields(text)
        for key, want in {
            "package": IDENTITIES["original"]["package"],
            "logical": IDENTITIES["original"]["logical"],
            "native_calls": "1",
            "finished": "true",
            "sessions_opened": "1",
            "load_requests_ok": "1",
            "guest_logs": "0",
        }.items():
            if fields.get(key) != want:
                raise SystemExit(
                    f"altered control summary field {key} expected {want!r}, "
                    f"got {fields.get(key)!r}\n{text}"
                )
        assert_markers_absent(text, "altered control")
        print(f"altered-control: {line}")

        with zipfile.ZipFile(normal_apk) as source:
            members = [
                (info.filename, source.read(info.filename))
                for info in source.infolist()
            ]
            if not any(name == ARM64_MEMBER for name, _ in members):
                raise SystemExit("normal fixture missing its ARM64 library")
            source_elf = source.read(ARM64_MEMBER)
        ambiguous_apk = tmp / "ambiguous.apk"
        write_apk(ambiguous_apk, members + [(ADDED_MEMBER, source_elf)])
        with zipfile.ZipFile(ambiguous_apk) as archive:
            arm64_names = sorted(
                name for name in archive.namelist()
                if name.startswith("lib/arm64-v8a/")
            )
        if arm64_names != sorted([ARM64_MEMBER, ADDED_MEMBER]):
            raise SystemExit(
                f"ambiguous fixture has unexpected ARM64 members: {arm64_names}"
            )
        result, text = run_auto(runner, ambiguous_apk)
        if result.returncode == 0:
            raise SystemExit(
                f"ambiguous two-library APK was accepted\n{text}"
            )
        assert_markers_absent(text, "ambiguous archive")
        if SUMMARY.strip() in text:
            raise SystemExit(
                f"ambiguous archive reported a run summary\n{text}"
            )
        if not re.search(
            r"ambig|multiple|more than one|more than 1|found (?:2|two)|"
            r"exactly one.*librar|two .*librar|conflict",
            text,
            flags=re.IGNORECASE,
        ):
            raise SystemExit(
                "ambiguous archive did not report an explicit ambiguity refusal\n"
                + text
            )
        print("ambiguous-two-library: refused before guest output")

        no_elf_apk = tmp / "no-elf.apk"
        write_apk(
            no_elf_apk,
            [
                (name, data)
                for name, data in members
                if not name.startswith("lib/arm64-v8a/")
            ],
        )
        result, text = run_auto(runner, no_elf_apk)
        if result.returncode == 0:
            raise SystemExit(f"no-ELF APK was accepted\n{text}")
        assert_markers_absent(text, "no-ELF archive")
        if SUMMARY.strip() in text:
            raise SystemExit(f"no-ELF archive reported a run summary\n{text}")
        if not re.search(r"elf|arm64|native|librar", text, flags=re.IGNORECASE):
            raise SystemExit(
                f"no-ELF archive failed without a relevant refusal\n{text}"
            )
        print("no-elf: refused before guest output")


if __name__ == "__main__":
    main()
