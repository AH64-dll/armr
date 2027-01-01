#!/usr/bin/env python3
"""Measure an opt-in checked heap cache on the exact same Linux runtime and APK.

The workload is the unchanged raylib Waving Cubes ARM64 Android APK, 3375 cubes.
Timing runs are serial and diagnostics are separate. This is not hardware or
commercial-game FPS and never silently selects a different runtime or payload.
"""
import argparse
import hashlib
import json
import os
import platform
from pathlib import Path
import re
import resource
import shutil
import statistics
import subprocess
import tempfile
import time

APK_SHA = "3205b997a7a158e010265a327314c4094499cde25df822f8d03952ce400c712d"
PROFILE_SHA = "d07bdab2a59e0e41db51752a0d09c4dbc6902009e27c3a614499edfc714d16df"
LUA_SHA = "5168c9cbd4caeb9d6a5220f8db2f9a97feef11d2cad649f10eff4b3dfc0a3981"
STATS_KEYS = ("primary_hits", "secondary_hits", "capacity_fills", "empty_fills", "stale_fills", "noninstalls", "refused")


def digest(path):
    with path.open("rb") as f:
        return hashlib.file_digest(f, "sha256").hexdigest()


def waited_cpu():
    r = resource.getrusage(resource.RUSAGE_CHILDREN)
    return r.ru_utime + r.ru_stime


