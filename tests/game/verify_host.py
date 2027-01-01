"""Exercise the project's real ARM64 guest, installed CLI, and native host.

The game, its scripts, and all manipulated data are ours; this is not a
commercial-game, physical-display, input-device or audible-output test.
"""
import argparse
import hashlib
import os
from pathlib import Path
import re
import shutil
import subprocess
import tempfile
import sys
import time

HERE = Path(__file__).resolve().parent
REPO = HERE.parents[1]



def check_memory_path(log_path, checked_only=False):
    """Report configured session paths, not an instruction hit rate."""
    seen = set()
    with log_path.open(encoding="utf-8", errors="replace") as stream:
        for line in stream:
            if not line.startswith("ARMR_MEMORY_PATH "):
                continue
            parsed = re.fullmatch(r"ARMR_MEMORY_PATH mode=(direct-eligible|checked-observed|checked-requested|checked-unavailable) table_bits=(\d+)", line.strip())
            if not parsed:
                raise RuntimeError("Malformed guest-memory-path receipt")
            mode, bits = parsed[1], int(parsed[2])
            if (mode == "direct-eligible" and (checked_only or bits not in range(32, 37))) or (mode != "direct-eligible" and bits != 0):
                raise RuntimeError(f"Unexpected configured memory path {mode} ({bits})")
            seen.add((mode, bits))
    if not seen:
        raise RuntimeError("No initialized guest CPU session reported its memory path")
    print("Configured memory paths:", sorted(seen), flush=True)


def check_pacing(log_path):
    """Check the actual host's first two reports, not a target FPS."""
    rows = []
    with log_path.open(encoding="utf-8", errors="replace") as stream:
        for line in stream:
            if line.startswith("ISOMR_PRESENT_COST "):
                fields = dict(x.split("=", 1) for x in line.split()[1:])
                if int(fields["frames"]) != 120 or int(fields["frame_samples"]) != (119 if not rows else 120):
                    raise ValueError("Incorrect interval count in " + line.strip())
                values = [float(fields[k]) for k in ("p50_ms", "p95_ms", "p99_ms", "max_ms")]
                if not (0 <= values[0] <= values[1] <= values[2] <= values[3] < float("inf")):
                    raise ValueError("Invalid frame percentiles: " + line.strip())
                gdi = int(fields["gdi"])
                gdi_ms = float(fields["gdi_ms_per_frame"])
                if gdi not in (0, 1) or not (0 <= gdi_ms < float("inf")) or (not gdi and gdi_ms != 0):
                    raise ValueError("Invalid GDI cost: " + line.strip())
                rows.append(line.strip())
    if len(rows) < 2:
        raise ValueError(f"Only {len(rows)} complete pacing windows; expected at least two")
    print("Verified consecutive successful present windows:", *rows[:2], sep="\n", flush=True)


