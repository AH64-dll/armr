# Explicit versioned host ABI oracle

The original compiled ARM64 root and later DSO import the five base Bionic
libc functions malloc/free/memcpy/memset/strlen with the real ELF requirement
for the library libc.so and version LIBC. See the archived official
[AOSP Bionic libc symbol map](https://github.com/aosp-mirror/platform_bionic/blob/main/libc/libc.map.txt).
The original declaration-only link stubs are not included in the generated
catalog and are never executed. The host binds exactly five individually
admitted guest service addresses through the real Rust Bionic import table,
not through the host's native libc.

```sh
python3 native/dynarmic-ffi/fixtures/versioned_host/build.py \
 --clang /path/to/clang --lld /path/to/ld.lld --out /new/output
cargo run --locked --manifest-path fixtures/migration/host-version-abi/Cargo.toml -- \
 /new/output/root.so /new/output/late.so \
 /new/output/wrong-version-root.so /new/output/wrong-provider-root.so
```

Build the pinned Dynarmic bridge before running. This standalone fixture
requires the integrated armr-cpu, memory, elf, bionic and platform Rust crates.
The root issues real versioned native guest memory calls, then opens the late
original DSO. Its actual constructor performs versioned malloc/memset/memcpy/
strlen and it frees the allocation in its real destructor. The test observes
eleven actual calls to the production Bionic import adapters, verifies return
values and every returned guest allocation is unmapped at normal teardown.
Three separate controls (no version authorization, wrong required version, and
wrong explicitly listed provider) must fail before publishing any guest mapping.

HostBindings only approves exact existing library+symbol guest service addresses,
and each version requires an explicit per-function grant. This does not infer
compatibility from a version name, register arbitrary libc implementations,
provide a complete Android NDK runtime, or claim native Windows/general APK
compatibility. Named versions of other services remain refused until reviewed.
