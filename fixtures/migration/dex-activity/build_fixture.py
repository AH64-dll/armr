"""Assemble the original OwnedActivity's DEX v035 bytecode and unsigned APK.

No D8/SDK is needed to generate the fixture. No code is installed or run.
DEX encoding reference: https://source.android.com/docs/core/runtime/dex-format
Instructions: https://source.android.com/docs/core/runtime/dalvik-bytecode
"""
import argparse
import hashlib
import runpy
import struct
import xml.etree.ElementTree as ET
import zipfile
import zlib
from pathlib import Path

HERE = Path(__file__).resolve().parent
ACTIVITY = "Landroid/app/Activity;"
BUNDLE = "Landroid/os/Bundle;"
LOG = "Landroid/util/Log;"
STRING = "Ljava/lang/String;"
OWNED = "Ldev/armr/dexfixture/OwnedActivity;"
PACKAGE = "dev.armr.dexfixture"
TAG = "ARMR_DEX_OWNED"
MESSAGE = "onCreate executed"


def p(fmt, *fields):
    return struct.pack("<" + fmt, *fields)


def uleb(value):
    result = bytearray()
    while value >= 128:
        result.append((value & 127) | 128)
        value >>= 7
    result.append(value)
    return result


def align(blob):
    blob.extend(b"\0" * (-len(blob) % 4))


def assemble(package=PACKAGE, runnable=False, native_declarations=False, invoke_range=False):
    owned = "L" + package.replace(".", "/") + "/OwnedActivity;"
    runnable_ty = "Ljava/lang/Runnable;"
    protos = [("V", ()), ("V", (BUNDLE,)), ("I", (STRING, STRING))]
    methods = [
        (ACTIVITY, "<init>", protos[0]),
        (ACTIVITY, "onCreate", protos[1]),
        (ACTIVITY, "finish", protos[0]),
        (LOG, "i", protos[2]),
        (owned, "<init>", protos[0]),
        (owned, "onCreate", protos[1]),
    ]
    types = [ACTIVITY, BUNDLE, LOG, STRING, owned, "I", "V"]
    if runnable:
        types.append(runnable_ty)
        methods.append((owned, "run", protos[0]))
    if native_declarations:
        types.append("J")
        instance_proto = ("I", ("I",))
        static_proto = ("J", ("J",))
        protos.extend([instance_proto, static_proto])
        methods.extend([(owned, "nativePing", instance_proto), (owned, "nativeStaticPing", static_proto)])
    shorty = lambda proto: "".join(t if len(t) == 1 else "L"
                                    for t in (proto[0], *proto[1]))
    strings = sorted(set(types + [m[1] for m in methods] +
                         [shorty(x) for x in protos] +
                         [TAG, MESSAGE, "OwnedActivity.java"]))
    si = {s: i for i, s in enumerate(strings)}
    types.sort(key=si.__getitem__)
    ti = {t: i for i, t in enumerate(types)}
    protos.sort(key=lambda x: (ti[x[0]], tuple(ti[t] for t in x[1])))
    pi = {proto: i for i, proto in enumerate(protos)}
    methods.sort(key=lambda m: (ti[m[0]], si[m[1]], pi[m[2]]))
    mi = {m: i for i, m in enumerate(methods)}

    dex = bytearray(112)
    mapping = [(0x0000, 1, 0)]

    def reserve(kind, count, width):
        if count == 0:
            return 0
        align(dex)
        off = len(dex)
        dex.extend(bytes(count * width))
        mapping.append((kind, count, off))
        return off

    strings_off = reserve(0x0001, len(strings), 4)
    types_off = reserve(0x0002, len(types), 4)
    protos_off = reserve(0x0003, len(protos), 12)
    methods_off = reserve(0x0005, len(methods), 8)
    classes_off = reserve(0x0006, 1, 32)
    align(dex)
    data_off = len(dex)

    params = {}
    type_lists = {proto[1] for proto in protos if proto[1]}
    if runnable:
        type_lists.add((runnable_ty,))
    for args in sorted(type_lists):
        align(dex)
        params[args] = len(dex)
        dex.extend(p("I", len(args)) + b"".join(p("H", ti[t]) for t in args))
    mapping.append((0x1001, len(params), min(params.values())))

    def method_index(cls, name, ret, args):
        return mi[(cls, name, (ret, tuple(args)))]

    def code(regs, ins, outs, instructions):
        align(dex)
        off = len(dex)
        dex.extend(p("HHHHII", regs, ins, outs, 0, 0, len(instructions)))
        dex.extend(b"".join(p("H", x) for x in instructions))
        return off

    if invoke_range:
        # 3rc carries a 16-bit first register: keep all live values at v16+,
        # with incoming parameters at the top (p0=v16 in ctor, v18/v19 here).
        ctor = code(17, 1, 1, [
            0x0176, method_index(ACTIVITY, "<init>", "V", ()), 16, 0x000e
        ])
        # Locals v16/v17 hold the log strings; p0=v18, p1=v19.
        create = code(20, 2, 2, [
            0x0275, method_index(ACTIVITY, "onCreate", "V", (BUNDLE,)), 18,
            0x101a, si[TAG],
            0x111a, si[MESSAGE],
            0x0277, method_index(LOG, "i", "I", (STRING, STRING)), 16,
            0x0174, method_index(ACTIVITY, "finish", "V", ()), 18,
            0x000e,
        ])
    else:
        # <init>: invoke-direct {v0}, Activity.<init>(); return-void.
        ctor = code(1, 1, 1, [
            0x1070, method_index(ACTIVITY, "<init>", "V", ()), 0, 0x000e
        ])
        # onCreate: real super call, Android log, then finish. p0=v2, p1=v3.
        create = code(4, 2, 2, [
            0x206f, method_index(ACTIVITY, "onCreate", "V", (BUNDLE,)), 0x0032,
            0x001a, si[TAG],
            0x011a, si[MESSAGE],
            0x2071, method_index(LOG, "i", "I", (STRING, STRING)), 0x0010,
            0x106e, method_index(ACTIVITY, "finish", "V", ()), 0x0002,
            0x000e,
        ])
    run_code = code(1, 1, 0, [0x000e]) if runnable else None
    mapping.append((0x2001, 3 if runnable else 2, ctor))

    # Direct/virtual deltas restart separately. Actual native declarations
    # have ACC_NATIVE (0x100), and code_off=0 (no managed body).
    class_data = len(dex)
    directs = [(method_index(owned, "<init>", "V", ()), 0x10001, ctor)]
    virtuals = [(method_index(owned, "onCreate", "V", (BUNDLE,)), 1, create)]
    if runnable:
        virtuals.append((method_index(owned, "run", "V", ()), 1, run_code))
    if native_declarations:
        directs.append((method_index(owned, "nativeStaticPing", "J", ("J",)), 0x109, 0))
        virtuals.append((method_index(owned, "nativePing", "I", ("I",)), 0x101, 0))
    dex.extend(b"\0\0" + uleb(len(directs)) + uleb(len(virtuals)))
    for entries in (directs, virtuals):
        previous = 0
        for method, flags, body in sorted(entries):
            dex.extend(uleb(method - previous) + uleb(flags) + uleb(body))
            previous = method
    mapping.append((0x2000, 1, class_data))

    first_string = len(dex)
    for idx, text in enumerate(strings):
        assert text.isascii()
        struct.pack_into("<I", dex, strings_off + 4 * idx, len(dex))
        dex.extend(uleb(len(text)) + text.encode("ascii") + b"\0")
    mapping.append((0x2002, len(strings), first_string))
    align(dex)
    map_off = len(dex)
    mapping.append((0x1000, 1, map_off))
    dex.extend(p("I", len(mapping)))
    for kind, count, off in sorted(mapping, key=lambda item: item[2]):
        dex.extend(p("HHII", kind, 0, count, off))

    for idx, ty in enumerate(types):
        struct.pack_into("<I", dex, types_off + 4 * idx, si[ty])
    for idx, proto in enumerate(protos):
        struct.pack_into("<III", dex, protos_off + 12 * idx,
                         si[shorty(proto)], ti[proto[0]], params.get(proto[1], 0))
    for idx, (cls, method, proto) in enumerate(methods):
        struct.pack_into("<HHI", dex, methods_off + 8 * idx,
                         ti[cls], pi[proto], si[method])
    struct.pack_into("<8I", dex, classes_off, ti[owned], 0x11, ti[ACTIVITY],
                     params.get((runnable_ty,), 0) if runnable else 0,
                     si["OwnedActivity.java"], 0, class_data, 0)
    dex[:8] = b"dex\n035\0"
    struct.pack_into("<20I", dex, 32, len(dex), 112, 0x12345678,
                     0, 0, map_off, len(strings), strings_off,
                     len(types), types_off, len(protos), protos_off,
                     0, 0, len(methods), methods_off, 1, classes_off,
                     len(dex) - data_off, data_off)
    # Format-mandated content checksum/digest; this is a new unsigned fixture,
    # not an APK signature or security/integrity-bypass operation.
    dex[12:32] = hashlib.sha1(dex[32:]).digest()
    struct.pack_into("<I", dex, 8, zlib.adler32(dex[12:]))
    return bytes(dex)


