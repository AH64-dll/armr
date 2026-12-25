# Native guest reentrant libdl contract

Build three entirely original ARM64 ELF DSOs with the supplied offline Clang
and LLD paths. The generated declaration-only libdl.so participates in link
metadata but is not distributed or loaded. Then, after building the pinned
Dynarmic native bridge, run:

```sh
python3 native/dynarmic-ffi/fixtures/libdl_reentry/build.py \
  --clang /path/to/clang --lld /path/to/ld.lld --out /new/output
cargo run -p armr-cpu --features native-jit --example fixture_reentrant -- \
  /new/output/root.so /new/output/plugin.so /new/output/dep.so
```

The root genuinely calls guest libdl imports. The plugin constructor recursively
opens itself and its admitted dependency, performs dlsym and actual indirect
guest calls, checks global scope, missing-symbol dlerror and phdr callbacks.
The root verifies one constructor execution, stable recursive handle/refcount,
stale-handle rejection, re-open without repeating initialization, denied host
path and error clear semantics. One retained handle is then reclaimed at
process-exit. The loader restricts provisional visibility to the initializing
thread; a separate Rust control verifies rollback/quarantine, cross-thread
refusal and per-thread error buffer identity. Recursive loading of an unrelated
new graph, guest ELF TLS relocation, general app thread orchestration and any
native Windows execution are outside this evidence.

The same oracle also supports whole-graph startup re-entry: add the build flag
--startup, then invoke fixture_reentrant with --startup before its three paths.
The root now has a real dependency relocation and a constructor of its own.
A trusted single owner calls the initial graph constructors; plugin and root can
open their own pending handles and inspect the pending graph without exposing its
handles to another logical thread. Only after both real callbacks return is the
root published to subsequent calls. Both constructors run once, three phdr
callbacks return correctly, and the retained handle cleanup is still one.

## Fresh nested graph

The optional build flag --nested adds a separately linked original nested.so.
The plugin's real constructor opens this new admitted graph; the nested
constructor has a genuine PLT relocation to its not-yet-public ancestor,
opens its own and ancestor handles, and calls four guest phdr callbacks.
The ancestor already called three callbacks before the new child was opened.
With --startup the same chain happens while the complete startup graph is
pending, and the root's own constructor also executes. Invoke the runner
with --nested (and optionally --startup) plus the fourth nested.so path.
No new TLS allocation is admitted for any late graph.

With build flags --nested --nested-fault (not --startup), the generated child
deliberately raises an actual ARM64 BRK after the seven verified callbacks.
Invoke the runner with --nested --nested-fault and the four paths. The
single owner must quarantine both child and ancestor transactions, remove
their memory/metadata/handle receipts, leave only the original committed root,
and reject attempted reloads of both faulted modules. This checks the real
fault path, not simply an error returned by a mock import.

The registry limits nesting to eight owner transactions and publishes descendants
into the parent pending namespace until its actual constructor returns.
Unrelated logical threads cannot see these pending handles or symbols.
External side effects already performed by a failed arbitrary initializer
are not magically rolled back; the embedding must discard the failed session.
