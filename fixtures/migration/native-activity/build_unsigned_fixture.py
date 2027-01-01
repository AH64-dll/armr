"""Original, deterministic unsigned ARM64 package for ARMR development (no SDK required).
This encodes the owned fixture's ordinary Android binary XML manifest and inert assets.
It never signs, installs, launches, sources third-party code, or authenticates an APK.
"""
import argparse
import hashlib
from pathlib import Path
import struct
import xml.etree.ElementTree as ET
import zipfile

HERE = Path(__file__).resolve().parent
URI = "http://schemas.android.com/apk/res/android"
ABSENT = 0xffffffff
# Stable public framework attribute IDs (AOSP public-final.xml); names with no
# framework namespace (e.g. manifest/package) do not acquire a resource ID.
ANDROID_IDS = {
    "label": 0x01010001, "name": 0x01010003, "hasCode": 0x0101000c,
    "exported": 0x01010010, "value": 0x01010024, "minSdkVersion": 0x0101020c,
    "versionCode": 0x0101021b, "versionName": 0x0101021c,
    "targetSdkVersion": 0x01010270, "allowBackup": 0x01010280,
    "extractNativeLibs": 0x010104ea,
}
BOOLEAN = {"allowBackup", "extractNativeLibs", "hasCode", "exported"}
INTEGER = {"versionCode", "minSdkVersion", "targetSdkVersion"}
PACKAGE_ID = "org.armr.fixture.nativeactivity"
LIBRARY = "lib/arm64-v8a/libarmrfixture.so"
PROCESS_HELPER = "lib/arm64-v8a/libarmrprocess.so"
PROCESS_ROOT_SHA = "5c5b2ac2e947df7b4a59231f4445a9de268e030d13cb8d52ecdb4efad77c8316"
PROCESS_HELPER_SHA = "d2d24670944af758d6b895bf92b2c60aeba9ac0ef2708125420b912e4e17385c"
# Deliberately distinguish asset byte order, binary zeros and non-ASCII text.
ASSETS = {"assets/marker.bin": b"ARMR-OWNED\x00\x10\xff\n",
          "assets/notes/scene.txt": "Original criterion: blue, orange, yellow, purple. اختبار\n".encode()}
MAX_ELF = 8 * 1024 * 1024


def pack(*args):
    fmt, *fields = args
    return struct.pack("<" + fmt, *fields)


def chunk(kind, header_tail, body):
    hs = 8 + len(header_tail)
    size = hs + len(body)
    if hs % 4 or size % 4:
        raise ValueError("unaligned synthetic XML chunk")
    return pack("HHI", kind, hs, size) + header_tail + body


def size8(n):
    if not 0 <= n <= 0x7fff:
        raise ValueError("UTF8 pool string length exceeds 15-bit field")
    return bytes((n,)) if n < 0x80 else bytes((0x80 | (n >> 8),n & 0xff))


def size16(n):
    if not 0 <= n <= 0x7fffffff:
        raise ValueError("UTF16 pool string length exceeds 31-bit field")
    return pack("H",n) if n < 0x8000 else pack("HH",0x8000 | (n >> 16),n & 0xffff)


def pool(strings, utf8):
    offsets, contents = [], bytearray()
    for s in strings:
        u = s.encode("utf-16le")
        count = len(u) // 2
        data = s.encode()
        offsets.append(len(contents))
        if utf8:
            contents.extend(size8(count)+size8(len(data))+data+b"\0")
        else:
            contents.extend(size16(count)+u+b"\0\0")
    contents.extend(b"\0" * (-len(contents)%4))
    body=b"".join(pack("I",x) for x in offsets)+contents
    return chunk(1,pack("5I",len(strings),0,0x100 if utf8 else 0,28+4*len(strings),0),body)


def make_manifest(utf8=True, root=None, extra_integer_ids=None):
    ids = {**ANDROID_IDS, **(extra_integer_ids or {})}
    # Preserve historical fixture bytes unless the authored manifest actually
    # needs the framework attribute. Each new flag is a true typed boolean.
    if root is not None and any("{"+URI+"}required" in e.attrib for e in root.iter()):
        ids["required"] = 0x0101028e
    if root is not None:
        if any("{" + URI + "}permission" in e.attrib for e in root.iter()):
            ids["permission"] = 0x01010006
        if any("{" + URI + "}enabled" in e.attrib for e in root.iter()):
            ids["enabled"] = 0x0101000e
    integers = INTEGER | set(extra_integer_ids or {})
    if root is None:
        root = ET.parse(HERE / "AndroidManifest.xml").getroot()
    # Resource-map string IDs are exactly the leading stable IDs, in ascending
    # resource ID order; all remaining strings are ordinary non-resource strings.
    attrs = sorted(ids, key=ids.__getitem__)
    strings = list(attrs)
    def id_for(s):
        if s not in strings:
            strings.append(s)
        return strings.index(s)
    def ns_name(key):
        prefix = "{" + URI + "}"
        if key.startswith(prefix):
            key = key[len(prefix):]
            if key not in ids:
                raise ValueError("unknown synthetic framework attribute")
            return id_for(URI), id_for(key)
        elif "{" in key:
            raise ValueError("unknown synthetic namespace")
        return ABSENT, id_for(key)
    line_header = pack("II", 1, ABSENT)
    def attribute(key, v):
        ns,n = ns_name(key)
        raw = id_for(v)
        ty, data = 3, raw  # TYPE_STRING
        name = strings[n]
        if ns != ABSENT and (name in BOOLEAN or name in ("required", "enabled")):
            if v not in {"true", "false"}:
                raise ValueError("expected literal boolean")
            ty,data = 0x12, 0xffffffff if v == "true" else 0
        elif ns != ABSENT and name in integers:
            ty,data = 0x10, int(v)
        return pack("IIIHBBI",ns,n,raw,8,0,ty,data)
    def element(el):
        name = id_for(el.tag)
        a = [attribute(k,v) for k,v in el.attrib.items()]
        a.sort(key=lambda raw: (struct.unpack_from("<I", raw,0)[0] == ABSENT,
                                struct.unpack_from("<I",raw,4)[0]))
        start = chunk(0x0102,line_header,pack("II6H",ABSENT,name,20,20,len(a),0,0,0)+b"".join(a))
        end = chunk(0x0103,line_header,pack("II",ABSENT,name))
        return start + b"".join(element(child) for child in el) + end
    ns = pack("II",id_for("android"),id_for(URI))
    nodes = chunk(0x0100,line_header,ns) + element(root) + chunk(0x0101,line_header,ns)
    resource_map = chunk(0x0180,b"",b"".join(pack("I",ids[a]) for a in attrs))
    return chunk(3,b"",pool(strings,utf8)+resource_map+nodes)


