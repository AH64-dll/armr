'''Deterministic first-party AArch64 JNI shared-object fixture.

The object exports one ordinary global STT_FUNC symbol for the static
OwnedActivity.transform(int) method. It adds a caller-supplied unsigned
12-bit immediate (default 17) to the jint argument in w2 and returns the
result in w0. No compiler or external file is consulted.
'''
import struct

_SONAME = 'libarmr_arithmetic.so'
_IDENTITIES = {
    'dev.armr.dexfixture': ('OwnedActivity', 'transform', _SONAME),
    'org.armr.calcprobe': (
        'ArithmeticActivity', 'addSeventeen', 'libarmr_calcprobe.so'
    ),
}


def _text(addend):
    if type(addend) is not int or not 0 <= addend <= 0xFFF:
        raise ValueError('addend must be an unsigned 12-bit immediate (0..4095)')
    return struct.pack('<II', 0x11000040 | (addend << 10), 0xD65F03C0)


_TEXT = _text(17)  # add w0, w2, #17; ret


def _align(value, alignment):
    return (value + alignment - 1) & ~(alignment - 1)


def arm64_transform(package, addend=17, class_name='OwnedActivity',
                    method_name='transform', soname=_SONAME):
    '''Return deterministic ELF bytes exporting an authored package JNI method.'''
    identity = _IDENTITIES.get(package)
    if identity is None:
        raise ValueError('the fixture declares dev.armr.dexfixture.OwnedActivity')
    if identity != (class_name, method_name, soname):
        raise ValueError('fixture JNI identity does not match its authored package')
    text = _text(addend)
    symbol = f'Java_{package.replace(".", "_")}_{class_name}_{method_name}'
    symbol_bytes = symbol.encode('ascii')
    dynstr = (
        bytes([0])
        + symbol_bytes
        + bytes([0])
        + soname.encode('ascii')
        + bytes([0])
    )
    symbol_name_offset = 1
    soname_offset = 1 + len(symbol_bytes) + 1

    shstr = bytearray(bytes([0]))

    def add_name(name):
        offset = len(shstr)
        shstr.extend(name + bytes([0]))
        return offset

    n_hash = add_name(b'.hash')
    n_dynsym = add_name(b'.dynsym')
    n_dynstr = add_name(b'.dynstr')
    n_text = add_name(b'.text')
    n_dynamic = add_name(b'.dynamic')
    n_shstrtab = add_name(b'.shstrtab')

    hash_off = _align(64 + 3 * 56, 8)
    hash_bytes = struct.pack('<IIIII', 1, 2, 1, 0, 0)
    dynsym_off = _align(hash_off + len(hash_bytes), 8)
    dynstr_off = _align(dynsym_off + 2 * 24, 1)
    text_off = _align(dynstr_off + len(dynstr), 16)
    dynamic_off = _align(text_off + len(text), 8)
    shstr_off = _align(dynamic_off + 7 * 16, 1)
    section_headers_off = _align(shstr_off + len(shstr), 8)
    total_size = section_headers_off + 7 * 64

    dynsym = bytearray(2 * 24)
    struct.pack_into(
        '<IBBHQQ',
        dynsym,
        24,
        symbol_name_offset,
        (1 << 4) | 2,
        0,
        4,
        text_off,
        len(text),
    )

    dynamic = b''.join(
        struct.pack('<QQ', tag, value)
        for tag, value in (
            (4, hash_off),
            (5, dynstr_off),
            (6, dynsym_off),
            (10, len(dynstr)),
            (11, 24),
            (14, soname_offset),
            (0, 0),
        )
    )

    blob = bytearray(total_size)
    ident = bytes([0x7F]) + b'ELF' + bytes([2, 1, 1]) + bytes(9)
    struct.pack_into(
        '<16sHHIQQQIHHHHHH',
        blob,
        0,
        ident,
        3,
        183,
        1,
        0,
        64,
        section_headers_off,
        0,
        64,
        56,
        3,
        64,
        7,
        6,
    )
    load_end = dynamic_off + len(dynamic)
    program_headers = (
        (1, 5, 0, 0, 0, load_end, load_end, 0x1000),
        (2, 4, dynamic_off, dynamic_off, dynamic_off, len(dynamic), len(dynamic), 8),
        (0x6474E551, 6, 0, 0, 0, 0, 0, 16),
    )
    for index, phdr in enumerate(program_headers):
        struct.pack_into('<IIQQQQQQ', blob, 64 + index * 56, *phdr)

    sections = (
        (0, 0, 0, 0, 0, 0, 0, 0, 0, 0),
        (n_hash, 5, 2, hash_off, hash_off, len(hash_bytes), 2, 1, 4, 4),
        (n_dynsym, 11, 2, dynsym_off, dynsym_off, len(dynsym), 3, 1, 8, 24),
        (n_dynstr, 3, 2, dynstr_off, dynstr_off, len(dynstr), 0, 0, 1, 0),
        (n_text, 1, 6, text_off, text_off, len(text), 0, 0, 4, 0),
        (n_dynamic, 6, 2, dynamic_off, dynamic_off, len(dynamic), 3, 0, 8, 16),
        (n_shstrtab, 3, 0, shstr_off, shstr_off, len(shstr), 0, 0, 1, 0),
    )
    for index, section in enumerate(sections):
        struct.pack_into('<IIQQQQIIQQ', blob, section_headers_off + index * 64, *section)

    blob[hash_off : hash_off + len(hash_bytes)] = hash_bytes
    blob[dynsym_off : dynsym_off + len(dynsym)] = dynsym
    blob[dynstr_off : dynstr_off + len(dynstr)] = dynstr
    blob[text_off : text_off + len(text)] = text
    blob[dynamic_off : dynamic_off + len(dynamic)] = dynamic
    blob[shstr_off : shstr_off + len(shstr)] = shstr
    return bytes(blob)
