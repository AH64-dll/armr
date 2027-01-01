"""Exercise ordinary Linux and Windows hosted APK upgrading with this repository's own Lantern Harbor game.

Inputs: a tested build directory containing armr/the native host and a prebuilt,
unsigned Lantern Harbor v1 APK from the project's original sources. The v2 is
assembled from its source manifest and the unchanged original NDK binary/notices.
No internet, system install, commercial package, hardware or signing service.
"""
import argparse
import os
from pathlib import Path
import re
import runpy
import struct
import subprocess
import tempfile
import xml.etree.ElementTree as ET
from zipfile import ZipFile

ROOT = Path(__file__).resolve().parents[2]
MANIFEST = "AndroidManifest.xml"
SONAME = "lib/arm64-v8a/liblantern_harbor.so"
FILES = {MANIFEST, SONAME, "META-INF/android-native-app-glue-NOTICE.txt", "META-INF/LICENSE-APACHE-2.0.txt"}
ANDROID = "{http://schemas.android.com/apk/res/android}"
SHUTDOWN = re.compile(r"worker destroy tid=\d+ frames=(\d+) selected=(\d+) taps=\d+ keys=\d+ motions=\d+ visits=(\d+) marker=\d+")


def source_update(v1, v2):
    make = runpy.run_path(str(ROOT / "fixtures/migration/native-activity/build_unsigned_fixture.py"))["make_manifest"]
    tree = ET.parse(ROOT / "examples/lantern_harbor/AndroidManifest.xml").getroot()
    if tree.get("package") != "dev.armr.lanternharbor" or tree.get(ANDROID + "versionCode") != "1":
        raise ValueError("Expected original first-party v1 source manifest")
    with ZipFile(v1) as old:
        if (set(old.namelist()) != FILES or len(old.namelist()) != len(FILES)
                or any(i.file_size > 2 * 1024 * 1024 for i in old.infolist())
                or old.read(MANIFEST) != make(root=tree)):
            raise ValueError("Not the original unsigned Lantern Harbor fixture layout and manifest")
        tree.set(ANDROID + "versionCode", "2")
        with ZipFile(v2, "x") as new:
            for item in old.infolist():
                new.writestr(item, make(root=tree) if item.filename == MANIFEST else old.read(item))
    with ZipFile(v1) as old, ZipFile(v2) as new:
        if {name for name in FILES if old.read(name) != new.read(name)} != {MANIFEST}:
            raise ValueError("Update must change only the source-built manifest")


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--runtime-dir", type=Path, required=True)
    parser.add_argument("--owned-lantern-apk", type=Path, required=True)
    args = parser.parse_args()
    build, initial = args.runtime_dir.resolve(), args.owned_lantern_apk.resolve()
    binary = build / ("armr.exe" if os.name == "nt" else "armr")
    with tempfile.TemporaryDirectory(prefix="armr-lantern-update-") as work:
        tmp = Path(work)
        home, v2 = tmp / "library", tmp / "lantern-v2.apk"
        source_update(initial, v2)
        env = dict(os.environ, ARMR_BUILD_DIR=str(build), ARMR_HOME=str(home), ARMR_AUDIO="0")
        if os.name != "nt":
            env.update(SDL_VIDEODRIVER="offscreen", LIBGL_ALWAYS_SOFTWARE="1", ISOMR_ALLOW_SOFTWARE_GLES="1")
            env.setdefault("LP_NUM_THREADS", "2")

        def call(*argv):
            result = subprocess.run([str(binary), *map(str, argv)], cwd=tmp, env=env, capture_output=True,
                                    text=True, encoding="utf-8", errors="replace", timeout=60)
            output = result.stdout + "\n" + result.stderr
            if result.returncode:
                raise RuntimeError(f"ARMR {argv[0]} failed ({result.returncode}):\n{output[-6000:]}")
            return output

        if "presentation=worker" not in call("prepare-native", "--trusted-local-apk", initial, home):
            raise RuntimeError("Normal automatic NativeActivity preparation did not select the guest's worker")
        save = home / "saves/data/dev.armr.lanternharbor/files/lantern_state.bin"
        for visit in (1, 2, 3):
            if visit == 2:
                previous = save.read_bytes()
                call("import", "app", v2, "--force")
                if save.read_bytes() != previous:
                    raise RuntimeError("Update modified the Android app's save")
                with ZipFile(v2) as archive:
                    if any((home / "payload" / n).read_bytes() != archive.read(n) for n in FILES):
                        raise RuntimeError("Installed payload does not match v2")
            output = call("run", "app", "--wait", "native-render-timeout=3")
            events = SHUTDOWN.findall(output)
            if (len(events) != 1 or int(events[0][0]) < 1 or tuple(map(int, events[0][1:])) != (2, visit)
                    or save.read_bytes() != struct.pack("<II", visit, 2)):
                raise RuntimeError(f"Missing genuine guest save/draw/restore at visit {visit}: {events!r}")
            print(f"Lantern Harbor: {events[0][0]} guest frames, game-reported and disk-verified visits={visit}, lane=2")
        print("Owned unsigned Android v1->v2 game update and next relaunch passed; not a signed publisher update.")


if __name__ == "__main__":
    main()
