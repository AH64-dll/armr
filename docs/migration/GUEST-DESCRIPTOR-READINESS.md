# Guest descriptor readiness

W adds Android named imports eventfd/eventfd_read/eventfd_write,
poll/ppoll/ppoll64 and their three fortified variants. This is guest
in-process synchronization, not host socket forwarding or a general
kernel emulation.

- Eventfd is a real shared open-description Rust counter. The guest
  descriptor table/epoch controls access; dup/dup2/dup3 share the count
  and nonblocking state, with per-descriptor close-on-exec metadata.
  Actual unsigned 64-bit count, semaphore read-one or drain, invalid
  UINT64_MAX/short transfers, saturation/EAGAIN, guest output preflight
  and no count loss on bad output. F_GETFD/F_SETFD, F_GETFL/F_SETFL
  are supported for this descriptor. Actual exec and arbitrary fcntl
  commands are not supported. Blocking operations release the open
  description lock, wait only on a tracked guest worker and observe
  cancellation; a would-block owner-thread request returns ENOTSUP.
- Poll validates up to 4096 real Android pollfd rows, masks readiness
  against the requested input/output with unconditional error/hangup/
  invalid, preserves descriptor identity across replacement, ignores
  negative descriptors, never consumes counters or pipe bytes. Mounted
  regular files, virtual text/random, event counters and guest-created
  pipe read ends are admitted. Linux pipe writers use real zero-time
  OS poll; Windows synchronous pipe write-capacity polling explicitly
  returns ENOTSUP. No ambient host stdin/stdout/device or socket survey.
  ppoll uses checked signed seconds/nanoseconds; nonnull signal masks
  are refused because no signal-delivery mask backend is implemented.
  Actual worker finite/indefinite waits observe cancellation. Owner
  timeout is limited to 250ms if no ready result; longer/indefinite
  blocking owner calls return ENOTSUP, not a fake timeout.
- At checkpoint W, ALooper INPUT-only, noncallback registration admitted the existing
  real pipe reader and the Rust eventfd. It never returns native OS
  handles. The official app-glue command pipe (ident 1) is prioritized,
  followed by real pending input, then other ready user descriptors
  round-robin. No callback FD or general Android service loop claim.
- The private actual pipe read readiness is nonconsuming (Unix poll(0)
  or Windows PeekNamedPipe). Eventfd is explicitly process-local and
  derives readiness from its shared count. The readiness loop uses
  bounded 4ms wait slices, not a claim of kernel-level multiplexing
  latency or a speed improvement.

The actual Lantern Harbor ARM64 app now uses a real second guest
pthread for animation: blocking ready handshake, separate control
eventfd, indefinite poll while inactive, 16ms ppoll while active,
duplicated writer, and actual ALooper ident/data/guest fd verified
before draining the frame counter. All drawing remains on the stock
NDK glue's actual worker EGL context. Input/close are not simulated by
a guest-specific dispatch; the optional private observation enqueued
normal SDL events. Both guest workers join/retire through actual
lifecycle and are recreated across saved-instance restoration.

See LOCAL-2026-12-28.md for the W exact artifact hashes and observations.
This does not implement raw syscall coverage, epoll, timerfd, arbitrary
signals/sockets, actual Windows playback or general Android support.

## X: timerfd and epoll

X adds timerfd_create/settime/gettime and eight named epoll procedures
(create/create1/ctl/wait/pwait/pwait64/pwait2/pwait2_64). All share the
existing per-process FD table, not OS handle values.

- Only actual CLOCK_MONOTONIC is admitted for timerfd. The real OS clock
  is identical to the source of the guest's monotonic clock_gettime.
  Signed AArch64 itimerspec fields are checked; relative and monotonic
  absolute arm, periodic expiration/overrun counting, old/gettime
  snapshots, and zero-value disarm are implemented. Read publishes
  exactly eight bytes before clearing pending expirations. Blocking
  worker reads are canceled, nonblocking empty is EAGAIN. Unsupported
  clocks, flags, realtime clock-change cancellation are refused. Timer
  readiness reflects actual elapsed monotonic time, not a periodic
  fake event. No additional host timer thread.
- Epoll owns a bounded (4096) Rust interest set of admitted real
  counters/read endpoints, Linux pipe writer readiness, and exact
  descriptor generations. Level-triggered IN/OUT with ERR/HUP and
  EPOLLONESHOT are supported. Add duplicate, delete missing, modify
  and rearm follow the exact live registration, maxevents is bounded,
  round-robin avoids fixed-fd starvation, and the actual 16-byte ARM64
  event structure preserves opaque 64-bit data. Output is preflighted,
  one-shot disarms only after successful publication, unused output
  rows are unchanged. Closed/replaced descriptor generation is
  conservatively retired even if a different duplicate survives; this
  is not full Linux open-description watch semantics. Nested epoll
  sets, ET/exclusive/wake locks, arbitrary signals, regular files,
  host devices and networking are explicitly refused. Polling the
  epoll descriptor reports its actual available registered events
  without consuming them. Signal-mask variants accept only null mask.
  Worker long/indefinite wait and owner <=250ms limit match W.
