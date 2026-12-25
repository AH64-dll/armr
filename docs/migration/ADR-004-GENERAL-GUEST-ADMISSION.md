# ADR-004: general guest admission requires an actual isolation boundary

**Decision:** retain the current exact source-owned canary admission routes
and the existing C++ default. Owning a package or verifying its signer does
not establish that its executable code, native ELF, archive metadata, or
resources are safe. The diagnostic parser, checked guest memory/FFI, bounded
child lifetime, and digest-matched fixture runner are useful defenses, not
an OS sandbox. Do not widen the current allowlists to a wildcard or run an
arbitrary supplied APK in the trusted host process to obtain a compatibility
score.

## Required design before general packages

1. Inspect/stage separately under explicit user-selected local source and
   fresh private destination; bound archive/resources, verify data integrity,
   record provenance and do not claim Android signer identity unless actually
   checked with a suitable trusted verifier. Launch is a second explicit
   action, not an effect of importing a package.
2. Give the native runtime worker a separate low-privilege OS identity /
   sandbox. Linux candidate: supported namespaces/seccomp and a purpose-built
   sandbox tool, read-only verified runtime files, private tmp/home,
   no automatic network, no ambient filesystem/device access and no inherited
   descriptors. Windows candidate: restricted/AppContainer token, explicit
   directory capabilities, handle allowlist and a Job Object for process-tree
   lifetime/resource limits. Verify actual target support and tool/licensing
   before adoption; the implementation and denial tests are still open.
3. Keep graphics/input/audio behind narrow device-facing broker contracts,
   with validated lengths/handles/ownership and cancellation. Admit only
   needed surfaces/streams, not global keyboard capture, broad host paths
   or credentials. Keep guest package data and per-app writable storage
   distinct; prevent symlink/reparse and confused-deputy access, no raw host
   interface or native libraries selected by guest names.
4. Default-deny network and account APIs. For actual Google services use only
   documented, permitted user-authorized mechanisms with explicit account
   choice and least privilege. If an app requires missing APIs, unsupported
   official runtime, device certification or integrity claims, report that
   limitation; do not fabricate a device/identity/attestation or replay
   historical hardcoded profile responses.
5. Own and forcibly retire the entire worker process tree on timeout/Stop
   or invalid state. Where healthy normal guest shutdown is possible,
   arrange bounded cleanup and publish explicit receipts; on failure,
   do not run unknown guest teardown code. Track caps for CPU/memory/files/
   IPC and preserve separate diagnostics for unsupported versus denied.

## Acceptance gate (separate native Linux & Windows)

Use only first-party benign test programs and owned synthetic package
controls. Verify positive authorized scoped file and device operations, and
negative attempts to access an ungranted sentinel, network endpoint and
inherited handle, with no user data or actual third-party service. Verify
resource limits, worker descendants retirement, interruption and repeated
start/Stop, no stale permissions/handles after restart, and proper isolation
from concurrently running unrelated programs. Check user-selected profile
copy/config, local stage data, visible graphics and real device input/audio
separately. If the host lacks needed sandbox support, report unavailable,
do not weaken host settings as a fallback; keep arbitrary guest execution
disabled. No native Windows runtime, physical display, full Android security,
app compatibility, performance or user-facing production readiness is
established by current scoped fixture results.

A6 and Stage B remain held until the plan's actual native parity gates.

### Actual development-host preflight (2026-12-25)

Read-only host report: Linux x86-64, EGL/GLES loaders discoverable; no active X11
or Wayland display variable and no /dev/dri or /dev/snd directory in the test
environment. Bubblewrap 0.12.0 installed. A bounded default-permission attempt
to start only an ordinary `true` process with all namespaces unshared,
die-with-parent, new session, empty environment, and read-only explicit
executable/runtime paths refused before running the command:

```
bwrap: loopback: Failed to create NETLINK_ROUTE socket: Operation not permitted
sandbox_preflight_exit=1
```

No alternate namespace settings, network access, privileged fallback or
weakened isolation were attempted. This is a genuine environment blocker for
this candidate isolation test; it is not proof of sandbox enforcement or a
reason to admit arbitrary APKs. Use a separate authorized native test host
capable of the intended isolation and positive/negative tests.