def measure(args):
    runtime, apk, profile, lua = (p.resolve(strict=True) for p in
                                 (args.runtime_dir, args.apk, args.profile, args.luajit_dir))
    if (digest(apk), digest(profile), digest(lua / "libluajit-5.1.so.2")) != (APK_SHA, PROFILE_SHA, LUA_SHA):
        raise SystemExit("Benchmark inputs are not the exact recorded APK/profile/LuaJIT")
    if digest(args.archive.resolve(strict=True)) != args.archive_sha256:
        raise SystemExit("Staged archive does not match verified archive SHA256")
    # Verify all manifested package files and refuse traversal/symlink targets.
    for line in (runtime/"SHA256SUMS").read_text().splitlines():
        expected, relative = line.split("  ",1)
        member=(runtime/relative).resolve(strict=True)
        if not member.is_relative_to(runtime) or digest(member)!=expected:
            raise SystemExit(f"Package checksum mismatch: {relative}")
    commit = (runtime/"BUILD-COMMIT").read_text().strip()
    if not re.fullmatch(r"[0-9a-f]{40}", commit):
        raise SystemExit("Missing accepted package commit receipt")
    out = args.out.resolve()
    out.mkdir(parents=True, exist_ok=False)
    facts = {
        "scope": "Same exact staged runtime; unchanged raylib Waving Cubes APK, 3375 cubes, 8s guest budget, offscreen software EGL, LP_NUM_THREADS=2, audio disabled. Not commercial or hardware FPS.",
        "build_commit": commit,
        "archive_sha256": args.archive_sha256,
        "apk_sha256": APK_SHA, "profile_sha256": PROFILE_SHA, "luajit_sha256": LUA_SHA,
        "host": platform.platform(),
        "native_host_sha256": digest(runtime/"ArmrCtrEntryProbe"),
        "cli_sha256": digest(runtime/"armr"),
        "warmups": [], "timing_runs": [], "diagnostics": [],
    }
    expected_identity=(facts["native_host_sha256"],facts["cli_sha256"],APK_SHA,PROFILE_SHA,LUA_SHA)
    def identity():
        return (digest(runtime/"ArmrCtrEntryProbe"),digest(runtime/"armr"),digest(apk),
                digest(profile),digest(lua/"libluajit-5.1.so.2"))
    def record(row):
        with (out/"attempts.jsonl").open("a",encoding="utf-8") as log:
            log.write(json.dumps(row)+"\n")
    with tempfile.TemporaryDirectory(prefix="armr-cache-pair-") as tmp:
        home = Path(tmp)
        (home/"games").mkdir()
        shutil.copyfile(profile, home/"games/wavingcubes.profile")
        env = {k:v for k,v in os.environ.items() if not k.startswith(("ARMR_", "ISOMR_"))}
        env.update(ARMR_HOME=tmp, ARMR_BUILD_DIR=str(runtime),
                   LD_LIBRARY_PATH=str(lua), SDL_VIDEODRIVER="offscreen",
                   LIBGL_ALWAYS_SOFTWARE="1", ISOMR_ALLOW_SOFTWARE_GLES="1",
                   LP_NUM_THREADS="2", ARMR_AUDIO="0", ARMR_ENABLE_FUSED_CALLBACK="0",
                   ARMR_DISABLE_FUSED_CALLBACK="1")
        cli = runtime/"armr"
        def command(argv, e):
            return subprocess.run([str(cli), *argv], cwd=home, env=e,
                                  stdout=subprocess.PIPE, stderr=subprocess.STDOUT, timeout=100)
        imported = command(["import", "wavingcubes", str(apk)], env)
        if imported.returncode: raise SystemExit(imported.stdout.decode(errors="replace")[-2000:])
        def one(label, ways, checked, diagnostic=False):
            record(dict(label=label,ways=ways,checked=checked,diagnostic=diagnostic,status="started"))
            if identity()!=expected_identity:
                raise SystemExit("Benchmark input drift before run")
            e = dict(env, ARMR_REPORT_MEMORY_PATH="1", ARMR_STARTUP_TIMING="1")
            if checked: e["ARMR_NO_DIRECT_TABLE"] = "1"
            if ways: e["ARMR_HEAP_CACHE_WAYS"] = str(ways)
            if diagnostic: e["ARMR_REPORT_HEAP_CACHE_STATS"] = "1"
            before_cpu, before_wall = waited_cpu(), time.monotonic()
            result = command(["run", "wavingcubes", "--wait"], e)
            cpu, wall = waited_cpu()-before_cpu, time.monotonic()-before_wall
            text = result.stdout.decode("utf-8", errors="replace")
            (out/(label+".log")).write_bytes(result.stdout)
            if result.returncode or identity()!=expected_identity:
                record(dict(label=label,status="failed",returncode=result.returncode,cpu_seconds=cpu,wall_seconds=wall))
                raise SystemExit(f"{label} failed or input changed, see raw log")
            path = re.findall(r"(?m)^ARMR_MEMORY_PATH mode=([\w-]+)", text)
            cb = re.findall(r"(?m)^ARMR_MEMORY_CALLBACK path=(\w+)", text)
            way = re.findall(r"(?m)^ARMR_HEAP_CACHE_PATH ways=(\d+)$", text)
            expected = "checked-requested" if checked else "direct-eligible"
            if not path or any(x != expected for x in path) or not cb or any(x != "legacy" for x in cb):
                raise SystemExit(f"{label}: wrong actual memory path/route: {path} {cb}")
            if not way or any(int(x)!=ways for x in way):
                raise SystemExit(f"{label}: missing actual cache mode: {way}")
            observed = re.findall(r"(?m)^ARMR_NATIVE_ACTIVITY=pass frames=(\d+) exit=timeout presentation=worker ", text)
            presented = re.findall(r"(?m)^ARMR_WORKER_WINDOW published=(\d+) displayed=(\d+) swaps=(\d+)$",text)
            first = re.findall(r"(?m)^ARMR_STARTUP stage=first-successful-surface-swap elapsed_us=(\d+)$", text)
            if len(observed)!=1 or not presented or not first:
                raise SystemExit(f"{label}: missing actual render/startup receipt")
            frames = int(observed[0])
            if frames <= 0 or tuple(map(int,presented[-1])) != (frames,frames,frames):
                raise SystemExit(f"{label}: incomplete presentation {frames} / {presented}")
            ready=command(["list"],env)
            if ready.returncode or not re.search(r"(?m)^wavingcubes\s+ready\b",ready.stdout.decode(errors="replace")):
                raise SystemExit(f"{label}: launcher did not return Ready")
            row = dict(label=label,ways=ways,checked=checked,diagnostic=diagnostic,
                       frames=frames,cpu_seconds=cpu,wall_seconds=wall,
                       cpu_per_frame=cpu/frames,first_swap_us=int(first[0]),memory_paths=path,
                       actual_cache_ways=list(map(int,way)))
            stats = re.findall(r"(?m)^ARMR_HEAP_CACHE_STATS ways=(\d+) direction=(read|write) " +
                                 " ".join(key+r"=(\d+)" for key in STATS_KEYS)+r"$",text)
            if diagnostic:
                if not stats or any(int(x[0])!=ways for x in stats):
                    raise SystemExit(f"{label}: diagnostic receipts absent or wrong mode")
                totals={d:{k:0 for k in STATS_KEYS} for d in ("read","write")}
                for _,d,*values in stats:
                    for k,v in zip(STATS_KEYS,values): totals[d][k]+=int(v)
                if not sum(totals[d]["primary_hits"] for d in totals):
                    raise SystemExit(f"{label}: actual heap path did not report validation hits")
                if ways==2 and not sum(totals[d]["secondary_hits"] for d in totals):
                    raise SystemExit(f"{label}: actual secondary way unexercised")
                if ways==1 and sum(totals[d]["secondary_hits"] for d in totals):
                    raise SystemExit(f"{label}: one-way diagnostic reported impossible hits")
                row["validation_totals"]=totals
            elif stats:
                raise SystemExit(f"{label}: timing run unexpectedly instrumented")
            record(dict(row,status="validated"))
            print(json.dumps(row),flush=True)
            return row
        for checked in (True,False):
            for ways in (0,2):
                facts["warmups"].append(one(f"warmup-{checked}-{ways}",ways,checked))
            for i in range(4 if checked else 2):
                order=(0,2) if i%2==0 else (2,0)
                for ways in order:
                    row=one(f"pair-{checked}-{i+1}-{ways}",ways,checked)
                    row["pair"]=i+1
                    facts["timing_runs"].append(row)
        for ways in (1,2):
            facts["diagnostics"].append(one(f"diagnostic-checked-{ways}",ways,True,True))
        facts["medians"]={}
        for checked in (True,False):
            facts["medians"][str(checked)]={}
            for ways in (0,2):
                selected=[r for r in facts["timing_runs"] if r["ways"]==ways and r["checked"]==checked]
                facts["medians"][str(checked)][str(ways)]={k:statistics.median(r[k] for r in selected)
                    for k in ("frames","cpu_per_frame","first_swap_us")}
        (out/"report.json").write_text(json.dumps(facts,indent=2)+"\n")
        print(json.dumps(facts["medians"]),flush=True)


if __name__=="__main__":
    ap=argparse.ArgumentParser(description=__doc__)
    for name in ("runtime-dir","apk","profile","luajit-dir","out","archive"):
        ap.add_argument("--"+name,type=Path,required=True)
    ap.add_argument("--archive-sha256",required=True)
    args=ap.parse_args()
    if not re.fullmatch(r"[0-9a-f]{64}",args.archive_sha256): ap.error("exact archive sha required")
    measure(args)
