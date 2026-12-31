#!/usr/bin/env python3
"""Compile and launch an original D8 Activity through the packaged Linux ARMR."""
import argparse
import os
from pathlib import Path
import re
import tempfile

from managed_range_app import ROOT, checked, combined, invoke


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("armr", type=Path)
    parser.add_argument("--d8-classpath", required=True, type=Path)
    args = parser.parse_args()
    import sys
    launcher = args.armr.resolve(strict=True)
    compiler = args.d8_classpath.resolve(strict=True)
    with tempfile.TemporaryDirectory() as temporary:
        work = Path(temporary)
        apk, library = work / "context-catalog.apk", work / "library"
        checked("compile Android Activity", invoke([
            sys.executable, str(ROOT / "fixtures/migration/dex-activity/build_d8_app.py"),
            "--d8-classpath", str(compiler), "--variant", "context-catalog", "--output", str(apk)]))
        checked("normal APK preparation", invoke([
            str(launcher), "prepare-managed", "--trusted-owned-apk", str(apk), str(library)]))
        result = checked("normal launch", invoke([
            str(launcher), "run", "app", "--wait", "--trusted-owned-apk"],
            {**os.environ, "ARMR_HOME": str(library)}))
        output = combined(result)
        identities = re.findall(
            r'android_log_info tag="identity" message="([^"\r\n]+)"', output)
        expected_identity = ["dev.armr.paperlantern"]
        events = re.findall(r'android_log_info tag="CATALOG" message="([^"\r\n]+)"', output)
        expected = ["distinct stable application context", "my manifest version is 41",
                    "Play services not installed", "app chose offline mode"]
        if (identities != expected_identity or events != expected
                or "phase=destroyed_after_finish" not in output):
            raise SystemExit(
                f"Incorrect Activity identity {identities!r}, events {events!r}, "
                f"or lifecycle:\n{output}")
        print("Actual D8 Activity lifecycle ended normally; identity="
              + identities[0] + "; " + " | ".join(events))


if __name__ == "__main__":
    main()
