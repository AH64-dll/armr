#!/usr/bin/env python3
"""Matched local benchmark of the bundled upstream Android Snake; no network or existing saves."""
import argparse
import collections
import hashlib
import json
import os
from pathlib import Path
import re
import shutil
import statistics
import subprocess
import sys
import tempfile
import time

APKHASH = "0fcf0fce27f36498e44ce0c3aff733bfe2d70f301d5b4a9905a23073ba946426"

def digest(path):
    with path.open("rb") as f:
        h = hashlib.sha256()
        for chunk in iter(lambda: f.read(1 << 20), b""):
            h.update(chunk)
        return h.hexdigest()

def main():
    p = argparse.ArgumentParser(description=__doc__)
    p.add_argument("package", type=Path, help="extracted, trusted Linux or Windows package with examples/raylib_snake")
    p.add_argument("--out", type=Path, required=True, help="new output directory for receipts, never an existing game library")
    p.add_argument("--pairs", type=int, default=4, choices=range(2, 11))
    p.add_argument("--seconds", type=int, default=6, choices=range(4, 31))
    p.add_argument("--linux-offscreen", action="store_true", help="software EGL; not a visible desktop or hardware benchmark")
    a = p.parse_args()
    win = os.name == "nt"
    if a.linux_offscreen and not sys.platform.startswith("linux"):
        p.error("--linux-offscreen is for Linux only")
    root = a.package.resolve()
    example = root / "examples/raylib_snake"
    apk = example / "raysnake.apk"
    cli = root / "bin" / ("armr.exe" if win else "armr")
    host = root / "bin" / ("ArmrCtrEntryProbe.exe" if win else "ArmrCtrEntryProbe")
    if digest(apk) != APKHASH:
        p.error("not the independently checked Android Snake shipped with this package")
    out = a.out.resolve()
    out.mkdir(parents=True, exist_ok=False)
    facts = {"version": 1, "checkpoint": (root / "BUILD-COMMIT").read_text().strip(),
             "apk_sha256": APKHASH, "cli_sha256": digest(cli), "host_sha256": digest(host),
             "os": sys.platform, "software_offscreen_requested": a.linux_offscreen,
             "seconds_per_run": a.seconds, "input": "no input; unchanged Android Snake",
             "pairs": a.pairs, "rows": []}
    shell = {k: v for k, v in os.environ.items() if not k.upper().startswith(("ARMR_", "ISOMR_"))}
    shell["ARMR_BUILD_DIR"] = str(root / "bin")
    shell["ARMR_AUDIO"] = "0"  # This original game has no audio resources.
    shell["ARMR_REPORT_MEMORY_PATH"] = "1"
    if not win:
        shell["LD_LIBRARY_PATH"] = os.pathsep.join(filter(None, (str(root / "lib"), shell.get("LD_LIBRARY_PATH"))))
    if a.linux_offscreen:
        shell.update(SDL_VIDEODRIVER="offscreen", ISOMR_ALLOW_SOFTWARE_GLES="1", LIBGL_ALWAYS_SOFTWARE="1")
    with tempfile.TemporaryDirectory(prefix="armr-owned-snake-") as temp:
        game = Path(temp)
        (game / "games").mkdir()
        shutil.copyfile(example / "games/raysnake.profile", game / "games/raysnake.profile")
        shell["ARMR_HOME"] = temp
        def run(args, env, name):
            started = time.monotonic()
            receipt = subprocess.run([str(cli), *args], cwd=root, env=env, timeout=a.seconds+75,
                                     stdout=subprocess.PIPE, stderr=subprocess.STDOUT)
            elapsed = time.monotonic()-started
            (out / (name + ".log")).write_bytes(receipt.stdout)
            if receipt.returncode:
                raise SystemExit(f"{name}: armr exited {receipt.returncode}; see its log")
            return receipt.stdout.decode("utf-8", errors="replace"), elapsed
        run(["import", "raysnake", str(apk)], shell, "import")
        def trial(mode, n, warm=False):
            env = shell.copy()
            if mode == "checked":
                env["ARMR_NO_DIRECT_TABLE"] = "1"
            name = f"{'warm' if warm else 'trial'}-{n:02}-{mode}"
            t, wall = run(["run", "raysnake", "--wait", f"native-render-timeout={a.seconds}"], env, name)
            paths = collections.Counter(re.findall(r"ARMR_MEMORY_PATH mode=([\w-]+)", t))
            expected = "direct-eligible" if mode == "direct" else "checked-requested"
            if set(paths) != {expected}:
                raise SystemExit(f"{name}: measured wrong/ambiguous memory path: {dict(paths)}")
            if "ARMR_NATIVE_ACTIVITY_SHUTDOWN=pass" not in t or "Window closed successfully" not in t:
                raise SystemExit(f"{name}: no clean shutdown of the original game")
            game_summary = re.search(r"ARMR_NATIVE_ACTIVITY=pass frames=(\d+)", t)
            if not game_summary:
                raise SystemExit(f"{name}: missing guest frame count")
            renders = re.findall(r"ISOMR_EGL_RENDERER name=(.+?) hardware=(\d+)", t)
            costs = [dict(re.findall(r"([a-zA-Z0-9_]+)=([^ ]+)", x)) for x in t.splitlines() if x.startswith("ISOMR_PRESENT_COST ")]
            windows = [dict(samples=int(x["frame_samples"]), p50_ms=float(x["p50_ms"]), p95_ms=float(x["p95_ms"]), p99_ms=float(x["p99_ms"]))
                       for x in costs if "p95_ms" in x]
            if not renders or not windows:
                raise SystemExit(f"{name}: renderer or complete interval window missing; try a longer run")
            row = {"mode": mode, "index": n, "warmup": warm, "path_counts": dict(paths),
                   "renderer": renders[0][0], "reported_hardware": int(renders[0][1]),
                   "game_frames": int(game_summary[1]), "wall_seconds_including_start_stop": round(wall, 4),
                   "host_interval_windows": windows}
            facts["rows"].append(row)
            (out / "results.json").write_text(json.dumps(facts, indent=2))
            print(name, row["game_frames"], "frames;", windows[0]["p95_ms"], "ms first-window p95", flush=True)
        trial("direct", 0, True)
        trial("checked", 1, True)
        for i in range(a.pairs):
            for j, mode in enumerate(("direct", "checked") if i % 2 == 0 else ("checked","direct")):
                trial(mode, i * 2 + j)
        state, _ = run(["list"], shell, "final-state")
        if not re.search(r"raysnake\s+ready\b", state, re.I): raise SystemExit("game did not return Ready")
    valid = [r for r in facts["rows"] if not r["warmup"]]
    if len({(r["renderer"], r["reported_hardware"]) for r in facts["rows"]}) != 1:
        raise SystemExit("renderer changed between runs; no comparison")
    facts["summary"] = {}
    for mode in ("direct", "checked"):
        rows=[r for r in valid if r["mode"] == mode]
        facts["summary"][mode] = {"median_game_frames": statistics.median(r["game_frames"] for r in rows),
            "median_first_window_p95_ms": statistics.median(r["host_interval_windows"][0]["p95_ms"] for r in rows)}
    facts["scope"] = "No arbitrary APKs; no gameplay FPS conclusion across hosts or titles. Intervals are host-paced, not GPU timing."
    (out / "results.json").write_text(json.dumps(facts, indent=2)+"\n")
    print(json.dumps(facts["summary"],indent=2))

if __name__ == "__main__": main()
