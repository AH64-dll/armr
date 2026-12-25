# Real initial-exec static guest TLS

This original Android ARM64 API 35 fixture uses Clang's actual initial-exec ELF
TLS relocations, not handcrafted TP loads. Its root has an aligned initialized
local TLS object; the provider owns initialized, zero-filled and relocated
pointer TLS fields. Real guest instructions address each copy through TPIDR_EL0.
Two separate host-owner Dynarmic processors share the module memory while using
separate thread templates. Each sees the exact original initial values, then its
own mutations; a pre-existing Bionic stack-guard-slot sentinel remains unchanged.

```sh
python3 native/dynarmic-ffi/fixtures/static_tls/build.py \
 --clang /path/to/clang --lld /path/to/ld.lld --out /new/output
cargo run -p armr-cpu --features multi-cpu --example fixture_tls -- \
 /new/output/root.so /new/output/provider.so
```

The explicit link_static_tls method fixes the TLS offset layout for the entire
known startup graph. Callers must map a fresh copy of StaticTls for each
guest thread before entry and preserve its initial 64 bytes for ARMR's existing
Bionic TLS/errno contract. PT_TLS caps, alignment, mapping provenance, and each
TPREL relocation's target range are enforced. The per-thread initial template
incorporates relocated file-backed pointers; remaining TLS storage is zeroed.
An unaligned or overlapping TLS map, invalid PT_TLS geometry, out-of-block
TPREL and a TLS image loaded without the explicit layout are refused.

This implements only initial-exec static ELF TLS for admitted startup modules;
the ordinary dynamic loader refuses TLS-bearing objects. Local/general dynamic
TLS, TLSDESC, late dlopen storage, full Android private TLS structures, arbitrary
unresolved weak TLS and native Windows runtime remain outside this fixture.
References: [Android ELF TLS design](https://android.googlesource.com/platform/bionic/+/refs/heads/main/docs/elf-tls.md)
and [AArch64 ELF ABI](https://github.com/ARM-software/abi-aa/blob/main/aaelf64/aaelf64.rst).
