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
SYSTEM = "Ljava/lang/System;"
PACKAGE = "dev.armr.dexfixture"
TAG = "ARMR_DEX_OWNED"
MESSAGE = "onCreate executed"
MIXED_IDENTITIES = {
    "original": {
        "package": PACKAGE,
        "class_name": "OwnedActivity",
        "method": "transform",
        "library": "armr_arithmetic",
        "soname": "libarmr_arithmetic.so",
        "tag": TAG,
    },
    "alternate": {
        "package": "org.armr.calcprobe",
        "class_name": "ArithmeticActivity",
        "method": "addSeventeen",
        "library": "armr_calcprobe",
        "soname": "libarmr_calcprobe.so",
        "tag": "ARMR_ALT_ARITH_OK",
    },
}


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


def assemble(package=PACKAGE, runnable=False, native_declarations=False, invoke_range=False, high_moves=False, int_shifts=False, request_native=False, mixed_call=False, class_name="OwnedActivity", mixed_name="transform", mixed_library="armr_arithmetic", tag=TAG):
    owned = "L" + package.replace(".", "/") + "/" + class_name + ";"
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
    if request_native or mixed_call:
        types.append(SYSTEM)
        load_proto = ("V", (STRING,))
        protos.append(load_proto)
        methods.append((SYSTEM, "loadLibrary", load_proto))
    if mixed_call:
        transform_proto = ("I", ("I",))
        protos.append(transform_proto)
        methods.append((owned, mixed_name, transform_proto))
    shorty = lambda proto: "".join(t if len(t) == 1 else "L"
                                    for t in (proto[0], *proto[1]))
    fixture_strings = [tag, MESSAGE, class_name + ".java"]
    if request_native:
        fixture_strings.append("armr_unused")
    if mixed_call:
        fixture_strings.append(mixed_library)
    strings = sorted(set(types + [m[1] for m in methods] +
                         [shorty(x) for x in protos] + fixture_strings))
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

    if mixed_call:
        ctor = code(1, 1, 1, [
            0x1070, method_index(ACTIVITY, "<init>", "V", ()), 0, 0x000e
        ])
        units, fixups, labels = [], [], {}

        def emit(*values):
            units.extend(values)

        def label(name):
            labels[name] = len(units)

        def fail_if_nonzero(reg):
            at = len(units)
            emit(0x39 | (reg << 8), 0)
            fixups.append((at + 1, at, "fail"))

        # Real Activity startup, then load the owned arithmetic library.
        emit(0x206f, method_index(ACTIVITY, "onCreate", "V", (BUNDLE,)), 0x0032)
        emit(0x001a, si[mixed_library])
        emit(0x1071, method_index(SYSTEM, "loadLibrary", "V", (STRING,)), 0x0000)
        # transform(19) must return 36.
        emit(0x0113, 19)  # const/16 v1, 19
        emit(0x1071, method_index(owned, mixed_name, "I", ("I",)), 0x0001)
        emit(0x000a)      # move-result v0
        emit(0x0113, 36)  # const/16 v1, 36
        emit(0x0091, 0x0100)  # sub-int v0, v0, v1
        fail_if_nonzero(0)
        # transform(-3) must return 14.
        emit(0x0113, (-3) & 0xffff)  # const/16 v1, -3
        emit(0x1071, method_index(owned, mixed_name, "I", ("I",)), 0x0001)
        emit(0x000a)      # move-result v0
        emit(0x0113, 14)  # const/16 v1, 14
        emit(0x0091, 0x0100)  # sub-int v0, v0, v1
        fail_if_nonzero(0)
        # Only the all-checks-passed path emits the normal marker.
        emit(0x001a, si[tag])
        emit(0x011a, si[MESSAGE])
        emit(0x2071, method_index(LOG, "i", "I", (STRING, STRING)), 0x0010)
        emit(0x106e, method_index(ACTIVITY, "finish", "V", ()), 0x0002)
        emit(0x000e)
        label("fail")
        emit(0x106e, method_index(ACTIVITY, "finish", "V", ()), 0x0002)
        emit(0x000e)
        for offpos, at, target in fixups:
            delta = labels[target] - at
            assert -0x8000 <= delta <= 0x7fff
            units[offpos] = delta & 0xffff
        create = code(4, 2, 2, units)
    elif request_native:
        ctor = code(1, 1, 1, [
            0x1070, method_index(ACTIVITY, "<init>", "V", ()), 0, 0x000e
        ])
        # Explicitly request the unused ARM64 library before the success log.
        # If this were skipped, a broken route could falsely pass the marker.
        create = code(4, 2, 2, [
            0x206f, method_index(ACTIVITY, "onCreate", "V", (BUNDLE,)), 0x0032,
            0x001a, si["armr_unused"],
            0x1071, method_index(SYSTEM, "loadLibrary", "V", (STRING,)), 0x0000,
            0x001a, si[TAG],
            0x011a, si[MESSAGE],
            0x2071, method_index(LOG, "i", "I", (STRING, STRING)), 0x0010,
            0x106e, method_index(ACTIVITY, "finish", "V", ()), 0x0002,
            0x000e,
        ])
    elif high_moves:
        ctor = code(1, 1, 1, [0x1070, method_index(ACTIVITY, "<init>", "V", ()), 0, 0x000e])
        # 32 registers: p0=this=v30, p1=state=v31. Copy both to low call
        # registers, then reuse the dead high pair v30/v31 for wide moves.
        units = []
        fixups = []
        labels = {}

        def emit(*values):
            units.extend(values)

        def label(name):
            labels[name] = len(units)

        def move22(op, dst, src):
            assert 0 <= dst <= 255 and 0 <= src <= 65535
            emit(op | (dst << 8), src)

        def move32(op, dst, src):
            assert 0 <= dst <= 65535 and 0 <= src <= 65535
            emit(op, dst, src)

        def sub(dst, a, b):
            emit(0x91 | (dst << 8), a | (b << 8))

        def fail_if_nonzero(reg):
            at = len(units)
            emit(0x39 | (reg << 8), 0)
            fixups.append((at + 1, at, "fail"))

        # Enter the real superclass with copied low 35c argument registers.
        move22(0x08, 0, 30)  # move-object/from16 v0, v30
        move22(0x08, 1, 31)  # move-object/from16 v1, v31
        emit(0x206f, method_index(ACTIVITY, "onCreate", "V", (BUNDLE,)), 0x0010)

        # Object 22x/32x: destinations start with the opposite message, so a
        # no-op or wrong-copy move changes the actual Log tag/message.
        emit(0x101a, si[TAG], 0x111a, si[MESSAGE])
        emit(0x141a, si[MESSAGE], 0x151a, si[MESSAGE])
        emit(0x161a, si[TAG], 0x171a, si[TAG])
        emit(0x021a, si[MESSAGE], 0x031a, si[TAG])
        move22(0x08, 20, 16)  # move-object/from16 v20, v16 (TAG)
        move32(0x09, 21, 20)  # move-object/16 v21, v20
        move22(0x08, 22, 17)  # move-object/from16 v22, v17 (MESSAGE)
        move32(0x09, 23, 22)  # move-object/16 v23, v22
        move32(0x09, 2, 21)   # move-object/16 v2, v21
        move22(0x08, 3, 23)   # move-object/from16 v3, v23

        # Scalar 22x/32x: the checked value is the result of sub-int, and each
        # destination starts at a different wrong value.
        for dest, value in ((24, 0x1357), (25, 0x2468),
                            (26, 0x0b0d), (27, 0x0705)):
            emit(0x13 | (dest << 8), value)
        move22(0x02, 25, 24)  # move/from16 v25, v24
        sub(25, 25, 24)
        fail_if_nonzero(25)
        move32(0x03, 27, 26)  # move/16 v27, v26
        sub(27, 27, 26)
        fail_if_nonzero(27)

        # Wide 22x/32x, even pairs only. long-to-int observes the low 32 bits;
        # wide source and wrong destinations are distinct 16-bit long values.
        emit(0x0813, 0x1357, 0x0913, 0x0b0d)
        emit(0x0416, 0x1111, 0x1a16, 0x2468, 0x1c16, 0x1357)
        move22(0x05, 26, 28)  # move-wide/from16 v26, v28
        move32(0x06, 4, 26)   # move-wide/16 v4, v26 (v4/v5 scratch)
        emit(0x4484)          # long-to-int v4, v4
        sub(4, 4, 8)
        fail_if_nonzero(4)
        emit(0x0616, 0x2222, 0x1e16, 0x0705, 0x1c16, 0x0b0d)
        move32(0x06, 30, 28)  # move-wide/16 v30:v31, v28:v29
        move22(0x05, 6, 30)   # move-wide/from16 v6, v30 (v6/v7 scratch)
        emit(0x6684)          # long-to-int v6, v6
        sub(6, 6, 9)
        fail_if_nonzero(6)

        # Success logs through the moved object references and finishes. Any
        # failed check branches past the log; a fake/no-op move cannot pass.
        emit(0x2071, method_index(LOG, "i", "I", (STRING, STRING)), 0x0032)
        emit(0x106e, method_index(ACTIVITY, "finish", "V", ()), 0x0000, 0x000e)
        label("fail")
        emit(0x106e, method_index(ACTIVITY, "finish", "V", ()), 0x0000, 0x000e)
        for offpos, at, target in fixups:
            delta = labels[target] - at
            assert -0x8000 <= delta <= 0x7fff
            units[offpos] = delta & 0xffff
        create = code(32, 2, 2, units)
    elif int_shifts:
        ctor = code(1, 1, 1, [
            0x1070, method_index(ACTIVITY, "<init>", "V", ()), 0, 0x000e
        ])
        units, fixups, labels = [], [], {}

        def emit(*values):
            units.extend(values)

        def label(name):
            labels[name] = len(units)

        def const(dst, value):
            value &= 0xffffffff
            emit(0x14 | (dst << 8), value & 0xffff, value >> 16)

        def fail_if_nonzero(reg):
            at = len(units)
            emit(0x39 | (reg << 8), 0)
            fixups.append((at + 1, at, "fail"))

        def check(actual, expected):
            const(2, expected)
            emit(0x91 | (2 << 8), actual | (2 << 8))
            fail_if_nonzero(2)

        def shift23(op, src, count, expected):
            const(0, 0x12345678)
            const(1, src)
            const(2, count)
            emit(op, 1 | (2 << 8))
            check(0, expected)

        def shift2addr(op, src, count, expected):
            const(0, src)
            const(1, count)
            emit(op | (1 << 12))
            check(0, expected)

        def shift_lit8(op, src, count, expected):
            const(0, 0x12345678)
            const(1, src)
            emit(op, 1 | ((count & 0xff) << 8))
            check(0, expected)

        emit(0x206f, method_index(ACTIVITY, "onCreate", "V", (BUNDLE,)), 0x0076)
        # All three int shift forms; counts -1/32/33 mask to 31/0/1.
        shift23(0x98, -1, 33, -2)
        shift23(0x99, -8, -1, -1)
        shift23(0x9a, -8, 33, 2147483644)
        shift2addr(0xb8, 1, -1, -2147483648)
        shift2addr(0xb9, -2, 33, -1)
        shift2addr(0xba, -2, 33, 2147483647)
        shift_lit8(0xe0, -3, 33, -6)
        shift_lit8(0xe1, -8, -1, -1)
        shift_lit8(0xe2, -8, -1, 1)
        shift23(0x98, -3, 32, -3)
        # Standard unary 12x integer/long operations and reverse subtraction.
        const(1, -2147483648)
        emit(0x107b)  # neg-int v0, v1 (wrap)
        check(0, -2147483648)
        const(1, 0)
        emit(0x107c)  # not-int v0, v1
        check(0, -1)
        const(1, 7)
        emit(0x00d9, 0x0201)  # rsub-int/lit8: 2 - 7
        check(0, -5)
        def const_wide(dst, value):
            value &= 0xffffffffffffffff
            emit(0x18 | (dst << 8), *(value >> n & 0xffff for n in (0,16,32,48)))
        def check_wide(expected):
            const_wide(2, expected)
            emit(0x0431, 0x0200)  # cmp-long v4, v0, v2
            fail_if_nonzero(4)
        const_wide(4, -9223372036854775808)
        emit(0x407d)  # neg-long v0, v4 (wrap)
        check_wide(-9223372036854775808)
        const_wide(4, 0x00000000ffffffff)
        emit(0x407e)  # not-long v0, v4
        check_wide(0xffffffff00000000)
        # Only the fall-through path logs; every failed check branches here.
        emit(0x001a, si[TAG], 0x011a, si[MESSAGE])
        emit(0x2071, method_index(LOG, "i", "I", (STRING, STRING)), 0x0010)
        emit(0x106e, method_index(ACTIVITY, "finish", "V", ()), 0x0006, 0x000e)
        label("fail")
        emit(0x106e, method_index(ACTIVITY, "finish", "V", ()), 0x0006, 0x000e)
        for offpos, at, target in fixups:
            delta = labels[target] - at
            assert -0x8000 <= delta <= 0x7fff
            units[offpos] = delta & 0xffff
        create = code(8, 2, 2, units)
    elif invoke_range:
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
    if mixed_call:
        directs.append((method_index(owned, mixed_name, "I", ("I",)), 0x109, 0))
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
                     si[class_name + ".java"], 0, class_data, 0)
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