def manifest():
    recipe = HERE.parent / "native-activity" / "build_unsigned_fixture.py"
    uri = "http://schemas.android.com/apk/res/android"
    xml = ET.fromstring(f"""
    <manifest xmlns:android="{uri}" package="{PACKAGE}" android:versionCode="1">
      <uses-sdk android:minSdkVersion="24" android:targetSdkVersion="31"/>
      <application android:hasCode="true" android:allowBackup="false" android:label="ARMR owned DEX">
        <activity android:name=".OwnedActivity" android:exported="true">
          <intent-filter>
            <action android:name="android.intent.action.MAIN"/>
            <category android:name="android.intent.category.LAUNCHER"/>
          </intent-filter>
        </activity>
      </application>
    </manifest>
    """)
    return runpy.run_path(str(recipe))["make_manifest"](root=xml)


def main():
    ap = argparse.ArgumentParser(description=__doc__)
    ap.add_argument("--out", type=Path, required=True, help="New fixture output directory")
    ap.add_argument("--invoke-range", action="store_true",
                    help="Use all four 3rc invoke/range forms with v16+ registers")
    args = ap.parse_args()
    args.out.mkdir()
    dex = assemble(invoke_range=args.invoke_range)
    axml = manifest()
    (args.out / "classes.dex").write_bytes(dex)
    (args.out / "AndroidManifest.xml").write_bytes(axml)
    with zipfile.ZipFile(args.out / "owned-dex.apk", "x", allowZip64=False) as out:
        for name, contents in [("AndroidManifest.xml", axml), ("classes.dex", dex)]:
            info = zipfile.ZipInfo(name, (2000, 1, 1, 0, 0, 0))
            info.external_attr = 0o100644 << 16
            out.writestr(info, contents)
    variant = " (3rc range)" if args.invoke_range else ""
    print(f"Authored unsigned DEX-only fixture{variant}: {len(dex)} DEX bytes "
          "(no execution attempted)")


if __name__ == "__main__":
    main()
