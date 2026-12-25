"""Actual copy-on-write CLI tests. No external command/profile execution."""
import argparse
import os
import stat
from pathlib import Path
import subprocess
import tempfile

BASE=(
    "# retained original\r\n"
    "id = fixture\r\n"
    "name = earlier duplicate\r\n"
    "driver = unity\r\n"
    "payload_dir = payload\r\n"
    "data_dir = data\r\n"
    "root_lib = lib/arm64-v8a/libarmrfixture.so\r\n"
    "package_name = org.armr.fixture\r\n"
    "name = selected # preserve this\r\n"
    "render_timeout = 600\r\n"
    "host_inflate = false\r\n"
    "exe = never-run-owned-fixture.exe\r\n"
    "future_flag = opaque value"
).encode()


def run(exe):
    n=0
    with tempfile.TemporaryDirectory() as td:
        root=Path(td); source=root/"original.profile";source.write_bytes(BASE)
        def cmd(src,dest,key,val):
            return [str(exe),"profile-copy-edit",str(src),str(dest),key,val]
        def check(src,dest,key,val,ok):
            nonlocal n
            # On POSIX deliberately use a conventional group/world-readable
            # default umask; the profile copy itself must be private.
            umask_args={"umask":0o022} if os.name=="posix" else {}
            p=subprocess.run(cmd(src,dest,key,val),capture_output=True,text=True,encoding="utf8",timeout=10,**umask_args)
            assert (p.returncode==0)==ok,(key,val,p.stdout,p.stderr)
            if ok:
                assert "original_unchanged=true execution=not_attempted" in p.stdout
                if os.name=="posix":
                    assert stat.S_IMODE(dest.stat().st_mode)==0o600,"new profile is not private"
            else: assert "profile_copy_created" not in p.stdout
            n+=1
            assert source.read_bytes()==BASE
            return p.stdout
        choices=[
            ("name","اسم 🌊",b"name = selected # preserve this", "name = اسم 🌊 # preserve this".encode()),
            ("render_timeout","123",b"render_timeout = 600",b"render_timeout = 123"),
            ("host_inflate","true",b"host_inflate = false",b"host_inflate = true"),
        ]
        for i,(key,val,old,new) in enumerate(choices):
            dst=root/f"valid-{i}.profile"
            check(source,dst,key,val,True)
            assert dst.read_bytes()==BASE.replace(old,new)
        dst=root/"append.profile";check(source,dst,"desc","new description",True)
        assert dst.read_bytes()==BASE+b"\r\ndesc = new description\r\n"
        for i,(key,val) in enumerate([
            ("name",""),("name","one\nexe = wrong"),("name","hidden#comment"),("name","z"*4097),
            ("render_timeout","0"),("render_timeout","86401"),("render_timeout","nan"),
            ("host_inflate","yes"),("root_lib","different.so"),("exe","never.exe"),("script","never.cmd"),
        ]):
            dst=root/f"reject-{i}.profile";check(source,dst,key,val,False);assert not dst.exists()
        existing=root/"same.profile";existing.write_bytes(b"existing untouched")
        check(source,existing,"name","refuse",False);assert existing.read_bytes()==b"existing untouched"
        check(source,source,"name","refuse",False)
        linked=root/"hardlink.profile";linked.hardlink_to(source);check(source,linked,"name","refuse",False)
        # Linux-owned fixtures, no symlink or path outside the private directory.
        badsrc=root/"linked-source.profile";badsrc.symlink_to(source)
        dst=root/"linked-source-out.profile";check(badsrc,dst,"name","refuse",False);assert not dst.exists()
        symlink=root/"linked-out.profile";symlink.symlink_to(existing)
        check(source,symlink,"name","refuse",False);assert symlink.is_symlink() and existing.read_bytes()==b"existing untouched"
        linkparent=root/"linked-parent";linkparent.symlink_to(root,target_is_directory=True)
        check(source,linkparent/"never.profile","name","refuse",False);assert not (root/"never.profile").exists()
        dangling=root/"dangling.profile";dangling.symlink_to(root/"missing")
        check(source,dangling,"name","refuse",False);assert dangling.is_symlink()
        for name in ("wrong.txt","NUL.profile"):
            dst=root/name;check(source,dst,"name","refuse",False);assert not dst.exists()
        # Exactly one writer may publish a fresh path; other must fail without clobber.
        dst=root/"race.profile"
        p=[subprocess.Popen(cmd(source,dst,"name",val),stdout=subprocess.PIPE,stderr=subprocess.PIPE)
           for val in ("winner a","winner b")]
        result=[q.communicate(timeout=10) for q in p]
        assert sorted(q.returncode==0 for q in p)==[False,True]
        winner="winner a" if p[0].returncode==0 else "winner b"
        assert dst.read_bytes()==BASE.replace(b"name = selected # preserve this",f"name = {winner} # preserve this".encode())
        if os.name=="posix": assert stat.S_IMODE(dst.stat().st_mode)&0o077==0
        assert source.read_bytes()==BASE and not list(root.glob(".armr-profile-*.tmp"))
        n+=2
    print(f"PASS {n} actual copy-edit CLI controls (including two competing writers); exact source unchanged, no profile command executed.")


if __name__=="__main__":
    ap=argparse.ArgumentParser(__doc__)
    ap.add_argument("--exe",type=Path,required=True)
    run(ap.parse_args().exe.resolve(strict=True))
