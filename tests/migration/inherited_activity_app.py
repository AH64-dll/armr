#!/usr/bin/env python3
"""Exercise a source-built D8 Activity through ordinary managed prepare and run."""
import argparse
import os
from pathlib import Path
import sys
import tempfile
from managed_range_app import ROOT, checked, combined, invoke


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("armr", type=Path)
    parser.add_argument("--d8-classpath", required=True, type=Path)
    args = parser.parse_args()
    launcher = str(args.armr.resolve(strict=True))
    compiler = str(args.d8_classpath.resolve(strict=True))
    with tempfile.TemporaryDirectory() as temp:
        work = Path(temp)
        for variant, transparent in (("inherited-activity", True),
                                     ("inherited-activity-unmodeled", False),
                                     ("inherited-activity-cross-package", True),
                                     ("inherited-activity-cross-package-unmodeled", False),
                                     ("inherited-activity-cross-package-fields", True),
                                     ("inherited-activity-cross-package-fields-side-effect", False),
                                     ("inherited-activity-cross-package-fields-unsupported", False)):
            apk = work / (variant + ".apk")
            library = work / (variant + "-library")
            checked("D8 compile " + variant, invoke([
                sys.executable, str(ROOT / "fixtures/migration/dex-activity/build_d8_app.py"),
                "--d8-classpath", compiler, "--variant", variant, "--output", str(apk)]))
            prep = invoke([launcher, "prepare-managed", "--trusted-owned-apk", str(apk), str(library)])
            if not transparent:
                details = combined(prep)
                reason = ('unsupported activity base field descriptor' if variant.endswith('-unsupported')
                          else 'activity base constructor')
                if prep.returncode == 0 or library.exists() or reason not in details.lower():
                    raise SystemExit(f"Side-effecting parent or unsupported field was not explicitly refused before execution:\n{details}")
                print("Refused an unmodeled parent or unsupported inherited field before staging or executing the child.")
                continue
            checked("prepare Activity with verified forwarding superclass", prep)
            run = checked("run Activity with forwarding superclass", invoke(
                [launcher, "run", "app", "--wait", "--trusted-owned-apk"],
                {**os.environ, "ARMR_HOME": str(library)}))
            output = combined(run)
            marker = ('android_log_info tag="INHERITED_FIELDS" message="shadow and inherited fields distinct"'
                      if variant == "inherited-activity-cross-package-fields"
                      else 'android_log_info tag="INHERITED_CHILD" message="child activity reached"')
            if output.splitlines().count(marker) != 1 or "phase=destroyed_after_finish" not in output:
                raise SystemExit("Expected original child code and orderly lifecycle:\n" + output)
            print("Actual two-class D8 Activity logged its original marker and finished normally.")


if __name__ == "__main__":
    main()
