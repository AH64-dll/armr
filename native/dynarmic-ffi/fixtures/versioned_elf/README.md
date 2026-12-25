# Exact ELF symbol-version contract

The project-owned fixture defines one name, two versioned implementations
(returning 11 and 31). The root deliberately calls both, producing 1131 after
real native AArch64 translation. Both initial graph linking and later linking
against a previously committed provider are checked. Default dlsym-style
lookup chooses the non-hidden ARMR_2 symbol. An unversioned wrong provider and
legacy name-only resolver are rejected; five malformed version-table variants
are rejected too.

```sh
python3 native/dynarmic-ffi/fixtures/versioned_elf/build.py \
 --clang /path/to/clang --lld /path/to/ld.lld --out /new/output
cargo run -p armr-cpu --features native-jit --example fixture_versioned -- \
 /new/output/root.so /new/output/provider.so /new/output/wrong-provider.so
```

The restricted parser assigns named versions by validated GNU/Android ELF
records, exact referenced dependency name and exact version. See Android's
[linker implementation](https://android.googlesource.com/platform/bionic/+/refs/heads/main/linker/linker.cpp)
and [ELF for AArch64](https://github.com/ARM-software/abi-aa/blob/main/aaelf64/aaelf64.rst).
It does not infer versions of host services, allow a name-only fallback, implement
linker namespaces or emulate unavailable guest libraries. No Android APK,
system image or downloaded commercial component is needed.
