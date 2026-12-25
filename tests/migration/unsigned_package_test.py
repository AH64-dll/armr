"""Independent structural oracle for the original unsigned AXML ZIP source fixture.
No Android tools, no APK execution. It intentionally decodes bytes without writer helpers.
"""
import hashlib
import io
from pathlib import Path
import struct
import sys
import unittest
import xml.etree.ElementTree as ET
import zipfile

ROOT = Path(__file__).resolve().parents[2]
sys.path[:0] = [str(ROOT/"fixtures/migration/native-activity"),str(ROOT/"fixtures/migration")]
from build_unsigned_fixture import make_manifest, write_package
from bare_guest import build as build_elf

ANDROID = "http://schemas.android.com/apk/res/android"


def decode(data):
    def u16(off): return int.from_bytes(data[off:off+2], "little")
    def u32(off): return int.from_bytes(data[off:off+4], "little")
    assert data[:4] == b"\x03\x00\x08\x00" and u32(4)==len(data)
    cursor = 8
    pool = None
    mapping = None
    stack = []
    declared = []
    roots = []
    while cursor < len(data):
        kind, hs, length = u16(cursor),u16(cursor+2),u32(cursor+4)
        assert length >= hs >= 8 and cursor+length<=len(data)
        assert length %4==0
        if kind == 1:
            assert hs==28 and pool is None
            count=u32(cursor+8)
            flags=u32(cursor+16)
            assert u32(cursor+12)==0 and u32(cursor+24)==0
            start=cursor+u32(cursor+20)
            assert start==cursor+28+count*4
            pool=[]
            for i in range(count):
                at=start+u32(cursor+28+i*4)
                if flags & 256:
                    head = data[at];at+=1
                    units = ((head&0x7f)<<8)|data[at] if head&0x80 else head
                    if head&0x80:at+=1
                    head = data[at];at+=1
                    size = ((head&0x7f)<<8)|data[at] if head&0x80 else head
                    if head&0x80:at+=1
                    value=data[at:at+size]
                    assert data[at+size]==0
                    s=value.decode("utf8")
                    assert len(s.encode("utf-16le"))//2==units
                else:
                    head=u16(at);at+=2
                    units=(((head&0x7fff)<<16)|u16(at)) if head&0x8000 else head
                    if head&0x8000:at+=2
                    value=data[at:at+2*units]
                    assert data[at+2*units:at+2*units+2]==b"\x00\x00"
                    s=value.decode("utf-16le")
                pool.append(s)
        elif kind == 0x0180:
            assert pool and hs==8 and mapping is None
            mapping=[u32(i) for i in range(cursor+8,cursor+length,4)]
            assert 0<len(mapping)<=len(pool) and mapping==sorted(set(mapping))
        elif kind in (0x100,0x101):
            assert hs==16 and length==24 and pool
            pair=(pool[u32(cursor+16)],pool[u32(cursor+20)])
            if kind==0x100: declared.append(pair)
            else: assert declared.pop()==pair
        elif kind == 0x102:
            assert hs==16 and declared==[("android",ANDROID)]
            start=cursor+hs
            assert u32(start)==0xffffffff
            tag=pool[u32(start+4)]
            offset, entry, count = u16(start+8),u16(start+10),u16(start+12)
            assert offset==20 and entry==20 and start+offset+count*entry==cursor+length
            attrs={}
            for i in range(count):
                at=start+offset+i*entry
                ns,index,raw = u32(at),u32(at+4),u32(at+8)
                ty,value = data[at+15],u32(at+16)
                assert u16(at+12)==8 and data[at+14]==0
                assert index<len(pool) and raw<len(pool)
                key=pool[index]
                if ns!=0xffffffff:
                    assert pool[ns]==ANDROID and index<len(mapping) and mapping[index]>>16==0x0101
                    key="{"+ANDROID+"}"+key
                elif index<len(mapping):
                    raise AssertionError("ordinary string incorrectly mapped to framework")
                assert key not in attrs
                raw=pool[raw]
                if ty==3: assert value<len(pool) and pool[value]==raw
                elif ty==0x10: assert int(raw)==value
                elif ty==0x12: assert (raw,value) in (("false",0),("true",0xffffffff))
                else: raise AssertionError("unexpected type")
                attrs[key]=raw
            el=ET.Element(tag,attrs)
            if stack: stack[-1].append(el)
            else: roots.append(el)
            stack.append(el)
        elif kind==0x103:
            assert hs==16 and length==24 and u32(cursor+16)==0xffffffff
            assert stack.pop().tag==pool[u32(cursor+20)]
        else: raise AssertionError("unexpected chunk")
        cursor+=length
    assert cursor==len(data) and not stack and not declared and len(roots)==1
    return roots[0]


def canonical(a):
    return a.tag, sorted(a.attrib.items()), [canonical(c) for c in a]


class PackageTest(unittest.TestCase):
    def test_multibyte_lengths(self):
        cases=[(True,"🌊"*70), (True,"x"*128), (False,"x"*32768),(False,"🌊"*16400)]
        for utf8,version in cases:
            ref=ET.parse(ROOT/"fixtures/migration/native-activity/AndroidManifest.xml").getroot()
            ref.set("{"+ANDROID+"}versionName",version)
            with self.subTest(utf8=utf8,bytes=len(version.encode())):
                self.assertEqual(canonical(decode(make_manifest(utf8,ref))),canonical(ref))

    def test_unknown_process_helper_refused_before_zip(self):
        dst=io.BytesIO()
        with self.assertRaises(ValueError):
            write_package(dst,build_elf(),process_helper=build_elf())
        self.assertEqual(dst.getvalue(),b"")

    def test_owned_roundtrip(self):
        reference=ET.parse(ROOT/"fixtures/migration/native-activity/AndroidManifest.xml").getroot()
        elf=build_elf()
        for utf8 in (True,False):
            with self.subTest(utf8=utf8):
                manifest=make_manifest(utf8)
                self.assertEqual(canonical(decode(manifest)),canonical(reference))
                # This is an arithmetic-export ELF, used ONLY for package staging;
                # it does not imply a native app exists or has entered onCreate.
                for method in (zipfile.ZIP_STORED,zipfile.ZIP_DEFLATED):
                    a=io.BytesIO()
                    b=io.BytesIO()
                    write_package(a,elf,utf8,method)
                    write_package(b,elf,utf8,method)
                    self.assertEqual(a.getvalue(),b.getvalue())
                    with zipfile.ZipFile(a) as z:
                        self.assertIsNone(z.testzip())
                        self.assertEqual(z.read("AndroidManifest.xml"),manifest)
                        i=z.getinfo("lib/arm64-v8a/libarmrfixture.so")
                        self.assertEqual(i.compress_type,zipfile.ZIP_STORED)
                        off=i.header_offset
                        self.assertEqual(a.getbuffer()[off:off+4],b"PK\x03\x04")
                        name_len,extra_len=struct.unpack_from("<HH",a.getbuffer(),off+26)
                        payload=off+30+name_len+extra_len
                        self.assertEqual(payload%16384,0)
                        self.assertEqual(a.getbuffer()[payload:payload+len(elf)],elf)
                        self.assertEqual(z.read("assets/marker.bin"),b"ARMR-OWNED\x00\x10\xff\n")
                        self.assertIn("اختبار",z.read("assets/notes/scene.txt").decode("utf8"))


if __name__=="__main__":
    unittest.main()
