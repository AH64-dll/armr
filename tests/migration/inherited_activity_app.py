#!/usr/bin/env python3
"""Exercise a source-built D8 Activity through ordinary managed prepare and run."""
import argparse
import os
from pathlib import Path
import sys
import struct
import zipfile
import tempfile
from managed_range_app import ROOT, checked, combined, invoke
from static_fields_app import read_strings, read_types


def prove_dex_placement(apk, reverse):
    expected = ["Ldev/armr/paperlantern/LanternActivity;", "Ldev/armr/sharedbase/BaseActivity;"]
    if reverse:
        expected.reverse()
    with zipfile.ZipFile(apk) as archive:
        for member, owner in zip(("classes.dex", "classes2.dex"), expected):
            data = archive.read(member)
            types = read_types(data, read_strings(data))
            count, offset = struct.unpack_from("<II", data, 0x60)
            classes = [types[struct.unpack_from("<I", data, offset + i * 32)[0]] for i in range(count)]
            if classes != [owner]:
                raise SystemExit(f"Wrong actual D8 class placement in {member}: {classes}")
            print(f"Actual {member} declaration: {owner}")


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
                                     ("inherited-activity-cross-package-fields-unsupported", False),
                                     ("inherited-activity-cross-package-statics", True),
                                     ("inherited-activity-cross-package-statics-reverse", True),
                                     ("inherited-activity-cross-package-statics-host-effect", False),
                                     ("inherited-activity-cross-package-statics-foreign-write", False)):
            apk = work / (variant + ".apk")
            library = work / (variant + "-library")
            checked("D8 compile " + variant, invoke([
                sys.executable, str(ROOT / "fixtures/migration/dex-activity/build_d8_app.py"),
                "--d8-classpath", compiler, "--variant", variant, "--output", str(apk)]))
            static_variant = variant.startswith("inherited-activity-cross-package-statics")
            if static_variant:
                prove_dex_placement(apk, variant.endswith("-reverse"))
            prep = invoke([launcher, "prepare-managed", "--trusted-owned-apk", str(apk), str(library)])
            if not transparent:
                details = combined(prep)
                if variant.endswith("-unsupported"):
                    reason = "unsupported activity base field descriptor"
                elif variant.endswith("-host-effect"):
                    reason = "unsupported class initializer opcode"
                elif variant.endswith("-foreign-write"):
                    reason = "class initializer may only read a verified base static field"
                else:
                    reason = "activity base constructor"
                if prep.returncode == 0 or library.exists() or reason not in details.lower():
                    raise SystemExit(f"Side-effecting parent or unsupported field was not explicitly refused before execution:\n{details}")
                print("Refused an unmodeled parent or unsupported inherited field before staging or executing the child.")
                continue
            checked("prepare Activity with verified forwarding superclass", prep)
            for launch in range(1, 3 if static_variant else 2):
                run = checked("run Activity with forwarding superclass", invoke(
                    [launcher, "run", "app", "--wait", "--trusted-owned-apk"],
                    {**os.environ, "ARMR_HOME": str(library)}))
                output = combined(run)
                if static_variant:
                    marker = 'android_log_info tag="INHERITED_STATIC" message="base ran before root; static and instance shadows distinct"'
                elif variant == "inherited-activity-cross-package-fields":
                    marker = 'android_log_info tag="INHERITED_FIELDS" message="shadow and inherited fields distinct"'
                else:
                    marker = 'android_log_info tag="INHERITED_CHILD" message="child activity reached"'
                if output.splitlines().count(marker) != 1 or "phase=destroyed_after_finish" not in output:
                    raise SystemExit("Expected original child code and orderly lifecycle:\n" + output)
                if static_variant:
                    print(f"Actual cross-package {variant} launch {launch}: verified base before root, static/instance shadow and fresh reset.")
                else:
                    print("Actual two-class D8 Activity logged its original marker and finished normally.")


if __name__ == "__main__":
    main()
