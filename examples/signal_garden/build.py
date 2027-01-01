"""Build the original NativeActivity app with the installed NDK and optional AAPT2."""
import argparse
from pathlib import Path
import runpy
import subprocess
import tempfile
import xml.etree.ElementTree as ET
from zipfile import ZipFile, ZIP_DEFLATED, ZIP_STORED
import re

here=Path(__file__).resolve().parent
root=here.parents[1]
compiler=runpy.run_path(str(root/"tests/game/build.py"))["compiler"]()
ap=argparse.ArgumentParser()
ap.add_argument("--aapt2",type=Path)
ap.add_argument("--framework-res",type=Path)
ap.add_argument("--guest-egl",action="store_true",help="build alternate direct owner EGL variant")
ap.add_argument("--optional-libraries",action="store_true",help="declare an optional managed and vendor library; the app does not use them")
ap.add_argument("--orientation",choices=["portrait","landscape"],help="compile an explicit Android activity orientation; no guest code changes")
ap.add_argument("--exact-case",action="store_true",help="add exact-case alias assets and a real guest AAssetManager probe")
ap.add_argument("--pcm-ex-refusal",action="store_true",help="original garden plus real malformed OpenSL PCM_EX probe")
args=ap.parse_args()
if args.exact_case and args.pcm_ex_refusal: ap.error("choose one fixture probe")
if args.orientation and not args.aapt2:ap.error("--orientation requires --aapt2 and --framework-res for an actual compiled enum")
if bool(args.aapt2)!=bool(args.framework_res): ap.error("--aapt2 and --framework-res must be given together")
out=here/"build";out.mkdir(exist_ok=True)
with tempfile.TemporaryDirectory(dir=out) as work:
    temp=Path(work)
    source_manifest=here/"AndroidManifest.xml"
    xml=ET.parse(source_manifest)
    if args.optional_libraries:
        android="{http://schemas.android.com/apk/res/android}"
        app=xml.getroot().find("application")
        for kind,library in (("uses-library","dev.armr.optional.paint"),("uses-native-library","libarmr_optional_vendor.so")):
            ET.SubElement(app,kind,{android+"name":library,android+"required":"false"})
        source_manifest=temp/"AndroidManifest.xml"
        xml.write(source_manifest,encoding="utf-8",xml_declaration=True)
    if args.orientation:
        activity=xml.getroot().find("./application/activity")
        if activity is None: raise ValueError("no Activity to configure")
        activity.set("{http://schemas.android.com/apk/res/android}screenOrientation",args.orientation)
        source_manifest=temp/"AndroidManifest.xml"
        xml.write(source_manifest,encoding="utf-8",xml_declaration=True)
    manifest=None if args.aapt2 else runpy.run_path(str(root/"fixtures/migration/native-activity/build_unsigned_fixture.py"))["make_manifest"](root=xml.getroot())
    resources=None
    defines=[]
    if args.aapt2:
        compiled=temp/"compiled.zip";base=temp/"resources.apk";ids=temp/"ids.txt"
        subprocess.run([str(args.aapt2),"compile","--dir",str(here/"res"),"-o",str(compiled)],check=True)
        subprocess.run([str(args.aapt2),"link","-I",str(args.framework_res),"--manifest",str(source_manifest),"--no-resource-removal","--emit-ids",str(ids),str(compiled),"-o",str(base)],check=True)
        for kind,name in (("string","title"), ("string","caption"), ("string","neutral"),
                          ("string","local_only"), ("string","reference"),
                          ("integer","strength"), ("bool","enabled"), ("string","layout"),
                          ("string","layout_alias"), ("integer", "columns"), ("bool","wide")):
            match=re.search(r"dev\.armr\.signalgarden:"+kind+"/garden_"+name+r"\s*=\s*(0x[0-9a-fA-F]+)",ids.read_text())
            if not match: raise RuntimeError("AAPT2 did not emit expected resource ID: "+name)
            defines.append("-DSIGNAL_"+name.upper()+"_ID="+match[1])
        with ZipFile(base) as z: manifest=z.read("AndroidManifest.xml");resources=z.read("resources.arsc")
    if args.guest_egl: defines.append("-DSIGNAL_GUEST_EGL=1")
    extra_libs=["-lEGL"] if args.guest_egl else []
    name="signal_garden_egl.apk" if args.guest_egl else "signal_garden.apk"
    if args.optional_libraries: name=name[:-4]+"-optional.apk"
    if args.orientation: name=name[:-4]+"-"+args.orientation+".apk"
    if args.exact_case: name=name[:-4]+"-exact-case.apk"
    if args.pcm_ex_refusal: name=name[:-4]+"-pcm-ex.apk";extra_libs.append("-lOpenSLES")
    so=temp/"libsignal_garden.so"
    if args.exact_case or args.pcm_ex_refusal:
        common=[str(compiler),"--target=aarch64-linux-android24","-std=c++17","-O2","-Wall","-Wextra","-Werror","-fPIC","-fno-exceptions","-fno-rtti","-nostdlib++"]
        game_o=temp/"signal_garden.o";probe_o=temp/"exact_case_probe.o"
        subprocess.run([*common,"-DANativeActivity_onCreate=armr_signal_garden_original_onCreate",*defines,"-c",str(here/"src/signal_garden.cpp"),"-o",str(game_o)],check=True)
        subprocess.run([*common,"-c",str(here/"src"/("pcm_ex_probe.cpp" if args.pcm_ex_refusal else "exact_case_probe.cpp")),"-o",str(probe_o)],check=True)
        subprocess.run([str(compiler),"--target=aarch64-linux-android24","-shared","-nostdlib++","-Wl,--no-undefined","-Wl,-soname,libsignal_garden.so",str(game_o),str(probe_o),"-o",str(so),"-landroid","-lGLESv2","-llog",*extra_libs],check=True)
    else:
        subprocess.run([str(compiler),"--target=aarch64-linux-android24","-std=c++17","-O2","-Wall","-Wextra","-Werror","-fPIC","-shared","-fno-exceptions","-fno-rtti","-nostdlib++","-Wl,--no-undefined","-Wl,-soname,libsignal_garden.so",*defines,str(here/"src/signal_garden.cpp"),"-o",str(so),"-landroid","-lGLESv2","-llog",*extra_libs],check=True)
    archive=temp/name
    with ZipFile(archive,"w") as z:
        z.write(so,"lib/arm64-v8a/libsignal_garden.so")
        z.writestr("AndroidManifest.xml",manifest)
        if resources is not None:z.writestr("resources.arsc",resources)
        z.writestr("assets/palette.bin",bytes([12,23,35,33,57,73,18,165,137,72,185,214,96,112,213,244,190,103]))
        if args.exact_case:
            def pattern(length,mul,add,xor=0):
                return bytes((((i*mul+add)&0xff)^xor) for i in range(length))
            stored_a=pattern(257,37,11); stored_b=pattern(257,53,7,0xa5)
            nested=pattern(37,29,3)
            packed_a=(b"ARMR-exact-case-packed-A|0123456789|"*128)[:4096]
            packed_b=(b"armr-EXACT-CASE-PACKED-B|abcdefghij|"*128)[:4096]
            for n,data in (("ProbeStored.bin",stored_a),("probestored.bin",stored_b),("Nested/ProbeNested.bin",nested)):
                z.writestr("assets/"+n,data,compress_type=ZIP_STORED)
            for n,data in (("ProbePacked.bin",packed_a),("probepacked.bin",packed_b)):
                z.writestr("assets/"+n,data,compress_type=ZIP_DEFLATED)
            # AAPT can emit such flat resource spellings; these fixture members
            # are opaque unused data, never treated as decoded XML by the game.
            z.writestr("res/A.xml",b"unused-resource-upper")
            z.writestr("res/a.xml",b"unused-resource-lower")

    archive.replace(out/name)
print(out/name)
