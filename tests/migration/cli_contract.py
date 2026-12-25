"""Exercise the built migration CLI on newly created inspection-only packages, never executing an APK."""
from pathlib import Path
import argparse
import subprocess
import tempfile
import zipfile


def main(exe):
    executable=Path(exe).resolve(strict=True)
    count=0
    with tempfile.TemporaryDirectory() as tmp:
        root=Path(tmp)
        def run(argv, success, required=()):
            nonlocal count
            p=subprocess.run([str(executable),*argv],capture_output=True,text=True,encoding="utf-8",cwd=root,timeout=10)
            if (p.returncode==0)!=success or any(s not in p.stdout for s in required):
                raise RuntimeError(f"{argv!r}: exit {p.returncode}: {p.stdout!r} / {p.stderr!r}")
            count+=1
        run(["doctor"],True,["guest_execution=unavailable","google_services=unsupported"])
        run(["run","anything"],False)  # cannot silently report game execution
        def package(name, entries):
            with zipfile.ZipFile(root/name,"w") as z:
                for entry in entries: z.writestr(entry,b"" if entry.endswith("/") else b"QA fixture")
            return name
        run(["inspect",package("ordinary.apk",["AndroidManifest.xml","classes.dex","lib/arm64-v8a/libqa.so"])],
            True,["archive=Apk","manifest=true","dex=true","Arm64","execution=not_attempted"])
        run(["inspect",package("directories.zip",["AndroidManifest.xml/","classes.dex/","lib/x86/libqa.so/","artwork.apk/"])],
            True,["archive=OtherZip","manifest=false","dex=false","abis={}","nested_apks=0"])
        run(["inspect",package("bundle.zip",["base.apk","splits/config.arm64.apk"])],
            True,["archive=SplitBundle","nested_apks=2","execution=not_attempted"])
        run(["inspect",package("non-dex.apk",["classesXYZ.dex","AndroidManifest.xml"])],
            True,["archive=Apk","dex=false"])
        run(["inspect",package("badlayout.zip",["picture","picture/child"])],False)
        run(["inspect",package("duplicate.zip",["Title","title"])],False)
        (root/"short.zip").write_bytes(b"QA")
        run(["inspect","short.zip"],False)
        profiles=root/"profiles";profiles.mkdir()
        allowed="payload_dir=apps/qa\ndata_dir=apps/qa/data\nroot_lib=lib/arm64-v8a/libqa.so\npackage_name=org.armr.fixture\n"
        for id_,driver in (("zin","unity"),("ant","pvz")):
            (profiles/(id_+".profile")).write_text(allowed+f"id={id_}\ndriver={driver}\n",encoding="utf-8")
        run(["profile","profiles/zin.profile"],True,['id="zin"',"driver=Unity","timeout_s=600"])
        run(["list-profiles","profiles"],True,['"ant"','"zin"'])
        (root/"bad.profile").write_text(allowed+"driver=unknown\n",encoding="utf-8")
        run(["profile","bad.profile"],False)
        p=subprocess.check_output([str(executable),"list-profiles","profiles"],cwd=root,text=True,encoding="utf-8",timeout=10)
        if p.find('"ant"')>=p.find('"zin"'): raise ValueError("profile order not deterministic")
        count+=1
    print(f"PASS {count} real executable checks (metadata and fail-closed routing only; no guest execution)")


if __name__=="__main__":
    ap=argparse.ArgumentParser(__doc__)
    ap.add_argument("--exe",required=True)
    main(ap.parse_args().exe)