def guest_diagnostic(data, log):
    """Return only check IDs/counters from this run's self-authored guest.

    Report files may be absent on a failing host. Find and deduplicate the
    same bounded machine-readable records in console output too, even if
    several megabytes of GLES dispatch messages were written afterwards.
    """
    checks = {}
    counters = None
    for path in (log, data / "report.txt"):
        if not path.is_file():
            continue
        with path.open("rb") as stream:
            for raw in stream:
                # Prefix/suffix are controlled by our guest, not a game payload.
                line = raw[:2048].decode("ascii", errors="replace").strip()
                m = re.fullmatch(r"(?:[IEW]/armrtest: )?CHECK ([A-Za-z0-9_-]{1,100}) (pass|FAIL|fail)", line)
                if m and (m[1] in checks or len(checks) < 256):
                    failed = m[2].lower() != "pass"
                    checks[m[1]] = checks.get(m[1], False) or failed
                elif re.fullmatch(r"(?:I/armrtest: )?FRAMES \d+ TOUCHES \d+ KEYS \d+ SOUND \d+", line):
                    counters = line.removeprefix("I/armrtest: ")
    failed = sorted(name for name, bad in checks.items() if bad)
    return (f"Owned guest recorded {len(checks)} distinct checks. Failed: "
            f"{', '.join(failed) if failed else '(no failed check IDs recorded)'}. "
            f"{counters or 'No frame counters recorded.'}")


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--build-dir", type=Path, required=True)
    build = parser.parse_args().build_dir.resolve(strict=True)
    suffix = ".exe" if os.name == "nt" else ""
    cli = (build / ("armr" + suffix)).resolve(strict=True)
    host = (build / ("ArmrCtrEntryProbe" + suffix)).resolve(strict=True)
    (build / ("armr_audio_host.dll" if suffix else "libarmr_audio_host.so")).resolve(strict=True)
    package = (HERE / "build/testgame.apk").resolve(strict=True)
    with tempfile.TemporaryDirectory(prefix="armr owned guest ") as tmp:
        root = Path(tmp)
        # Preserve the test Lua script's relative reference to games/lib,
        # but never use a developer's existing ARMR_HOME, imports or saves.
        home = root / "tests/game"
        shutil.copytree(HERE / "games", home / "games")
        shutil.copytree(REPO / "games/lib", root / "games/lib")
        env = {**os.environ, "ARMR_HOME": str(home), "ARMR_BUILD_DIR": str(build),
               "ARMR_TEST_FRAMES": "240", "ARMR_REPORT_MEMORY_PATH": "1"}

        def run(*args, timeout=25, refusal=None):
            # A timed-out Windows child can inherit a pipe from the CLI. A
            # file doesn't keep subprocess.run blocked waiting for that pipe
            # to close before our finally block can stop the tracked host.
            log = home / "cli-last.log"
            with log.open("wb") as stream:
                p = subprocess.run([str(cli), *map(str, args)], cwd=home, env=env,
                                   stdout=stream, stderr=subprocess.STDOUT, timeout=timeout)
            with log.open("rb") as stream:
                stream.seek(max(0, log.stat().st_size - 65536))
                msg = stream.read().decode("utf-8", errors="replace")
            if refusal is not None:
                if p.returncode == 0 or refusal not in msg.lower():
                    raise RuntimeError(f"armr {args[0]} did not refuse for the expected reason: {msg[-1000:]}")
                return msg
            if p.returncode != 0:
                details = guest_diagnostic(home / "build/data", log) if tuple(args[:2]) == ("run", "testgame") else ""
                raise RuntimeError(f"armr {' '.join(map(str, args[:3]))}: exit {p.returncode}\n{details}\n{msg[-6000:]}")
            return msg

        run("import", "testgame", package)
        data = home / "build/data"
        # Fresh root means a DONE line from a previous job cannot satisfy us.
        try:
            run("run", "testgame", "--wait", timeout=180)
            check_memory_path(home / "cli-last.log")
            check_pacing(home / "cli-last.log")
            report = (data / "report.txt").read_text(encoding="utf-8").splitlines()
            checks = {m[1] for row in report if (m := re.fullmatch(r"CHECK (\S+) pass", row))}
            required = {"jni-string", "mixed-register-stack-call", "shaders", "draw", "touch", "sound-plays"}
            required.update({"opensl-pcm-ex-zero-channels-refused", "opensl-pcm-ex-over-cap-channels-refused"})
            required.update({"jni-transfer-empty-vs-absent", "jni-transfer-bundle-and-persistable",
                             "jni-transfer-intent-owned-replace", "jni-transfer-null-intent-preserves-state",
                             "jni-transfer-unsupported-value-honest"})
            required.update({"jni-broadcast-no-sticky", "jni-broadcast-query-overloads",
                             "jni-broadcast-null-filter", "jni-broadcast-conflicting-flags",
                             "jni-broadcast-no-fake-registration"})
            required.update({"jni-builder-owned-fluent", "jni-buffer-owned-fluent"})
            required.update({"jni-uri-components", "jni-uri-opaque-relative",
                             "jni-uri-decoded-unicode", "jni-uri-lexical-identity",
                             "jni-uri-null-parse"})
            required.update({"jni-intent-data-retained-identity", "jni-intent-data-type-clears-data",
                             "jni-intent-data-clears-type", "jni-intent-data-normalization-refusal",
                             "jni-intent-data-independent-owner"})
            if (not report or report[-1] != "DONE" or required - checks
                    or any(row.startswith("CHECK ") and not row.endswith(" pass") for row in report)):
                raise RuntimeError("Guest report incomplete or failing:\n" + "\n".join(report))
            frames = next((re.fullmatch(r"FRAMES (\d+) TOUCHES (\d+) KEYS (\d+) SOUND (\d+)", row)
                           for row in report if row.startswith("FRAMES ")), None)
            if not frames or int(frames[1]) < 240 or int(frames[2]) < 2 or int(frames[4]) <= 10:
                raise RuntimeError("Guest did not render, handle its scripted touch or drain sound buffers")
            print(f"Real owned guest: {len(checks)} distinct checks; {frames.group()}", flush=True)
            env["ARMR_TEST_FRAMES"] = "1000000"
            run("run", "testgame")
            if "running (" not in run("list"):
                raise RuntimeError("Detached native game host not tracked")
            run("stop", "testgame")
            if "ready" not in run("list"):
                raise RuntimeError("Native game host still running after stop")
            saved = data / "owned-sentinel.sav"
            saved.write_bytes(b"preserve")
            # Start the real host outside armr, as the GUI/legacy launcher does.
            # Only our own child handle is used for emergency cleanup.
            original = home / "build/payload/lib/arm64-v8a/libarmrtest.so"
            digest = hashlib.sha256(original.read_bytes()).digest()
            with (home / "direct-host.log").open("wb") as console:
                environment = {**env, "ARMR_TEST_FRAMES": "230", "ARMR_NO_DIRECT_TABLE": "1"}
                direct = subprocess.Popen([str(host), "--game", "testgame"], cwd=home, env=environment,
                                          stdout=console, stderr=subprocess.STDOUT)
                try:
                    deadline = time.monotonic() + 15
                    while "in use (other launcher)" not in run("list"):
                        if direct.poll() is not None or time.monotonic() >= deadline:
                            raise RuntimeError("CLI did not recognize the actual directly launched host")
                        time.sleep(0.05)
                    run("stop", "testgame", refusal="another launcher")
                    run("import", "testgame", package, "--force", refusal="in use")
                    run("remove", "testgame", "--saves", refusal="in use")
                    if direct.poll() is not None:
                        raise RuntimeError("Refused commands interrupted the directly launched guest")
                    if saved.read_bytes() != b"preserve" or hashlib.sha256(original.read_bytes()).digest() != digest:
                        raise RuntimeError("Refused command changed the original game or its save")
                    if direct.wait(timeout=180) != 0:
                        raise RuntimeError("Direct guest did not exit normally")
                finally:
                    if direct.poll() is None:
                        direct.kill()
                        direct.wait(timeout=15)
            check_memory_path(home / "direct-host.log", checked_only=True)
            if "ready" not in run("list"):
                raise RuntimeError("Released host left the game busy")
            print("Direct real host: CLI refused stop/replacement/deletion, preserved saves and recognized normal exit.", flush=True)
            run("remove", "testgame")
            if (home / "build/payload").exists() or saved.read_bytes() != b"preserve":
                raise RuntimeError("Normal removal did not keep the fixture's save")
            run("remove", "testgame", "--saves")
            if data.exists():
                raise RuntimeError("Explicit fixture save cleanup failed")
        finally:
            # Clean up a timed-out CLI's owned host before temporary files go away.
            if (home / ".runtime/game_testgame.pid").is_file():
                original_failure = sys.exc_info()[0] is not None
                try:
                    run("stop", "testgame")
                except (OSError, RuntimeError, subprocess.TimeoutExpired) as err:
                    if not original_failure:
                        raise
                    print(f"Owned host cleanup also failed: {err}", file=sys.stderr)
        print("Owned package imported, ran, stopped and removed; no commercial or physical hardware verdict.")


if __name__ == "__main__":
    main()