- ALooper input-only readers also admit timerfd. The registered
  source remains actual guest state, rejected stale generations
  do not become unrelated descriptor handles.
- Actual Lantern Harbor carries the new timerfd/epoll path: second
  guest worker uses epoll_wait/pwait on control eventfd and monotonic
  timerfd, arms/disarms periodic 16ms only while active, reads elapsed
  expirations and writes them to the actual frame eventfd. It processes
  control first if both are ready, so a disarm cannot produce a stale
  rendered frame. All EGL work remains on the stock NDK glue worker.
  It deletes both registrations, disarms and closes the timer/epoll,
  and joins before Activity teardown.

The separate actual diagnostic checks epoll one-shot consumption/rearm,
invalid edge request refusal, output canaries and opaque identity,
the real monotonic absolute deadline already elapsed by 100ms (at
least five periodic expirations), timer_gettime/disarm, stale descriptor
reuse, and ordinary shared eventfd behavior. See local receipt. A
private, non-shipping actual fault confirmed an idle epoll waiter is
canceled without a false Activity pass. No raw syscall ABI coverage,
native kernel conformance, Windows runtime, physical timing or FPS claim.

## Y: the modeled libc syscall and actual kernel SVC ABI

The native executor now privately distinguishes the real AArch64 SVC #0
(number in x8, six arguments x0-x5) from the named libc syscall import.
The register prefix remains unchanged; native execution metadata selects
the raw Rust entry, not a guest import name or guest-written flag. For
these modeled syscall services, kernel failure returns negative errno
without modifying userspace thread errno, while libc syscall returns
-1 and writes that thread's errno. Delegated existing memory, signal,
clock and process operations share their actual error paths; failures
of unsafe guest-memory operations and unmodeled syscall numbers remain
explicitly refused. Nothing forwards arbitrary syscall numbers or guest
pointers to the host.

The standard AArch64 numbers for eventfd2, fcntl, epoll_create1/ctl/pwait/
pwait2, ppoll and timerfd_create/settime/gettime use the same prior
Rust guest descriptor state. The kernel ppoll timespec is mutable and
is updated with the actual remaining interval (named ppoll leaves its
const input unchanged). The existing owned pipe is exposed through
pipe2 with flags0 or CLOEXEC; NONBLOCK/other flags are explicitly
unsupported, never a fake nonblocking pipe. The guest FD table now
owns F_GETFD/F_SETFD and F_DUPFD/F_DUPFD_CLOEXEC for live descriptors
and O_CLOEXEC metadata on actual open/pipe2/dup3. No host exec,
new host process or arbitrary raw OS descriptor use.

Actual original guest uses both inline AArch64 SVC and named libc
syscall for ordinary modeled descriptor/clock operations. The actual
Lantern Harbor native frame clock uses named syscall for timerfd creation
and alternate epoll wait, sharing the real X timer and interest set.
See exact local receipt. This is standard compatibility behavior,
not a security/DRM/integrity workaround or general Linux kernel backend.


## BX: real noncallback looper input/output and epoll descriptors

The same Rust descriptor generation is now shared by poll, ppoll, epoll and
the Android looper. The looper accepts INPUT, OUTPUT or both, maps their
different Android/Linux bit values, always reports an observed error/hangup,
and discards stale registrations when a guest number is reused. Ordinary
files, native handles and arbitrary networks remain outside this surface.
Readiness of a guest epoll instance is nonconsuming; Android's caller must
invoke epoll_wait itself. No callback, ALooper_pollAll or Windows pipe-writer
capacity claim. See the [real guest workflow](../../examples/signal_garden/README.md).


## BY: real ALooper callback-style registrations

The NDK callback form of ALooper_addFd dispatches on the polling guest CPU with
the real fd, observed event mask and original opaque app data. No host function
pointer is accepted. Returning zero removes that exact registration generation;
a nested poll or replacement at the same fd does not inherit its disposition.
Ordinary identifiers and Choreographer keep their existing routes. Calls use
the bounded native guest-callback stack and the normal executable guest mapping
check. External descriptors, host process handles and arbitrary network traffic
are not exposed. ALooper_pollAll is not claimed by this checkpoint.
