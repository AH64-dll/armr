#!/usr/bin/env python3
"""Rebuild and run the exact source-owned NativeActivity fixture stages.

Native x86-64 Linux only. Explicit trusted local toolchain/bridge, fresh private
output, locked offline Cargo, no downloads or external APKs. The optional EGL
route uses the existing offscreen adapter (not desktop/hardware acceptance).
Preserve failure logs and INCOMPLETE; success is scoped synthetic evidence only.
"""
import argparse
import hashlib
import json
import os
from pathlib import Path
import platform
import re
import shutil
import subprocess
import sys
import tarfile

ROOT=Path(__file__).resolve().parents[1]
PINNED_ELFS={
    "cpu":"dd513e735a8975283bc509d5552270977ca1d925ad71d1a598179908aef7dc61",
    "egl":"a000ba13a40f79c2f698df93f2d73c610beba96267d26a2b4fa126262eb578b3",
    "assets":"85cdef414e7ff5112c7998471f298d20682c7045566a3dd6192e30fa3bfaa450",
    "graph":"5c5b2ac2e947df7b4a59231f4445a9de268e030d13cb8d52ecdb4efad77c8316",
    "worker":"3bcdecce151885ac1b4295a0062fc7d1cc439233c7f9baa9b4a74010dff4c851",
    "java_assets":"9da03ffa800e4ef7bea17f6c008b43fb5aecdaf4d8109e061382d026cea0fbde",
    "java_streams":"77e7ebdb4d858179c41573d071253bfa674b507bb66102aff2296d91e3f3a9f2",
}
HELPER_PIN="d2d24670944af758d6b895bf92b2c60aeba9ac0ef2708125420b912e4e17385c"
RECIPE=Path("crates/armr-android/fixtures/activity-abi")
NATIVE=Path("fixtures/migration/native-activity")


def digest(p):
    with p.open("rb") as f:
        return hashlib.file_digest(f,"sha256").hexdigest()


def file_arg(p):
    p=p.resolve(strict=True)
    if not p.is_file():
        raise ValueError(f"expected ordinary local file: {p}")
    return p


def dir_arg(p):
    p=p.resolve(strict=True)
    if not p.is_dir():
        raise ValueError(f"expected local directory: {p}")
    return p


def program(name):
    p=shutil.which(str(name))
    if not p:
        raise ValueError(f"trusted tool not available: {name}")
    # Do not resolve rustup proxy symlinks: argv[0] selects cargo/rustc.
    return Path(p).absolute()


def command_output(args,cwd,env=None):
    return subprocess.check_output([str(x) for x in args],cwd=cwd,env=env,
                                   stdin=subprocess.DEVNULL,text=True,timeout=30).strip()


def extract_source(archive,destination):
    # Only this user's explicitly selected existing Git commit. Do not follow
    # symlinks, hardlinks or special archive entries; preserve executable modes.
    with tarfile.open(archive) as ar:
        for member in ar:
            suffix=Path(member.name)
            if suffix.is_absolute() or ".." in suffix.parts:
                raise ValueError("unexpected source archive path")
            dest=destination/suffix
            if member.isdir():
                dest.mkdir(parents=True,exist_ok=True)
            elif member.isfile():
                dest.parent.mkdir(parents=True,exist_ok=True)
                with dest.open("xb") as out:
                    shutil.copyfileobj(ar.extractfile(member),out)
                dest.chmod(0o700 if member.mode&0o111 else 0o600)
            else:
                raise ValueError("nonordinary tracked source entry; refuse")


