"""Exercise the fixed first-party Rust fixture runner. Never pass a third-party APK.

Input is a fresh, privately staged successful owned package, not an install.
Each failure uses a private new copy. Tree/symlink coverage is Linux runtime;
Windows reparse checks require separate native Windows junction/symlink tests.
"""
import argparse
from pathlib import Path
import shutil
import subprocess
import tempfile

def main():
    ap=argparse.ArgumentParser(description=__doc__)
    ap.add_argument("--runner",type=Path,required=True)
    ap.add_argument("--owned-stage",type=Path,required=True)
    ap.add_argument("--graph", action="store_true", help="check the exact two-DSO TLS/asset runner and manifest pins")
    ap.add_argument("--engine-cli",action="store_true",help="Call the actual root CLI instead of the fixture runner")
    a=ap.parse_args()
    runner=a.runner.resolve()
    kind = "graph" if a.graph else "assets"
    def run(stage):
        args=[runner,"run-owned-"+kind,"--trusted-owned-fixture",stage] if a.engine_cli else [runner,stage]
        return subprocess.run(args,capture_output=True,text=True,timeout=8)
    base=run(a.owned_stage)
    expected = "libraries=2 assets=2 asset_bytes=77 saved=[04, ff, b1, 4d]" if a.graph else "files=2 bytes=77 guest_save=[ff, b1, 4d]"
    refused = "owned graph stage:" if a.graph else "owned stage validation:"
    if base.returncode or expected not in base.stdout:
        raise SystemExit("baseline did not pass: "+base.stderr)
    done=0
    with tempfile.TemporaryDirectory() as td:
        home=Path(td)
        entries=["assets/marker.bin","assets/notes/scene.txt","lib/arm64-v8a/libarmrfixture.so"]
        if a.graph: entries.extend(["AndroidManifest.xml","lib/arm64-v8a/libarmrprocess.so"])
        for sub in entries:
            for case in ["missing","modified-same-length","oversized","linked-file"]:
                stage=home/f"case-{done}";shutil.copytree(a.owned_stage,stage)
                path=stage/"payload"/sub
                data=path.read_bytes()
                if case=="missing": path.unlink()
                elif case=="modified-same-length": path.write_bytes(bytes([data[0]^1])+data[1:])
                elif case=="oversized": path.write_bytes(data+b"x")
                else:
                    new=home/f"original-{done}";path.rename(new);path.symlink_to(new)
                p=run(stage)
                if p.returncode==0 or refused not in p.stderr: raise SystemExit((case,sub,p.stdout,p.stderr))
                done+=1
        for sub in ["assets","assets/notes","lib","lib/arm64-v8a"]:
            stage=home/f"case-{done}";shutil.copytree(a.owned_stage,stage)
            path=stage/"payload"/sub;new=home/f"dir-{done}";path.rename(new);path.symlink_to(new,target_is_directory=True)
            p=run(stage)
            if p.returncode==0 or refused not in p.stderr: raise SystemExit((sub,p.stdout,p.stderr))
            done+=1
        if a.graph:
            for case in ["incomplete","missing-receipt","wrong-generation-receipt","swapped-dsos","manifest-extraneous-byte"]:
                stage=home/f"case-{done}";shutil.copytree(a.owned_stage,stage)
                if case=="incomplete": (stage/"INCOMPLETE").write_bytes(b"")
                elif case=="missing-receipt": (stage/"COMPLETE").unlink()
                elif case=="wrong-generation-receipt":
                    f=stage/"COMPLETE";f.write_bytes(f.read_bytes().replace(b"verified=5",b"verified=4"))
                elif case=="manifest-extraneous-byte":
                    f=stage/"payload/AndroidManifest.xml";f.write_bytes(f.read_bytes()+b"x")
                else:
                    lib=stage/"payload/lib/arm64-v8a";root=lib/"libarmrfixture.so";dep=lib/"libarmrprocess.so"
                    x=root.read_bytes();root.write_bytes(dep.read_bytes());dep.write_bytes(x)
                p=run(stage)
                if p.returncode==0 or refused not in p.stderr: raise SystemExit((case,p.stdout,p.stderr))
                done+=1
    if a.engine_cli:
        rejected=subprocess.run([runner,"run-owned-"+kind,a.owned_stage],capture_output=True,timeout=8)
        supervised=subprocess.run([runner,"launch-owned-"+kind,"--trusted-owned-fixture",a.owned_stage],capture_output=True,text=True,timeout=8)
        if rejected.returncode==0 or supervised.returncode or "ARMR_SUPERVISED_OWNED_"+kind.upper()+" PASS" not in supervised.stdout:
            raise SystemExit("root trust/supervision controls failed")
    print("ARMR_STAGED_ASSET_CONTROLS PASS genuine=1 pre_entry_refusals="+str(done)+f" root_cli_controls={2 if a.engine_cli else 0}")
if __name__=="__main__": main()