def add(z, name, contents, storage, alignment=1):
    info = zipfile.ZipInfo(name, (2000,1,1,0,0,0))
    info.create_system = 3
    info.external_attr = (0o100644 << 16)
    info.compress_type = storage
    if alignment > 1:
        # Local file data follows the fixed 30-byte header, UTF8 name and extra.
        # A single ZIP extra field uses the legal project-specific ID 0xA11E.
        before = z.fp.tell() + 30 + len(name.encode())
        length = (-before) % alignment
        if 0 < length < 4:
            length += alignment
        if length:
            info.extra = pack("HH", 0xa11e, length - 4) + bytes(length - 4)
    z.writestr(info, contents, compress_type=storage, compresslevel=9)


def validate_elf(elf):
    if not 64 <= len(elf) <= MAX_ELF:
        raise ValueError("fixture ELF outside size budget")
    if elf[:7] != b"\x7fELF\2\1\1" or struct.unpack_from("<HH",elf,16) != (3,183):
        raise ValueError("expected original little-endian AArch64 ET_DYN")


def write_package(out_stream, elf, utf8=True, compression=zipfile.ZIP_STORED, manifest=None, process_helper=None):
    validate_elf(elf)
    if process_helper is not None:
        validate_elf(process_helper)
        if hashlib.sha256(elf).hexdigest()!=PROCESS_ROOT_SHA or hashlib.sha256(process_helper).hexdigest()!=PROCESS_HELPER_SHA:
            raise ValueError("two-module package variant accepts only the exact original process-TLS + asset fixture ELF pair")
    with zipfile.ZipFile(out_stream,"w",allowZip64=False) as z:
        add(z, "AndroidManifest.xml", make_manifest(utf8) if manifest is None else manifest, compression)
        for name,value in ASSETS.items():
            add(z,name,value,compression)
        add(z,LIBRARY,elf,zipfile.ZIP_STORED,16384)
        if process_helper is not None:
            add(z,PROCESS_HELPER,process_helper,zipfile.ZIP_STORED,16384)
        for i in z.infolist():
            if i.filename in (LIBRARY,PROCESS_HELPER):
                assert (i.header_offset+30+len(i.filename.encode())+len(i.extra))%16384==0


def main():
    ap=argparse.ArgumentParser(description=__doc__)
    ap.add_argument("--trusted-owned-elf",type=Path,required=True,
                    help="Self-authored ARM64 .so (expected ANativeActivity_onCreate); never store external code here")
    ap.add_argument("--trusted-owned-helper",type=Path,help="optional exact original process-TLS asset helper libarmrprocess.so; only paired with its original root")
    ap.add_argument("--encoding",choices=("utf8","utf16"),default="utf8")
    ap.add_argument("--storage",choices=("stored","deflate"),default="stored")
    ap.add_argument("--out",type=Path,required=True,help="new local package output")
    a=ap.parse_args()
    with a.trusted_owned_elf.open("rb") as f:
        elf=f.read(MAX_ELF+1)
    helper=None
    if a.trusted_owned_helper:
        with a.trusted_owned_helper.open("rb") as f:
            helper=f.read(MAX_ELF+1)
        validate_elf(elf)
        validate_elf(helper)
        if hashlib.sha256(elf).hexdigest()!=PROCESS_ROOT_SHA or hashlib.sha256(helper).hexdigest()!=PROCESS_HELPER_SHA:
            raise SystemExit("two-module package variant requires the original process-TLS asset pair")
    with a.out.open("xb") as out:
        write_package(out,elf,a.encoding=="utf8",zipfile.ZIP_STORED if a.storage=="stored" else zipfile.ZIP_DEFLATED,process_helper=helper)
    print("Unsigned local test package; never installed. " + hashlib.sha256(a.out.read_bytes()).hexdigest())


if __name__=="__main__":
    main()