def main():
    p=argparse.ArgumentParser(description=__doc__)
    p.add_argument("--checkout",type=Path,default=ROOT,help="clean trusted local ARMR checkout")
    p.add_argument("--out",type=Path,required=True,help="fresh private evidence directory outside checkout")
    for name in ("trusted-wrapper","native-header","clang","lld","egl-headers"):
        p.add_argument("--"+name,type=Path,required=True)
    p.add_argument("--wrapper-sha256",required=True,help="digest of the previously trusted exact native bridge")
    p.add_argument("--tool-lib-dir",action="append",type=Path,default=[],
                   help="optional trusted local shared-library directories (e.g. extracted compiler)")
    p.add_argument("--cc",default="cc",help="trusted local C compiler for offscreen EGL adapter")
    p.add_argument("--egl-link",default="-lEGL")
    p.add_argument("--gles-link",default="-lGLESv2")
    p.add_argument("--with-java-streams",action="store_true",
                   help="add the seventh exact source-owned Java stream fixture on checkpoints that support it")
    p.add_argument("--skip-offscreen-egl",action="store_true",
                   help="still stage/classify exact EGL payload but mark actual offscreen route NOT RUN")
    a=p.parse_args()
    if sys.platform!="linux" or platform.machine()!="x86_64":
        p.error("native x86-64 Linux only; use documented native Windows recipe separately")
    if not re.fullmatch("[0-9a-fA-F]{64}",a.wrapper_sha256):
        p.error("wrapper-sha256 must be an exact 64-digit SHA-256")
    checkout=dir_arg(a.checkout)
    source=command_output(["git","rev-parse","HEAD"],checkout)
    tree=command_output(["git","rev-parse","HEAD^{tree}"],checkout)
    if command_output(["git","status","--porcelain","--untracked-files=all"],checkout):
        p.error("use a clean trusted checkout; no user working files are copied")
    out=a.out.parent.resolve(strict=True)/a.out.name
    if out==checkout or checkout in out.parents:
        p.error("output must be outside the source checkout")
    wrapper=file_arg(a.trusted_wrapper)
    header=file_arg(a.native_header)
    clang=file_arg(a.clang)
    lld=file_arg(a.lld)
    egl=dir_arg(a.egl_headers)
    libdirs=[dir_arg(x) for x in a.tool_lib_dir]
    if digest(wrapper)!=a.wrapper_sha256.lower():
        p.error("trusted wrapper hash mismatch before copying")
    cc=program(a.cc) if not a.skip_offscreen_egl else None
    if not a.skip_offscreen_egl:
        # The existing trusted shell recipe splits CC/CPPFLAGS into words.
        # Refuse unsupported ambiguous tool/include paths; do not shell-escape
        # user arguments or silently skip rendering.
        if any(any(c.isspace() for c in str(x)) for x in (cc,egl)):
            p.error("offscreen helper requires C compiler/include paths without whitespace")
    cargo=program("cargo")
    rustup=program("rustup")
    py=Path(sys.executable)
    # An explicit installed toolchain check before any Cargo operation. No
    # rustup install, fetch, package manager, network or provisioning commands.
    version=command_output([rustup,"run","1.85.1","rustc","-vV"],checkout)
    if "release: 1.85.1" not in version or "host: x86_64-unknown-linux-gnu" not in version:
        p.error("local pinned Rust 1.85.1 x86-64 Linux toolchain required")
    out.mkdir(mode=0o700) # no exist_ok, fail closed on preexisting destinations
    (out/"INCOMPLETE").write_text("Scoped verification has not finished.\n")
    logs=out/"logs";logs.mkdir()
    work=out/"source";work.mkdir()
    target=out/"cargo-target"
    private_tmp=out/"tmp";private_tmp.mkdir()
    bridge=out/"bridge";bridge.mkdir()
    owned_wrapper=bridge/"libarmr_dynarmic_owned.so"
    shutil.copyfile(wrapper,owned_wrapper)
    if digest(owned_wrapper)!=a.wrapper_sha256.lower():
        raise ValueError("wrapper changed during private copy")
    env=dict(os.environ)
    # Keep local installed toolchain and dependency cache paths. Discard
    # inherited wrapper/target/rustflag overrides that could change this build.
    for k in ("RUSTFLAGS","CARGO_ENCODED_RUSTFLAGS","RUSTC","RUSTC_WRAPPER",
              "RUSTC_WORKSPACE_WRAPPER","CARGO_BUILD_TARGET"):
        env.pop(k,None)
    env.update(RUSTUP_TOOLCHAIN="1.85.1",CARGO_TARGET_DIR=str(target),
        CARGO_NET_OFFLINE="true",CARGO_ENCODED_RUSTFLAGS="-L\x1fnative="+str(bridge),
        LD_LIBRARY_PATH=os.pathsep.join(map(str,[bridge,*libdirs])),
        TMPDIR=str(private_tmp),PYTHONDONTWRITEBYTECODE="1",
        ARMR_JIT_LIB=str(bridge),MESA_SHADER_CACHE_DISABLE="true")
    steps=[]
    def run(label,args,timeout=180,cwd=work,overrides=None):
        log=logs/f"{len(steps)+1:02d}-{label}.log"
        e=dict(env)
        if overrides:e.update(overrides)
        print(label,flush=True)
        with log.open("xb") as f:
            r=subprocess.run([str(x) for x in args],cwd=cwd,env=e,
                             stdin=subprocess.DEVNULL,stdout=f,stderr=subprocess.STDOUT,
                             timeout=timeout)
        if r.returncode:
            raise RuntimeError(f"{label} failed ({r.returncode}); see {log}")
        steps.append({"name":label,"log":log.name,"status":"PASS"})
    archive=out/"source.tar"
    run("archive",["git","archive","--format=tar","--output",archive,source],cwd=checkout)
    extract_source(archive,work)
    (logs/"rustc-version.txt").write_text(version+"\n")
    run("clang-version",[clang,"--version"])
    run("lld-version",[lld,"--version"])
    run("default-workspace",[cargo,"+1.85.1","test","--locked","--offline","--workspace","--all-targets"],timeout=900)
    run("native-workspace",[cargo,"+1.85.1","test","--locked","--offline","--workspace","--all-features","--all-targets"],timeout=900)
    run("strict-linux",[cargo,"+1.85.1","clippy","--locked","--offline","--workspace","--all-features","--all-targets","--","-D","warnings"],timeout=600)
    run("release-cli",[cargo,"+1.85.1","build","--locked","--offline","--release","--bin","armr","--all-features"],timeout=900)
    exe=target/"release/armr"
    if not exe.is_file():
        raise ValueError("expected exact freshly built native armr executable")
    fixtures=out/"fixtures";fixtures.mkdir()
    specs={
        "cpu":[],
        "egl":["--egl-headers",egl],
        "assets":["--staged-asset-probe"],
        "graph":["--process-probe","--process-tls","--process-package"],
        "worker":["--worker-activity"],
        "java_assets":["--java-assets"],
    }
    if a.with_java_streams:
        specs["java_streams"]=["--java-streams"]
    stages={}
    hashes={}
    elfs={}
    for kind,flags in specs.items():
        d=fixtures/kind;d.mkdir()
        elf=d/"guest.so"
        package=d/"owned.apk"
        helper=d/"libarmrprocess.so"
        build=[py,"-B",RECIPE/"build.py","--source-dir",NATIVE,"--native-header",header,
               "--clang",clang,"--lld",lld,"--out",elf,*flags]
        if kind=="graph":build+=["--process-helper-out",helper]
        run(f"build-{kind}",build)
        h=digest(elf)
        if h!=PINNED_ELFS[kind]:
            raise ValueError(f"{kind} fixture digest mismatch; use the matching trusted compiler/headers, do not change admission pins")
        pack=[py,"-B",NATIVE/"build_unsigned_fixture.py","--trusted-owned-elf",elf,"--out",package]
        if kind=="graph":
            if digest(helper)!=HELPER_PIN:raise ValueError("graph helper digest mismatch")
            pack+=["--trusted-owned-helper",helper]
        run(f"package-{kind}",pack)
        stage=d/"stage"
        run(f"stage-{kind}",[exe,"stage-apk","--authorized-local-apk",package,stage])
        stages[kind]=stage;elfs[kind]=elf
        hashes[kind]={"elf_sha256":h,"unsigned_package_sha256":digest(package)}
        if kind=="graph":hashes[kind]["helper_sha256"]=HELPER_PIN
    def check(label,script,*args):
        run(label,[py,"-B",script,*args])
    tests=Path("tests/migration")
    check("metadata",tests/"cli_contract.py","--exe",exe)
    check("bare-guest",tests/"guest_cpu_contract.py","--exe",exe,"--engine-cli")
    check("package-boundaries",tests/"package_cli_contract.py","--exe",exe,"--trusted-owned-elf",elfs["cpu"],"--namespace-checks")
    check("cpu-stage-child",tests/"staged_activity_cli_contract.py","--exe",exe,"--trusted-owned-elf",elfs["cpu"],"--supervised")
    check("profile-copy",tests/"profile_edit_cli_contract.py","--exe",exe)
    check("compat-read",tests/"compat_cli_contract.py","--exe",exe)
    for k in ("assets","graph","worker","java_assets",*(("java_streams",) if a.with_java_streams else ())):
        extra=[] if k=="assets" else ["--"+k.replace("_","-")]
        check(k+"-boundaries",RECIPE/"verify_staged_assets.py","--runner",exe,
              "--engine-cli","--owned-stage",stages[k],*extra)
    def stage_args(worker):
        return [entry for k,v in stages.items() for entry in
                ("--"+(worker if k=="worker" else k.replace("_","-")),v)]
    check("classify",tests/"classify_owned_stage_contract.py","--exe",exe,*stage_args("worker-activity"))
    check("unified",tests/"unified_owned_stage_contract.py","--exe",exe,*stage_args("worker"))
    if a.skip_offscreen_egl:
        steps.append({"name":"offscreen-egl","status":"NOT RUN: explicitly skipped"})
        print("offscreen-egl: NOT RUN (classification only)")
    else:
        run("offscreen-egl",["sh","native/angle-ffi/fixtures/run-activity-linux.sh",stages["egl"]],
            timeout=600,overrides={"CC":str(cc),"CPPFLAGS":"-I"+str(egl),
            "EGL_LINK":a.egl_link,"GLES_LINK":a.gles_link,"LIBGL_ALWAYS_SOFTWARE":"1"})
    receipt={"source_commit":source,"source_tree":tree,"native_bridge_sha256":digest(owned_wrapper),
        "cli_sha256":digest(exe),"rust":"1.85.1 x86_64-unknown-linux-gnu",
        "fixtures":hashes,"steps":steps,
        "scope":"source-owned unsigned fixtures only; no general APK, signer, OS containment, physical devices, Windows or performance gate"}
    (out/"RESULT.json").write_text(json.dumps(receipt,indent=2)+"\n")
    (out/"COMPLETE").write_text("Scoped verification finished; inspect RESULT.json for any explicitly NOT RUN routes. A6 not certified.\n")
    (out/"INCOMPLETE").unlink()
    print("ARMR owned Linux verification finished; review RESULT.json and logs. Not a general application or A6 acceptance.")


if __name__=="__main__":
    try:
        main()
    except (ValueError,RuntimeError,OSError,subprocess.SubprocessError) as e:
        print(f"Owned Linux verification refused/failed: {e}",file=sys.stderr)
        raise SystemExit(2)
