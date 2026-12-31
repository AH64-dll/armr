#!/usr/bin/env python3
"""Compare two unpacked ARMR Linux releases with the same Waving Cubes Android APK."""
import argparse
import hashlib
import json
import os
import re
import shutil
import statistics
import subprocess
import tempfile
import time
from pathlib import Path


def sha(path):
    with path.open("rb") as f:
        return hashlib.file_digest(f, "sha256").hexdigest()


def main():
    p = argparse.ArgumentParser(description=__doc__)
    for name in ("baseline", "candidate", "out"):
        p.add_argument("--" + name, type=Path, required=True)
    p.add_argument("--seconds", type=int, default=8, choices=range(6, 61))
    args = p.parse_args()
    roots = {k: getattr(args, k).resolve() for k in ("baseline", "candidate")}
    ref = roots["candidate"] / "examples/waving_cubes"
    apk = ref / "wavingcubes.apk"
    profile = ref / "games/wavingcubes.profile"
    for k, r in roots.items():
        for n in ("armr", "ArmrCtrEntryProbe"):
            if not (r / "bin" / n).is_file():
                p.error(f"{k} lacks bin/{n}; provide unpacked Linux packages.")
    if not apk.is_file() or not profile.is_file():
        p.error("candidate must include the Waving Cubes example")
    out = args.out.resolve()
    out.mkdir(parents=True, exist_ok=False)
    rows = []
    facts = {"apk_sha256": sha(apk), "seconds_per_run": args.seconds, "backend": "Linux offscreen software EGL",
             "source": "same unmodified upstream raylib Android 3D APK; no input or profiling",
             "releases": {n: {"host_sha256": sha(r/"bin/ArmrCtrEntryProbe"), "cli_sha256": sha(r/"bin/armr")} for n,r in roots.items()},
             "rows": rows}
    with tempfile.TemporaryDirectory(prefix="armr-cubes-") as scratch:
        home = Path(scratch)
        (home/"games").mkdir()
        shutil.copyfile(profile, home/"games/wavingcubes.profile")
        def launch(label, argv, log):
            root = roots[label]
            env = {k:v for k,v in os.environ.items() if not k.startswith(("ARMR_", "ISOMR_"))}
            env.update(ARMR_HOME=scratch, ARMR_BUILD_DIR=str(root/"bin"), SDL_VIDEODRIVER="offscreen",
                       LIBGL_ALWAYS_SOFTWARE="1", ISOMR_ALLOW_SOFTWARE_GLES="1", ARMR_AUDIO="0",
                       LD_LIBRARY_PATH=os.pathsep.join(filter(None, (str(root/"lib"),env.get("LD_LIBRARY_PATH")))))
            t = time.monotonic()
            cp = subprocess.run([root/"bin/armr", *argv], cwd=root, env=env,
                                stdout=subprocess.PIPE, stderr=subprocess.STDOUT, timeout=args.seconds+95)
            elapsed = round(time.monotonic()-t, 3)
            (out/(log+".log")).write_bytes(cp.stdout)
            if cp.returncode:
                raise SystemExit(f"{log}: runtime returned {cp.returncode}; see the log")
            return cp.stdout.decode(errors="replace"), elapsed
        launch("candidate", ["import","wavingcubes",str(apk)], "import")
        order = [("baseline","candidate"),("baseline","candidate"),("candidate","baseline"),
                 ("candidate","baseline"),("baseline","candidate")]
        for pair, labels in enumerate(order):
            for label in labels:
                log = f"pair-{pair}-{label}"
                text, elapsed = launch(label, ["run","wavingcubes","--wait",f"native-render-timeout={args.seconds}"],log)
                m = re.search(r"ARMR_NATIVE_ACTIVITY=pass frames=(\d+) exit=timeout presentation=worker", text)
                if not m or int(m[1])==0 or "ARMR_NATIVE_ACTIVITY_SHUTDOWN=pass" not in text or "Window closed successfully" not in text:
                    raise SystemExit(f"{log}: 3D rendering and orderly worker shutdown not verified")
                state,_ = launch(label, ["list"], log+"-list")
                if not re.search(r"(?m)^wavingcubes\s+ready\b", state):
                    raise SystemExit(f"{log}: launcher failed to return to Ready")
                if pair:
                    rows.append({"pair":pair,"version":label,"frames":int(m[1]),"process_seconds":elapsed})
        facts["median_frames"] = {k:statistics.median(x["frames"] for x in rows if x["version"]==k) for k in roots}
    (out/"report.json").write_text(json.dumps(facts,indent=2)+"\n")
    print(json.dumps(facts["median_frames"]))
if __name__ == "__main__":
    main()
