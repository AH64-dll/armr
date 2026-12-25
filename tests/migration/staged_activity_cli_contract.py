"""Exercise the actual opt-in CLI on the exact original CPU NativeActivity fixture.
No SDK/Android installation, arbitrary ELF, account data, display or real hardware claims.
"""
import argparse
import hashlib
from pathlib import Path
import shutil
import subprocess
import sys
import tempfile
import xml.etree.ElementTree as ET
import zipfile
ROOT=Path(__file__).resolve().parents[2]
sys.path.insert(0,str(ROOT/"fixtures/migration/native-activity"))
from build_unsigned_fixture import write_package,make_manifest,URI
EXPECTED="dd513e735a8975283bc509d5552270977ca1d925ad71d1a598179908aef7dc61"
RECEIPT=("ARMR_OWNED_STAGED_ACTIVITY PASS","posts=3","pixels=192","handled=2",
         "saved=[65, 81, 49, 33, 1]","destroyed=2","display=cpu_memory_headless",
         "signature=unverified","general_apk=unsupported")


def run(exe,elf,permit_no_symlink_privilege=False,supervised=False,deadline_smoke=False):
    if hashlib.sha256(elf).hexdigest()!=EXPECTED:
        raise ValueError("not exact pinned original CPU-window fixture; refusing local execution")
    with tempfile.TemporaryDirectory() as td:
        root=Path(td)
        package=root/"own.apk"
        with package.open("xb") as f:
            write_package(f,elf,compression=zipfile.ZIP_DEFLATED)
        stage=root/"base"
        proc=subprocess.run([str(exe),"stage-apk","--authorized-local-apk",str(package),str(stage)],capture_output=True,text=True,encoding="utf-8",timeout=10)
        assert proc.returncode==0 and "staged_crc_verified=4" in proc.stdout,proc.stderr
        lib=Path("payload/lib/arm64-v8a/libarmrfixture.so")
        md=Path("payload/AndroidManifest.xml")
        assert (stage/lib).read_bytes()==elf and not (stage/"INCOMPLETE").exists()
        n=0
        not_run=[]
        def attempt(path,good=False,consent=True):
            nonlocal n
            args=[str(exe),"run-owned-activity"]
            if consent:args+=["--trusted-owned-fixture"]
            args+=[str(path)]
            r=subprocess.run(args,capture_output=True,text=True,encoding="utf-8",timeout=10)
            assert (r.returncode==0)==good,(path,r.returncode,r.stderr,r.stdout)
            if good: assert all(x in r.stdout for x in RECEIPT),r.stdout
            else: assert "ARMR_OWNED_STAGED_ACTIVITY PASS" not in r.stdout
            n+=1
        attempt(stage,True)
        attempt(stage,consent=False)
        attempt(root/"missing")
        # Independent mutation controls on fresh copies only; preserve stage base.
        def copy(name):
            return Path(shutil.copytree(stage,root/name))
        p=copy("incomplete");(p/"INCOMPLETE").write_text("deliberately incomplete")
        attempt(p)
        p=copy("missing-receipt");(p/"COMPLETE").unlink();attempt(p)
        p=copy("changed-receipt");(p/"COMPLETE").write_text("files_crc_verified=5");attempt(p)
        p=copy("changed-elf");b=bytearray(elf);b[-1]^=1;(p/lib).write_bytes(b);attempt(p)
        p=copy("truncated-elf");(p/lib).write_bytes(elf[:64]);attempt(p)
        p=copy("wrong-manifest");xml=ET.parse(ROOT/"fixtures/migration/native-activity/AndroidManifest.xml").getroot()
        xml.set("package","org.armr.ownedwrong");(p/md).write_bytes(make_manifest(root=xml));attempt(p)
        p=copy("wrong-library");xml=ET.parse(ROOT/"fixtures/migration/native-activity/AndroidManifest.xml").getroot()
        xml.find("application/activity/meta-data").set("{"+URI+"}value","wronglib");(p/md).write_bytes(make_manifest(root=xml));attempt(p)
        p=copy("has-code");xml=ET.parse(ROOT/"fixtures/migration/native-activity/AndroidManifest.xml").getroot()
        xml.find("application").set("{"+URI+"}hasCode","true");(p/md).write_bytes(make_manifest(root=xml));attempt(p)
        # Symlinks only within this isolated test directory, to original fixtures.
        def linked(path,source,scope):
            try:
                path.symlink_to(source,target_is_directory=source.is_dir())
                return True
            except OSError as e:
                # Windows Developer Mode/SeCreateSymbolicLinkPrivilege may be
                # unavailable on a standard test user. No skip for unexpected
                # filesystem errors, no Linux skips, never count it as a pass.
                if sys.platform == "win32" and permit_no_symlink_privilege and getattr(e,"winerror",None)==1314:
                    not_run.append(scope)
                    print(f"NOT RUN: {scope} (Windows lack of symlink privilege)")
                    return False
                raise
        for i,path in enumerate((lib,md,Path("COMPLETE"),Path("payload/lib/arm64-v8a"),Path("payload"))):
            p=copy(f"link-{i}");target=p/path
            if target.is_dir():shutil.rmtree(target)
            else:target.unlink()
            if linked(target,stage/path,str(path)):attempt(p)
        indirect=root/"linked-stage"
        if linked(indirect,stage,"stage root"):attempt(indirect)
        # A second valid run confirms no negative control changed the base fixture.
        attempt(stage,True)
        if supervised:
            def launch(args,good=False,reason=None):
                r=subprocess.run([str(exe),"launch-owned-activity",*map(str,args)],
                                 capture_output=True,text=True,encoding="utf-8",timeout=30)
                assert (r.returncode==0)==good,(args,r.returncode,r.stdout,r.stderr)
                if good:
                    assert all(x in r.stdout for x in RECEIPT)
                    assert "ARMR_SUPERVISED_OWNED_ACTIVITY PASS" in r.stdout
                else:
                    assert "ARMR_SUPERVISED_OWNED_ACTIVITY PASS" not in r.stdout
                    if reason: assert reason in r.stderr,r.stderr
            flag="--trusted-owned-fixture"
            launch([flag,stage,20000],True)
            launch([stage])
            launch([flag,stage,0])
            launch([flag,stage,60001])
            launch([flag,root/"missing"],reason="owned worker result=Exited")
            m=5
            if deadline_smoke:
                launch([flag,stage,1],reason="owned worker result=Deadline")
                m+=1
            print(f"PASS {m} supervised CLI checks; direct child only, not an OS sandbox or cooperative Stop.")
        print(f"PASS {n} actual root staged NativeActivity CLI checks (2 valid runs; {n-2} explicit refusals); {len(not_run)} symlink checks NOT RUN. CPU memory only; no APK authentication/installation, real display, hardware, game or A6 claim.")


if __name__=="__main__":
    p=argparse.ArgumentParser(__doc__)
    p.add_argument("--exe",type=Path,required=True)
    p.add_argument("--trusted-owned-elf",type=Path,required=True)
    p.add_argument("--permit-no-symlink-privilege",action="store_true",help="Windows only: report each missing symlink privilege (error 1314) NOT RUN; do not count as passed")
    p.add_argument("--supervised",action="store_true",help="include separately built direct-child opt-in launcher route")
    p.add_argument("--deadline-smoke",action="store_true",help="also require current 1ms launch to report Deadline; only for this early slow fixture checkpoint")
    a=p.parse_args()
    if a.deadline_smoke and not a.supervised: p.error("--deadline-smoke requires --supervised")
    run(a.exe.resolve(strict=True),a.trusted_owned_elf.read_bytes(),a.permit_no_symlink_privilege,a.supervised,a.deadline_smoke)