def arm64_library():
    """Return a source-generated AArch64 ELF shared object; never loaded."""
    dynstr = b"\0libarmr_unused.so\0"
    text = struct.pack("<II", 0x52800000, 0xd65f03c0)  # mov w0,#0; ret
    dyn_off, hash_off, sym_off, str_off, text_off = 0x100, 0x170, 0x180, 0x198, 0x1b0
    blob = bytearray(text_off + len(text))
    ident = b"\x7fELF\x02\x01\x01" + b"\0" * 9
    blob[:64] = struct.pack("<16sHHIQQQIHHHHHH", ident, 3, 183, 1,
                            0, 64, 0, 0, 64, 56, 3, 64, 0, 0)
    phdrs = [
        (1, 5, 0, 0, 0, len(blob), len(blob), 0x1000),
        (2, 4, dyn_off, dyn_off, dyn_off, 7 * 16, 7 * 16, 8),
        (0x6474e551, 6, 0, 0, 0, 0, 0, 16),
    ]
    for i, phdr in enumerate(phdrs):
        struct.pack_into("<IIQQQQQQ", blob, 64 + i * 56, *phdr)
    dynamic = [(4, hash_off), (5, str_off), (6, sym_off),
               (10, len(dynstr)), (11, 24), (14, 1), (0, 0)]
    for i, entry in enumerate(dynamic):
        struct.pack_into("<QQ", blob, dyn_off + i * 16, *entry)
    struct.pack_into("<IIII", blob, hash_off, 1, 1, 0, 0)
    blob[str_off:str_off + len(dynstr)] = dynstr
    blob[text_off:text_off + len(text)] = text
    return bytes(blob)


