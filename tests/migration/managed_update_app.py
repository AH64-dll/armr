#!/usr/bin/env python3
"""Update an owned managed fixture through the ordinary CLI into one library.

Usage: python3 tests/migration/managed_update_app.py PATH/TO/built/armr
Both APKs are unsigned source-generated fixtures. This is not a signed
publisher-update or real-app certification test.
"""
import os
import runpy
import sys
import tempfile
import zipfile
from pathlib import Path
from managed_range_app import BUILDER, EXPECTED, checked, combined, invoke, observed_signals


def snapshot(root):
    if not root.exists():
        return {}
    return {
        path.relative_to(root).as_posix(): path.read_bytes()
        for path in sorted(root.rglob("*"))
        if path.is_file()
    }


def build_apk(path, fixture, package, version_code):
    axml = fixture["manifest"](package=package, version_code=version_code)
    dex = fixture["assemble"](package=package)
    with zipfile.ZipFile(path, "x", allowZip64=False) as out:
        for name, contents in (("AndroidManifest.xml", axml), ("classes.dex", dex)):
            info = zipfile.ZipInfo(name, (2000, 1, 1, 0, 0, 0))
            info.external_attr = 0o100644 << 16
            out.writestr(info, contents)


def armr_env(library):
    env = os.environ.copy()
    env["ARMR_HOME"] = str(library.resolve())
    return env


def import_apk(armr, library, apk):
    return invoke(
        [str(armr), "import", "app", str(apk), "--force"],
        armr_env(library),
    )


def run_app(armr, library):
    result = checked("run app", invoke(
        [str(armr), "run", "app", "--wait", "--trusted-owned-apk"],
        armr_env(library),
    ))
    signals = observed_signals(combined(result))
    if signals != EXPECTED:
        raise SystemExit(
            "run app missing required observations: "
            f"expected={sorted(EXPECTED)} observed={sorted(signals)}\n"
            + combined(result)
        )


def main():
    if len(sys.argv) != 2:
        raise SystemExit(f"usage: {Path(sys.argv[0]).name} PATH_TO_BUILT_ARMR")
    armr = Path(sys.argv[1]).resolve()
    if not armr.is_file() or not BUILDER.is_file():
        raise SystemExit(f"need built armr executable and {BUILDER}")

    fixture = runpy.run_path(str(BUILDER))
    package = fixture["PACKAGE"]
    wrong_package = package + ".wrong"

    with tempfile.TemporaryDirectory(prefix="armr-managed-update-") as raw:
        tmp = Path(raw)
        v1_apk = tmp / "owned-v1.apk"
        v2_apk = tmp / "owned-v2.apk"
        wrong_apk = tmp / "owned-wrong-package.apk"
        build_apk(v1_apk, fixture, package, 1)
        build_apk(v2_apk, fixture, package, 2)
        build_apk(wrong_apk, fixture, wrong_package, 2)
        v1_bytes = v1_apk.read_bytes()
        v2_bytes = v2_apk.read_bytes()
        if v1_bytes == v2_bytes:
            raise SystemExit("version fixture generation did not change the APK")

        library = tmp / "library"
        checked("prepare managed v1", invoke(
            [str(armr), "prepare-managed", "--trusted-owned-apk",
             str(v1_apk), str(library)]))

        payload = library / "payload"
        saves = library / "saves"
        v1_payload = {"base.apk": v1_bytes}
        if snapshot(payload) != v1_payload:
            raise SystemExit("prepare-managed did not install only the v1 APK as base.apk")

        run_app(armr, library)

        unicode_save = saves / "玩家" / "进度-😀.bin"
        unicode_save.parent.mkdir(parents=True)
        unicode_save.write_bytes("保留的存档 ✅\n".encode("utf-8") + b"\x00\xff\x10")
        (saves / "settings.json").write_bytes(b'{"volume":7}\n')
        save_before = snapshot(saves)

        # The other app is independently valid. A refusal must be for
        # identity, not a DEX/manifest mismatch in an invalid negative fixture.
        other = tmp / "other"
        checked("prepare alternate app", invoke(
            [str(armr), "prepare-managed", "--trusted-owned-apk", str(wrong_apk), str(other)]))
        run_app(armr, other)
        wrong = import_apk(armr, library, wrong_apk)
        if wrong.returncode == 0:
            raise SystemExit("wrong-package forced update unexpectedly succeeded")
        if "package" not in combined(wrong).lower():
            raise SystemExit("wrong-package update failed without a package error\n"
                             + combined(wrong))
        if snapshot(payload) != v1_payload:
            raise SystemExit("wrong-package update changed the installed payload")
        if snapshot(saves) != save_before:
            raise SystemExit("wrong-package update changed save data")

        checked("forced update to v2", import_apk(armr, library, v2_apk))
        v2_payload = {"base.apk": v2_bytes}
        if snapshot(payload) != v2_payload:
            raise SystemExit(
                "ordinary forced import did not replace the payload with only the v2 APK"
            )
        if snapshot(saves) != save_before:
            raise SystemExit("successful update changed save data")

        for attempt in ("first", "second"):
            run_app(armr, library)
            if snapshot(saves) != save_before:
                raise SystemExit(f"{attempt} launch after update changed save data")
            if snapshot(saves).get("玩家/进度-😀.bin") != save_before["玩家/进度-😀.bin"]:
                raise SystemExit("Unicode save file bytes were not retained")

        print("managed update: v1 launched; wrong package refused; v2 imported; "
              "v2 launched twice; saves retained")


if __name__ == "__main__":
    main()
