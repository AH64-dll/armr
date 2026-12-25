"""Bounded source-owned binary manifest and package staging check against actual ARMR CLI.
No Android installation or guest execution. Refusals are tested only on generated fixtures.
"""
import argparse
from io import BytesIO
from pathlib import Path
import struct
import subprocess
import tempfile
import xml.etree.ElementTree as ET
import zipfile
import sys

ROOT=Path(__file__).resolve().parents[2]
sys.path[:0]=[str(ROOT/"fixtures/migration"),str(ROOT/"fixtures/migration/native-activity")]
from bare_guest import build
from build_unsigned_fixture import make_manifest,write_package,ASSETS,LIBRARY,URI

MANIFEST=ROOT/"fixtures/migration/native-activity/AndroidManifest.xml"


def mut32(data,off,val):
    data=bytearray(data);struct.pack_into("<I",data,off,val);return data


def chunks(data):
    cursor=8
    while cursor<len(data):
        kind,hs,size=struct.unpack_from("<HHI",data,cursor)
        yield cursor,kind,hs,size
        cursor+=size


def zip_set_crc(data,name,value):
    buffer=bytearray(data)
    with zipfile.ZipFile(BytesIO(data)) as z:
        start=z.start_dir
        infos=z.infolist()
        target=z.getinfo(name)
    struct.pack_into("<I",buffer,target.header_offset+14,value)
    for i in infos:
        if i.filename==name:
            struct.pack_into("<I",buffer,start+16,value)
        start+=46+len(i.filename.encode())+len(i.extra)+len(i.comment)
    return buffer


