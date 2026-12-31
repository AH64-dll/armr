#!/usr/bin/env python3
"""Run the source-built control, --invoke-range, --high-moves and --int-shifts fixtures via armr.

Usage: python3 tests/migration/managed_range_app.py PATH/TO/built/armr
No downloads. A pass needs actual log-marker output and a lifecycle finish
from both runs, not just successful preparation or process status.
"""
import os
import re
import subprocess
import sys
import tempfile
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
BUILDER = ROOT / "fixtures/migration/dex-activity/build_fixture.py"
ANSI = re.compile(r"\x1b\[[0-?]*[ -/]*[@-~]")
EXPECTED = {"log:ARMR_DEX_OWNED:onCreate executed", "lifecycle:finished"}
TIMEOUT = 120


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
                            ("shifts", ["--int-shifts"])):
            apk_dir = tmp / f"{mode}-apk"
            checked(f"{mode} fixture build", invoke(
                [sys.executable, str(BUILDER), "--out", str(apk_dir), *extra]))
            apk = apk_dir / "owned-dex.apk"
            if not apk.is_file():
                raise SystemExit(f"{mode} fixture build produced no APK")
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
            raise SystemExit("control, range, moves and shifts observations differ")


if __name__ == "__main__":
    main()
