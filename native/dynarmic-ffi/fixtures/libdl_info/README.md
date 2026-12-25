# Android ELF introspection control

Build two project-authored guest ELF shared objects using an explicit Clang with
AArch64 target support and LLVM ld.lld. There are no network/SDK dependencies:

```sh
python3 native/dynarmic-ffi/fixtures/libdl_info/build.py \
  --clang /path/to/clang --lld /path/to/ld.lld --out /new/output/directory
cargo run -p armr-cpu --features native-jit --example fixture_phdr -- \
  /new/output/directory/root.so /new/output/directory/dep.so
```

Follow the parent native bridge build instructions first. The original ARM64 C
root walks both its own and its dependency's real in-memory ELF program headers,
checks for an executable load segment, and calls dladdr reentrantly from the real
guest callback. It checks early -3, ordered names and load biases, and fully
cleared results for an out-of-module address. The host only provides bounded,
explicit import and return gates. No host ELF, host pointer or native libdl
handle enters the guest. Only committed modules are visible to the registry;
pthread, Android system components, and generalized native safety are not tested.