def manifest(package=PACKAGE, version_code=1, class_name="OwnedActivity"):
    recipe = HERE.parent / "native-activity" / "build_unsigned_fixture.py"
    uri = "http://schemas.android.com/apk/res/android"
    xml = ET.fromstring(f"""
    <manifest xmlns:android="{uri}" package="{package}" android:versionCode="{version_code}">
      <uses-sdk android:minSdkVersion="24" android:targetSdkVersion="31"/>
      <application android:hasCode="true" android:allowBackup="false" android:label="ARMR owned DEX">
        <activity android:name=".{class_name}" android:exported="true">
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
    ap.add_argument("--high-moves", action="store_true",
                    help="Exercise high-register scalar/object/wide 22x/32x moves")
    ap.add_argument("--int-shifts", action="store_true",
                    help="Exercise int shl/shr/ushr 23x, 2addr and lit8 forms")
    ap.add_argument("--unused-arm64", action="store_true",
                    help="Add an unused source-generated ARM64 ELF under lib/arm64-v8a")
    ap.add_argument("--request-native", action="store_true",
                    help="Add System.loadLibrary for the unused ARM64 library")
    ap.add_argument("--mixed-call", action="store_true",
                    help="Declare and call native transform(int) from armr_arithmetic")
    ap.add_argument("--mixed-addend", type=int, default=None, metavar="N",
                    help="Use unsigned 12-bit addend N for --mixed-call (default 17)")
    ap.add_argument("--mixed-identity", choices=tuple(MIXED_IDENTITIES),
                    default="original",
                    help="Select the self-authored mixed fixture package/class/JNI identity")
    args = ap.parse_args()
    if args.request_native and not args.unused_arm64:
        ap.error("--request-native requires --unused-arm64")
    if args.mixed_call and any((args.request_native, args.unused_arm64, args.invoke_range,
                                args.high_moves, args.int_shifts)):
        ap.error("--mixed-call cannot be combined with another mode")
    if args.mixed_addend is not None and not args.mixed_call:
        ap.error("--mixed-addend requires --mixed-call")
    if args.mixed_identity != "original" and not args.mixed_call:
        ap.error("--mixed-identity alternate requires --mixed-call")
    profile = MIXED_IDENTITIES[args.mixed_identity]
    mixed_addend = 17 if args.mixed_addend is None else args.mixed_addend
    if not 0 <= mixed_addend <= 0xFFF:
        ap.error("--mixed-addend must be an unsigned 12-bit immediate (0..4095)")
    args.out.mkdir()
    dex = assemble(package=profile["package"],
                   invoke_range=args.invoke_range, high_moves=args.high_moves,
                   int_shifts=args.int_shifts, request_native=args.request_native,
                   mixed_call=args.mixed_call,
                   class_name=profile["class_name"],
                   mixed_name=profile["method"],
                   mixed_library=profile["library"],
                   tag=profile["tag"])
    axml = manifest(package=profile["package"], class_name=profile["class_name"])
    (args.out / "classes.dex").write_bytes(dex)
    (args.out / "AndroidManifest.xml").write_bytes(axml)
    members = [("AndroidManifest.xml", axml), ("classes.dex", dex)]
    if args.unused_arm64:
        members.append(("lib/arm64-v8a/libarmr_unused.so", arm64_library()))
    if args.mixed_call:
        builder = runpy.run_path(str(HERE / "mixed_native_fixture.py"))
        members.append((f"lib/arm64-v8a/{profile['soname']}",
                        builder["arm64_transform"](
                            profile["package"], addend=mixed_addend,
                            class_name=profile["class_name"],
                            method_name=profile["method"],
                            soname=profile["soname"])))
    with zipfile.ZipFile(args.out / "owned-dex.apk", "x", allowZip64=False) as out:
        for name, contents in members:
            info = zipfile.ZipInfo(name, (2000, 1, 1, 0, 0, 0))
            info.external_attr = 0o100644 << 16
            out.writestr(info, contents)
    variant = (" (mixed call)" if args.mixed_call else
               " (native request)" if args.request_native else
               " (unused ARM64)" if args.unused_arm64 else
               " (high moves)" if args.high_moves else
               " (int shifts)" if args.int_shifts
               else " (3rc range)" if args.invoke_range else "")
    print(f"Authored unsigned Android fixture{variant}: {len(dex)} DEX bytes "
          "(no execution attempted)")


if __name__ == "__main__":
    main()
