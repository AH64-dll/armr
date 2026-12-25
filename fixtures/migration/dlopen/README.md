# Owned dynamic-library lifecycle fixture

On Linux with AArch64 GNU assembler/linker and Python, invoke:

    sh fixtures/migration/dlopen/build.sh /tmp/new-owned-loader-fixture

The two generated ET_DYN modules are original and contain no third-party runtime or game assets. The root calls the guest ABI's dlopen/dlsym/dlclose on an explicitly cataloged plugin; successful returned value is 57. The plugin has the independent init/fini marker and arithmetic functions from `bare_guest_init.py`. The temporary link-only libdl file merely provides standard symbol names and DT_NEEDED/PLT relocations during assembly; it traps if run and is not a runtime dependency to load from the host.

Use only a pinned, locally built ARMR fixture runner with explicit guest module authorization, not a system loader. This does not implement all Linux/Android libdl semantics and does not prove game or platform compatibility. No generated shared object or executable belongs in Git.
