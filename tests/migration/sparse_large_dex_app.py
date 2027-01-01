#!/usr/bin/env python3
"""Real large dormant DEX, bounded selected Activity, transactional refusals."""
import argparse
import hashlib
import os
from pathlib import Path
import shutil
import struct
import sys
import tempfile
import zipfile

from managed_range_app import ROOT, checked, combined, invoke
from reachable_activity_app import run, malformed_destroy_host_count

# Exceed both former whole-table caps without changing executable budgets.
CLASSES = 2050
METHODS = 8

def compile_cold(work, compiler, reserved=False):
    src = work / "Cold.java"
    out = work / "classes"
    out.mkdir()
    if reserved:
        src.write_text("package javax.armr; final class Cold { static int inert(){return 7;} }",
                       encoding="utf-8")
    else:
        with src.open("w", encoding="utf-8") as f:
            f.write("package dev.armr.paperlantern.cold;\n")
            for n in range(CLASSES):
                f.write(f"final class Cold{n:04d} {{\n")
                for m in range(METHODS):
                    f.write(f"static String cold{n:04d}_{m}(){{return \"cold-{n:04d}-{m}\";}}\n")
                f.write("}\n")
    javac = ["javac"] if shutil.which("javac") else ["java", "-m", "jdk.compiler/com.sun.tools.javac.Main"]
    checked("javac cold declarations", invoke([*javac, "-g:none", "-source", "8", "-target", "8",
                                                    "-d", str(out), str(src)]))
    jar = work / "classes.jar"
    with zipfile.ZipFile(jar, "x", compression=zipfile.ZIP_DEFLATED) as z:
        for path in sorted(out.rglob("*.class")):
            z.write(path, path.relative_to(out).as_posix())
    dex = work / "dex"
    dex.mkdir()
    checked("D8 cold declarations", invoke(["java", "-Xmx768m", "-cp", compiler,
        "com.android.tools.r8.D8", "--min-api", "26", "--output", str(dex), str(jar)]))
    if list(dex.iterdir()) != [dex / "classes.dex"]:
        raise SystemExit("Expected one genuine D8 member")
    raw = (dex / "classes.dex").read_bytes()
    classes, methods, strings = (struct.unpack_from("<I", raw, at)[0] for at in (0x60, 0x58, 0x38))
    if not reserved and (classes != CLASSES or methods <= 16384 or strings <= 16384 or len(raw) >= 4*1024*1024):
        raise SystemExit(f"D8 failed to retain real cold inventory: {classes}/{methods}/{strings}/{len(raw)}")
    print(f"Actual D8 cold member: classes={classes} methods={methods} strings={strings} bytes={len(raw)}")
    return raw

def append(base, target, dex):
    with zipfile.ZipFile(base) as old, zipfile.ZipFile(target, "x", compression=zipfile.ZIP_DEFLATED) as new:
        for name in old.namelist():
            new.writestr(name, old.read(name))
        new.writestr("classes4.dex", dex)

def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("armr", type=Path)
    parser.add_argument("--d8-classpath", required=True, type=Path)
    parser.add_argument("--legacy-armr", type=Path, help="optional exact prior package, read-only report")
    args = parser.parse_args()
    launcher = str(args.armr.resolve(strict=True))
    compiler = str(args.d8_classpath.resolve(strict=True))
    with tempfile.TemporaryDirectory() as temp:
        work = Path(temp)
        cold_dir = work / "cold"
        cold_dir.mkdir()
        cold = compile_cold(cold_dir, compiler)
        reserved_dir = work / "reserved"
        reserved_dir.mkdir()
        reserved = compile_cold(reserved_dir, compiler, reserved=True)
        for variant in ("reachable-activity", "reachable-activity-update"):
            apk = work / (variant + ".apk")
            checked("compile exact D8 root", invoke([sys.executable,
                str(ROOT / "fixtures/migration/dex-activity/build_d8_app.py"),
                "--d8-classpath", compiler, "--variant", variant, "--output", str(apk)]))
            large = work / ("large-" + variant + ".apk")
            append(apk, large, cold)
            report = combined(checked("source-local sparse inspection", invoke([
                launcher, "inspect-dex-admission", str(large)])))
            if ("global_linked_operands_at_index=0 " not in report
                    or "dex_sparse_admission=layout_candidate" not in report):
                raise SystemExit("Sparse source index did not admit large owned fixture:\n" + report)
            print(report)
            routes = combined(checked("large real routing", invoke([launcher, "inspect-routes", str(large)])))
            if "managed_pilot=layout_candidate" not in routes or "checked_method_bodies=7 " not in routes:
                raise SystemExit("Unexpected selected executable size:\n" + routes)
            print(next(x for x in routes.splitlines() if x.startswith("managed_pilot=")))
            if args.legacy_armr:
                previous = combined(checked("previous exact route", invoke([
                    str(args.legacy_armr.resolve(strict=True)), "inspect-routes", str(large)])))
                if ("managed_pilot=not_admitted" not in previous
                        or "bounded multi-DEX declaration pool" not in previous):
                    raise SystemExit("Prior package unexpectedly admitted large DEX:\n" + previous)
                print("Previous exact package:", next(x for x in previous.splitlines() if x.startswith("managed_pilot=")))
        original = work / "large-reachable-activity.apk"
        updated = work / "large-reachable-activity-update.apk"
        library = work / "library"
        checked("prepare large owned D8", invoke([launcher, "prepare-managed", "--trusted-owned-apk",
                                                  str(original), str(library)]))
        run(launcher, library)
        payload = library / "payload" / "base.apk"
        save = library / "saves" / "مسار-🐟.bin"
        save.write_bytes(b"sparse-cold-exact-save\x00\xff")
        before, held = payload.read_bytes(), save.read_bytes()
        env = {**os.environ, "ARMR_HOME": str(library)}
        duplicate = work / "duplicate.apk"
        shadow = work / "shadow.apk"
        bad = work / "bad-selected.apk"
        base = work / "reachable-activity.apk"
        with zipfile.ZipFile(base) as z:
            append(base, duplicate, z.read("classes3.dex"))
        append(base, shadow, reserved)
        malformed_destroy_host_count(original, bad)
        for apk, reason in ((duplicate, "duplicate class definition across dex files"),
                            (shadow, "reserved platform class"),
                            (bad, "modeled host call argument count")):
            absent = work / ("refused-" + apk.stem)
            result = invoke([launcher, "prepare-managed", "--trusted-owned-apk", str(apk), str(absent)])
            if result.returncode == 0 or absent.exists() or reason not in combined(result).lower():
                raise SystemExit("Unexpected cold admission:\n" + combined(result))
            forced = invoke([launcher, "import", "app", str(apk), "--force"], env)
            if (forced.returncode == 0 or reason not in combined(forced).lower()
                    or payload.read_bytes() != before or save.read_bytes() != held):
                raise SystemExit("Unexpected replacement or save loss:\n" + combined(forced))
            print(f"{apk.name}: cold and forced refused; exact APK and Unicode save preserved; {reason}")
        checked("large owned v2 replacement", invoke([launcher, "import", "app", str(updated), "--force"], env))
        if payload.read_bytes() != updated.read_bytes() or save.read_bytes() != held:
            raise SystemExit("Replacement or save bytes differ")
        run(launcher, library, True)
        run(launcher, library, True)
        print("Actual large owned D8 v2 archive SHA256=" + hashlib.sha256(updated.read_bytes()).hexdigest()
              + "; repeated exact updated closure, Unicode save retained.")

if __name__ == "__main__":
    main()