def run(exe,elf,adversarial_namespace=False):
    checks=0
    with tempfile.TemporaryDirectory() as td:
        root=Path(td)
        def package(name,manifest,compress=0,extra=None):
            dest=root/(name+".apk")
            with dest.open("xb") as s:
                write_package(s,elf,compression=compress,manifest=manifest)
            if extra:
                with zipfile.ZipFile(dest,"a") as z:
                    for key,value in extra:z.writestr(key,value)
            return dest
        def cli(*args,success=True):
            nonlocal checks
            proc=subprocess.run([str(exe),*map(str,args)],capture_output=True,text=True,encoding="utf-8",timeout=10)
            assert (proc.returncode==0)==success, (args,proc.returncode,proc.stdout,proc.stderr)
            checks+=1
            return proc.stdout
        def stage(p,dest,success=True):
            return cli("stage-apk","--authorized-local-apk",p,dest,success=success)
        def assert_stage(p,dest,want,skipped=0):
            result=stage(p,dest)
            assert "execution=not_attempted" in result
            assert f"staged_crc_verified={len(want)}" in result
            expected = set(want)
            actual={str(x.relative_to(dest/"payload")).replace("\\","/") for x in (dest/"payload").rglob("*") if x.is_file()}
            assert actual==expected,(actual,expected)
            for k,v in want.items():assert (dest/"payload"/k).read_bytes()==v,k
            assert (dest/"COMPLETE").is_file() and not (dest/"INCOMPLETE").exists()
            rec=(dest/"COMPLETE").read_text()
            assert f"foreign_abi_skipped={skipped}" in rec
            assert "apk_signature=unverified" in rec and "code_execution=not_attempted" in rec

        expected=("package=\"org.armr.fixture.nativeactivity\"","version_code=Some(1)",
                  "version_name=Some(\"1.0\")","min_sdk=Some(26)","target_sdk=Some(35)","has_code=false",
                  'name: "android.app.NativeActivity"','lib_name: Some("armrfixture")',
                  "signature=unverified","execution=not_attempted")
        for utf8 in (False, True):
            for method in (0,8):
                name=f"valid-{utf8}-{method}"
                manifest=make_manifest(utf8)
                p=package(name,manifest,method)
                r=cli("manifest-apk",p)
                assert all(s in r for s in expected),r
                assert_stage(p,root/(name+"-out"),{"AndroidManifest.xml":manifest,LIBRARY:elf,**ASSETS})
        for utf8 in (False,True):
            xml=ET.parse(MANIFEST).getroot()
            xml.set("{"+URI+"}versionName","إصدار 🌊")
            p=package(f"unicode-{utf8}",make_manifest(utf8,xml))
            assert 'version_name=Some("إصدار 🌊")' in cli("manifest-apk",p)
        for i,(utf8,version) in enumerate([(True,"🌊"*70),(True,"x"*128),(False,"x"*32768),(False,"🌊"*16400)]):
            xml=ET.parse(MANIFEST).getroot()
            xml.set("{"+URI+"}versionName",version)
            p=package(f"multibyte-length-{i}",make_manifest(utf8,xml),8)
            assert 'version_name=Some("'+version+'")' in cli("manifest-apk",p)
        manifest=make_manifest(True)
        p=package("foreign",manifest,8,[("lib/x86_64/libunselected.so",b"OWNED inert foreign bytes")])
        assert_stage(p,root/"foreign-out",{"AndroidManifest.xml":manifest,LIBRARY:elf,**ASSETS},1)
        stage(p,root/"foreign-out",success=False)
        assert (root/"foreign-out"/"payload"/LIBRARY).read_bytes()==elf
        cli("stage-apk",p,root/"without-consent",success=False)
        assert not (root/"without-consent").exists()
        # Manifest parser corruption has correct outer ZIP/CRC, so failures arise from AXML.
        pool_at=next(i for i,k,h,s in chunks(manifest) if k==1)
        xmlstart=next(i for i,k,h,s in chunks(manifest) if k==0x102)
        end=next(i for i,k,h,s in chunks(manifest) if k==0x103)
        first_string=pool_at+struct.unpack_from("<I",manifest,pool_at+20)[0]
        cases=[
          ("header-size",mut32(manifest,4,len(manifest)+4)),
          ("chunk-zero",mut32(manifest,pool_at+4,0)),
          ("pool-count",mut32(manifest,pool_at+8,131073)),
          ("bad-string-index",mut32(manifest,xmlstart+20,0xfffffffe)),
          ("bad-end",mut32(manifest,end+20,0xfffffffe)),
          ("invalid-utf8",bytearray(manifest)),
        ]
        cases[-1][1][first_string+2]=0xff
        for name,bad in cases:
            cli("manifest-apk",package(name,bad),success=False)
        xml=ET.parse(MANIFEST).getroot()
        xml.set("package","../not.a.package")
        cli("manifest-apk",package("invalid-package",make_manifest(root=xml)),success=False)
        xml=ET.parse(MANIFEST).getroot()
        meta=xml.find("./application/activity/meta-data")
        meta.set("{"+URI+"}value","../../not-a-library")
        cli("manifest-apk",package("bad-library",make_manifest(root=xml)),success=False)
        # Central and local CRC are both changed, still a coherent ZIP structure.
        badcrc=package("badcrc",manifest,8)
        b=zip_set_crc(badcrc.read_bytes(),"AndroidManifest.xml",0)
        assert b!=badcrc.read_bytes()
        badcrc.write_bytes(b)
        cli("manifest-apk",badcrc,success=False)
        out=root/"failed-stage";stage(badcrc,out,success=False)
        assert (out/"INCOMPLETE").exists() and not (out/"COMPLETE").exists()
        # Invalid paths/duplicate names must not reserve any destination.
        for i,name in enumerate(("assets/../../outside.txt","Assets/MARKER.BIN","assets/marker.bin/child.txt")):
            p=package(f"path-bad-{i}",manifest,8,[(name,b"inert data")])
            out=root/f"pathbad-out-{i}";stage(p,out,success=False)
            assert not out.exists()
        # Optional while parser fixes are under review; require fully fail-closed
        # namespace/resource-id consistency for later launch selection.
        if adversarial_namespace:
            starts=[i for i,k,h,s in chunks(manifest) if k==0x102]
            app,activity=starts[2],starts[3]
            # Reclassify application into declared Android namespace; its local
            # name remains application. This cannot qualify a NativeActivity.
            attr_uri=struct.unpack_from("<I",manifest,app+36)[0]
            foreign=mut32(manifest,app+16,attr_uri)
            end_app=[i for i,k,h,s in chunks(manifest) if k==0x103][-2]
            foreign=mut32(foreign,end_app+16,attr_uri)
            p=package("foreign-application",foreign)
            r=subprocess.run([str(exe),"manifest-apk",str(p)],capture_output=True,text=True,encoding="utf-8",timeout=10)
            assert r.returncode!=0 or "native_activities=[]" in r.stdout,r.stdout
            checks+=1
            # Remove both namespace nodes, retaining URI-valued attributes.
            # This should never be promoted by a parser that requires complete AXML.
            without=b"".join(manifest[i:i+n] for i,k,h,n in chunks(manifest) if k not in (0x100,0x101))
            no_decl=manifest[:4]+struct.pack("<I",len(without)+8)+without
            cli("manifest-apk",package("undeclared-namespace",no_decl),success=False)
            # Corrupt the stable resource ID for the first mapped framework name.
            # Name-only parsing cannot represent compatibility with Android here.
            map_at=next(i for i,k,h,n in chunks(manifest) if k==0x0180)
            incorrect=mut32(manifest,map_at+8,0x01010003) # label is not android:name
            cli("manifest-apk",package("framework-resource-id",incorrect),success=False)
        print(f"PASS {checks} actual manifest/staging CLI checks; never executed an APK")


if __name__=="__main__":
    ap=argparse.ArgumentParser(__doc__)
    ap.add_argument("--exe",type=Path,required=True)
    ap.add_argument("--trusted-owned-elf",type=Path,help="optional actual NativeActivity .so; default original arithmetic-only ELF for inert staging")
    ap.add_argument("--namespace-checks",action="store_true")
    a=ap.parse_args()
    run(a.exe.resolve(strict=True),a.trusted_owned_elf.read_bytes() if a.trusted_owned_elf else build(),a.namespace_checks)
