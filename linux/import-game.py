#!/usr/bin/env python3
"""Stage an Android game package (.apk, .xapk or .apks) for ARMR on Linux.

Linux counterpart of windows/Import-ArmrGame.ps1, with the same rules:
reads games/<id>.profile, extracts the package into the profile's payload
directory (64-bit ARM libraries only), creates the data directory, and runs
the per-game import steps the profile declares (import_repack_stored and
import_extract). Save data in the data directory is never touched.
Re-importing over an existing payload needs --force.

You must supply your own legally obtained copy of the game. ARMR does not
download or distribute game files.

Example:
    linux/import-game.py --game pvz1 --package ~/Downloads/pvz-free.xapk
"""
import argparse
import io
import json
import os
import re
import shutil
import sys
import zipfile

REPO = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
FOREIGN_ABI = re.compile(r"^lib/(armeabi|armeabi-v7a|x86|x86_64|mips|mips64)/")
FOREIGN_SPLIT = re.compile(
    r"^config\.(armeabi|armeabi_v7a|x86|x86_64|mips|mips64)\.apk$")


def profile_values(path, key):
    values = []
    with open(path, encoding="utf-8") as handle:
        for line in handle:
            line = line.split("#", 1)[0].strip()
            match = re.match(r"^([A-Za-z_]+)\s*=\s*(.+?)$", line)
            if match and match.group(1) == key:
                values.append(match.group(2).strip())
    return values


def resolve_profile_dir(value):
    data_home = os.environ.get(
        "XDG_DATA_HOME", os.path.join(os.path.expanduser("~"), ".local", "share"))
    value = value.replace("{localappdata}", data_home).replace("{repo}", REPO)
    if not os.path.isabs(value):
        value = os.path.join(REPO, value)
    return os.path.abspath(value)


def safe_destination(root, entry_name):
    destination = os.path.abspath(os.path.join(root, entry_name))
    if not destination.startswith(root.rstrip(os.sep) + os.sep):
        raise SystemExit(f"Refusing archive entry outside the payload: {entry_name}")
    return destination


def extract_entry(archive, entry, destination):
    os.makedirs(os.path.dirname(destination), exist_ok=True)
    with archive.open(entry) as source, open(destination, "wb") as target:
        shutil.copyfileobj(source, target, 1024 * 1024)


def expand_apk(apk, payload_root):
    count = 0
    for entry in apk.infolist():
        name = entry.filename.replace("\\", "/")
        if name.endswith("/") or FOREIGN_ABI.match(name):
            continue
        extract_entry(apk, entry, safe_destination(payload_root, name))
        count += 1
    return count


def main():
    parser = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    parser.add_argument("--game", required=True)
    parser.add_argument("--package", required=True)
    parser.add_argument("--force", action="store_true")
    args = parser.parse_args()

    profile_path = os.path.join(REPO, "games", f"{args.game}.profile")
    if not os.path.isfile(profile_path):
        known = sorted(name[:-8] for name in os.listdir(os.path.join(REPO, "games"))
                       if name.endswith(".profile"))
        raise SystemExit(f"No profile games/{args.game}.profile. "
                         f"Known games: {', '.join(known)}")
    package = os.path.abspath(os.path.expanduser(args.package))
    if not os.path.isfile(package):
        raise SystemExit(f"Package not found: {package}")

    first = lambda key: (profile_values(profile_path, key) or [None])[0]
    payload_value, data_value = first("payload_dir"), first("data_dir")
    root_lib, package_name = first("root_lib"), first("package_name")
    if not payload_value or not data_value or not root_lib:
        raise SystemExit(f"games/{args.game}.profile needs payload_dir, data_dir and root_lib.")
    payload_root = resolve_profile_dir(payload_value)
    data_root = resolve_profile_dir(data_value)

    if os.path.isdir(payload_root) and os.listdir(payload_root):
        if not args.force:
            raise SystemExit(f"Payload already staged at {payload_root}. Re-run with "
                             "--force to replace it (save data is kept).")
        shutil.rmtree(payload_root)
    os.makedirs(payload_root, exist_ok=True)
    os.makedirs(data_root, exist_ok=True)

    print(f"Importing {os.path.basename(package)} as '{args.game}'")
    files = 0
    with zipfile.ZipFile(package) as outer:
        inner = [e for e in outer.infolist()
                 if "/" not in e.filename and e.filename.endswith(".apk")]
        if not inner:
            files += expand_apk(outer, payload_root)
        else:
            if package_name and "manifest.json" in outer.namelist():
                manifest = json.loads(outer.read("manifest.json"))
                if manifest.get("package_name") not in (None, package_name):
                    print(f"warning: package is {manifest['package_name']} but the "
                          f"profile expects {package_name}.", file=sys.stderr)
            ordered = ([e for e in inner if not e.filename.startswith("config.")] +
                       [e for e in inner if e.filename.startswith("config.")
                        and not FOREIGN_SPLIT.match(e.filename)])
            for entry in ordered:
                print(f"  extracting {entry.filename}")
                with zipfile.ZipFile(io.BytesIO(outer.read(entry))) as apk:
                    files += expand_apk(apk, payload_root)
            for entry in outer.infolist():
                if entry.filename.startswith("Android/obb/") and entry.filename.endswith(".obb"):
                    print(f"  extracting {entry.filename}")
                    extract_entry(outer, entry, safe_destination(payload_root, entry.filename))
                    files += 1

    if not os.path.isfile(os.path.join(payload_root, root_lib)):
        raise SystemExit(f"The package has no {root_lib}. ARMR needs the 64-bit ARM "
                         "(arm64-v8a) build of this game.")

    for target in profile_values(profile_path, "import_repack_stored"):
        archive = safe_destination(payload_root, target)
        if not os.path.isfile(archive):
            raise SystemExit(f"import_repack_stored: {target} not found in the payload.")
        print(f"  storing {target} uncompressed")
        temp = archive + ".tmp"
        with zipfile.ZipFile(archive) as source, \
                zipfile.ZipFile(temp, "w", zipfile.ZIP_STORED) as out:
            for entry in source.infolist():
                copy = zipfile.ZipInfo(entry.filename, entry.date_time)
                copy.compress_type = zipfile.ZIP_STORED
                if entry.filename.endswith("/"):
                    out.writestr(copy, b"")
                    continue
                with source.open(entry) as reader, out.open(copy, "w") as writer:
                    shutil.copyfileobj(reader, writer, 1024 * 1024)
        os.replace(temp, archive)

    for step in profile_values(profile_path, "import_extract"):
        parts = [part.strip() for part in step.split("|")]
        if len(parts) != 3:
            raise SystemExit(f"import_extract must be <payload zip>|<entry>|<data file>: {step}")
        archive = safe_destination(payload_root, parts[0])
        output = safe_destination(data_root, parts[2])
        with zipfile.ZipFile(archive) as source:
            try:
                entry = source.getinfo(parts[1])
            except KeyError:
                raise SystemExit(f"import_extract: {parts[1]} not found in {parts[0]}.")
            print(f"  extracting {parts[1]} -> data/{parts[2]}")
            extract_entry(source, entry, output)

    print(f"Staged {files} files.")
    print(f"  payload: {payload_root}")
    print(f"  data   : {data_root}")
    print(f"Launch it with: linux/start-game.sh {args.game}")


if __name__ == "__main__":
    main()
