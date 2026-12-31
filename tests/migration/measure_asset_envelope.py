#!/usr/bin/env python3
"""Compare Linux resource cost of two owned managed APK container workloads.

The unchanged owned managed Activity is measured as a small control APK and as
the same Activity plus deterministic inert STORED assets. This compares legal
workloads on one host, not software versions. prepare-managed and launch are
timed separately with time.perf_counter_ns around the real CLI subprocess.
Prepare includes ARMR's retained base.apk copy and any sync performed by the
CLI; launch uses the already prepared ARMR_HOME. OS caches are not dropped.
No FPS, GPU, network, or isolated DEX-parse claim is made.
"""
from __future__ import annotations

import argparse
import hashlib
import json
import math
import os
from pathlib import Path
import platform
import shutil
import statistics
import sys
import tempfile
import time
import zipfile

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE))
from managed_range_app import (
    BUILDER,
    EXPECTED,
    assert_no_unpacked_unused_assets,
    build_large_apk,
    combined,
    invoke,
    observed_signals,
    retained_base_apk,
    streaming_sha256,
)

MIN_PAIRS = 9
MAX_PAIRS = 15
MAX_WARMUP_PAIRS = 2


def summarize_ns(values: list[int]) -> dict:
    ordered = sorted(values)
    p95 = ordered[max(0, math.ceil(len(ordered) * 0.95) - 1)]
    return {
        "median_ms": statistics.median(ordered) / 1_000_000.0,
        "p95_ms": p95 / 1_000_000.0,
        "min_ms": ordered[0] / 1_000_000.0,
        "max_ms": ordered[-1] / 1_000_000.0,
    }


def dex_sha256(apk: Path) -> str:
    with zipfile.ZipFile(apk) as archive:
        return hashlib.sha256(archive.read("classes.dex")).hexdigest()


def archive_description(apk: Path) -> dict:
    with zipfile.ZipFile(apk) as archive:
        entries = len(archive.infolist())
    return {
        "apk_sha256": streaming_sha256(apk),
        "apk_bytes": apk.stat().st_size,
        "archive_entries": entries,
        "classes_dex_sha256": dex_sha256(apk),
    }


def failure_detail(result) -> str:
    detail = combined(result).strip()
    return detail[-1600:] if len(detail) > 1600 else detail


def timed_prepare(
    armr: Path, apk: Path, library: Path, label: str, expected_dex_sha: str
) -> int:
    if library.exists():
        raise SystemExit(f"{label}: fresh library path already exists: {library}")
    started = time.perf_counter_ns()
    result = invoke([
        str(armr), "prepare-managed", "--trusted-owned-apk",
        str(apk), str(library),
    ])
    elapsed_ns = time.perf_counter_ns() - started
    if result.returncode != 0 or not library.is_dir():
        raise SystemExit(
            f"{label}: prepare-managed failed (exit {result.returncode}); "
            "refusing to report timings. A CLI that rejects the large "
            "contained workload is not measured.\n" + failure_detail(result)
        )
    # Validation happens after the measured subprocess returns.
    assert_no_unpacked_unused_assets(library)
    retained = retained_base_apk(library)
    actual_dex_sha = dex_sha256(retained)
    if actual_dex_sha != expected_dex_sha:
        raise SystemExit(
            f"{label}: retained base.apk classes.dex differs from the owned "
            f"control DEX: {actual_dex_sha} != {expected_dex_sha}"
        )
    return elapsed_ns


def timed_launch(armr: Path, library: Path, label: str) -> int:
    env = os.environ.copy()
    env["ARMR_HOME"] = str(library.resolve())
    started = time.perf_counter_ns()
    result = invoke(
        [str(armr), "run", "app", "--wait", "--trusted-owned-apk"], env
    )
    elapsed_ns = time.perf_counter_ns() - started
    if result.returncode != 0:
        raise SystemExit(
            f"{label}: run failed (exit {result.returncode}); refusing to "
            "report timings.\n" + failure_detail(result)
        )
    signals = observed_signals(combined(result))
    if signals != EXPECTED:
        raise SystemExit(
            f"{label}: semantic output differs; expected={sorted(EXPECTED)} "
            f"observed={sorted(signals)}\n" + failure_detail(result)
        )
    return elapsed_ns


def main() -> None:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("armr", type=Path, help="Built Linux Rust armr CLI")
    parser.add_argument("--pairs", type=int, default=MIN_PAIRS)
    parser.add_argument("--warmup-pairs", type=int, default=1)
    args = parser.parse_args()
    if platform.system() != "Linux":
        parser.error("Linux host required")
    if not MIN_PAIRS <= args.pairs <= MAX_PAIRS or not 0 <= args.warmup_pairs <= MAX_WARMUP_PAIRS:
        parser.error(f"use {MIN_PAIRS}–{MAX_PAIRS} measured pairs and 0–{MAX_WARMUP_PAIRS} warmup pairs")
    armr = args.armr.resolve(strict=True)
    records = []
    with tempfile.TemporaryDirectory(prefix="armr-asset-cost-") as tmp:
        work = Path(tmp)
        fixture = invoke([sys.executable, str(BUILDER), "--out", str(work / "control")])
        if fixture.returncode:
            raise SystemExit("fixture build failed: " + failure_detail(fixture))
        control = work / "control" / "owned-dex.apk"
        large = work / "large.apk"
        build_large_apk(control, large)
        apks = {"control": control, "large": large}
        workloads = {k: archive_description(apk) for k, apk in apks.items()}
        dex = workloads["control"]["classes_dex_sha256"]
        if workloads["large"]["classes_dex_sha256"] != dex:
            raise SystemExit("DEX mismatch")
        for i in range(args.pairs + args.warmup_pairs):
            order = ["control", "large"] if i % 2 == 0 else ["large", "control"]
            row = {"order": order}
            for name in order:
                library = work / f"library-{i}-{name}"
                label = f"{name} pair {i}"
                prepared = timed_prepare(armr, apks[name], library, label, dex)
                launched = timed_launch(armr, library, label)
                row[name] = {"prepare": prepared, "launch": launched}
                shutil.rmtree(library)
            if i >= args.warmup_pairs:
                records.append(row)
        for k, apk in apks.items():
            if workloads[k]["apk_sha256"] != streaming_sha256(apk):
                raise SystemExit("workload changed during measurement: " + k)
    summary = {name: {action: summarize_ns([row[name][action] for row in records])
                      for action in ("prepare", "launch")} for name in ("control", "large")}
    print(json.dumps({
        "scope": "two workloads, one CLI; not software-version improvement or gameplay FPS",
        "timing": "prepare includes subprocess, original base.apk copy and sync; launch is a fresh "
                  "process against that prepared library. Mandatory semantic validation is outside each timer.",
        "cache": "inherited, not evicted; retained DEX verified before launch; discard warmup pairs",
        "kernel": platform.release(), "machine": platform.machine(), "cli_sha256": streaming_sha256(armr),
        "workloads": workloads, "measured_pairs": len(records), "warmup_pairs": args.warmup_pairs,
        "summary": summary, "samples_ns": records,
    }, separators=(",", ":")))


if __name__ == "__main__":
    main()
