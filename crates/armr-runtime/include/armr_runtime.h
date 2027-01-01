/* C interface of the Rust runtime modules (crates/armr-runtime). It mirrors
 * crates/armr-runtime/src/abi.rs; change both together and raise the version
 * there and here. Functions returning int give 1 for success and 0 for
 * failure, with a message in `error`. */
#ifndef ARMR_RUNTIME_H
#define ARMR_RUNTIME_H

#include <stddef.h>
#include <stdint.h>

#define ARMR_RT_VERSION 25u

#ifdef __cplusplus
extern "C" {
#endif

/* Guest registers of one import call: the leading fields of
 * Aarch64ImportRegistry::Registers. */
typedef struct ArmrRtRegisters {
    uint64_t general[8];
    uint64_t vector[8][2];
    uint64_t platform_register;
    uint64_t callee_saved_general[12];
    uint64_t callee_saved_vector[8][2];
    uint64_t stack_pointer;
} ArmrRtRegisters;

typedef void (*ArmrRtText)(void* context, const char* text, size_t size);

/* Services of the C++ runtime. Every function may be called from any guest
 * thread, also from several at once, and must not throw. `context` must stay
 * valid as long as the handle that was created with it. */
typedef struct ArmrFiles ArmrFiles;
typedef struct ArmrThreads ArmrThreads;
typedef struct ArmrTls ArmrTls;
typedef struct ArmrTime ArmrTime;
typedef struct ArmrGraph ArmrGraph;
typedef struct ArmrImage ArmrImage;
typedef struct ArmrElfView { const uint8_t* p; size_t n; } ArmrElfView;
typedef struct ArmrImageInfo {
    ArmrElfView name;
    uint64_t base, bias, entry;
    size_t size, stats[5];
    const uint8_t* headers;
    size_t header_bytes;
    const uint64_t* init;
    size_t init_count, segments, needed;
} ArmrImageInfo;
typedef uint64_t (*ArmrResolve)(void*, const uint8_t*, size_t);
typedef int (*ArmrPrepare)(void*, const ArmrElfView*, size_t);
ArmrGraph* armr_graph_new(void);
void armr_graph_destroy(ArmrGraph*);
int armr_graph_allow(const ArmrGraph*, ArmrElfView);
int armr_graph_load(const ArmrGraph*, ArmrElfView, uint64_t, int, void*,
                    ArmrResolve, uint64_t*, char*, size_t);
int armr_graph_finish(const ArmrGraph*, const uint64_t*, size_t, int, char*, size_t);
const ArmrImage* armr_graph_image(const ArmrGraph*, size_t);
int armr_image_load(ArmrElfView, uint64_t, void*, ArmrResolve, ArmrPrepare,
                    const ArmrImage**, char*, size_t);
void armr_image_destroy(const ArmrImage*);
void armr_image_info(const ArmrImage*, ArmrImageInfo*);
void armr_image_segment(const ArmrImage*, size_t, uint64_t*);
void armr_image_needed(const ArmrImage*, size_t, ArmrElfView*);
int armr_elf_query(const ArmrGraph*, const ArmrImage*, uint32_t, ArmrElfView,
                   uint64_t, uint64_t*);
int armr_elf_access(const ArmrGraph*, const ArmrImage*, uint32_t, uint64_t,
                    void*, size_t);
int armr_image_substitute(const ArmrImage*, uint64_t, const uint32_t*,
                          const uint32_t*, char*, size_t);

typedef struct ArmrHeap ArmrHeap;
typedef struct ArmrHeapCache { uint64_t fields[5]; } ArmrHeapCache;
/* Separate experimental ABI; initialize to zero, exclusive per session and
 * direction. Legacy callers retain the original 40-byte ArmrHeapCache. */
typedef struct ArmrHeapCachePair { ArmrHeapCache entries[2]; } ArmrHeapCachePair;
typedef struct ArmrHeapCachePairStats {
    uint64_t primary_hits, secondary_hits, capacity_fills, empty_fills,
        stale_fills, noninstalls, refused;
} ArmrHeapCachePairStats;
typedef struct ArmrHeapView { const uint8_t* data; size_t len; } ArmrHeapView;
typedef struct ArmrHeapEvent {
    uint64_t regs[4], thread, dispatch, jni_seq;
    ArmrHeapView name, jni, note, recent;
    int guest;
} ArmrHeapEvent;
ArmrHeap* armr_heap_create(uint64_t, size_t, size_t, size_t, size_t);
void armr_heap_destroy(ArmrHeap*);
void armr_heap_fidelity(int);
uint64_t armr_heap_generations(void);
uint32_t armr_heap_read(const ArmrHeap*, uint64_t, void*, size_t,
                        ArmrHeapCache*, int, uint64_t*);
uint32_t armr_heap_write(const ArmrHeap*, uint64_t, const void*, size_t,
                         ArmrHeapCache*, int, const ArmrHeapEvent*, uint64_t*);
void armr_heap_annotate(const ArmrHeap*, uint64_t, const ArmrHeapEvent*);
void armr_heap_label(const ArmrHeap*, const char*, int);
int armr_heap_failure(const ArmrHeap*, uint64_t*);
size_t armr_heap_text(const ArmrHeap*, uint64_t, size_t, int, char*, size_t);
uint64_t armr_heap_query(const ArmrHeap*, uint32_t, uint64_t, size_t);
int armr_heap_change(const ArmrHeap*, uint32_t, uint64_t, uint64_t, uint64_t,
                     uint64_t, uint64_t*, char*, size_t);

typedef struct ArmrSpace {
    const ArmrHeap* heap;
    void* context;
    int (*module)(void*, uint32_t, uint64_t, void*, size_t);
    size_t transfer_limit, string_limit;
} ArmrSpace;
int armr_space_access(const ArmrSpace*, uint32_t, uint64_t, void*, size_t);
int armr_space_call(const ArmrSpace*, uint32_t, uint64_t, uint64_t, uint64_t,
                    uint64_t*, char*, size_t);

typedef struct ArmrRegistry ArmrRegistry;
ArmrRegistry* armr_registry_create(uint64_t, size_t, int);
void armr_registry_destroy(ArmrRegistry*);
int armr_registry_add(ArmrRegistry*, uint32_t, const char*, size_t, uint64_t, uint32_t, char*, size_t);
int armr_registry_lookup(const ArmrRegistry*, const char*, size_t, uint32_t, uint64_t*);
int armr_registry_read(const ArmrRegistry*, uint64_t, uint8_t*, size_t);
size_t armr_registry_count(const ArmrRegistry*);
uint64_t armr_registry_begin(const ArmrRegistry*, uint32_t, uint64_t, const ArmrRtRegisters*);
void armr_registry_finish(const ArmrRegistry*, uint64_t, uint32_t, const uint64_t*, uint64_t, int, int, uint64_t, const char*, size_t);
uint64_t armr_registry_last(const ArmrRegistry*, uint32_t);
void armr_registry_recent(const ArmrRegistry*, uint32_t, size_t, ArmrRtText, void*);

typedef struct ArmrWorkers ArmrWorkers;
typedef struct ArmrSync ArmrSync;
typedef struct ArmrRtHost {
    const ArmrHeap* heap;
    void (*annotate)(void*, uint64_t, uint64_t, uint64_t, uint64_t);
    const ArmrThreads* threads;
    const ArmrTime* time;
    const ArmrTls* tls;
    void* context;
    uint64_t (*system_query)(uint32_t key);
    int (*request_exit)(void*, int);
    const ArmrSync* (*sync_domain)(void*);
    int (*read)(void* context, uint64_t address, uint8_t* to, size_t size);
    int (*write)(void* context, uint64_t address, const uint8_t* from,
                 size_t size);
    int (*writable)(void* context, uint64_t address, size_t size);
    /* memmove in guest memory; an unreadable source counts as zeros. */
    int (*copy)(void* context, uint64_t to, uint64_t from, size_t size);
    int (*fill)(void* context, uint64_t to, uint8_t value, size_t size);
    /* Guest heap; returns 0 when it is full. */
    uint64_t (*allocate)(void* context, uint64_t size, int zeroed);
    int (*release)(void* context, uint64_t address);
    int (*set_errno)(void* context, int value);
    int (*thread_id)(void* context, uint32_t* id);
    void (*describe)(void* context, uint64_t address, size_t size,
                     ArmrRtText text, void* text_context);
    const ArmrFiles* files;
    uint64_t (*stack_top)(void);
    uint64_t (*stack_base)(void);
    const ArmrWorkers* (*workers)(void*);
    int (*map_private_file)(void* context, uint64_t address, uint64_t bytes,
                            uint64_t offset, int descriptor);
    /* Address space for mappings, whole zeroed pages. Protections are the
     * PROT_* bits; `hint` is where the guest would like it. map_reserve
     * returns 0 when nothing fits. */
    uint64_t (*map_reserve)(void* context, uint64_t size, uint64_t protection,
                            uint64_t hint);
    int (*map_release)(void* context, uint64_t address, uint64_t size);
    int (*map_protect)(void* context, uint64_t address, uint64_t size,
                       uint64_t protection);
    /* Makes the pages read as zeros again. */
    int (*map_discard)(void* context, uint64_t address, uint64_t size);
    int (*valid_asset_manager)(void* context, uint64_t env, uint64_t object);
    /* The current thread's latest JNI calls, for diagnostics. */
    void (*jni_notes)(void* context, size_t limit, ArmrRtText text,
                      void* text_context);
} ArmrRtHost;
typedef struct ArmrWorkerHooks {
    void* context;
    const ArmrRtHost* host;
    uint64_t (*prepare)(void*, uint64_t, uint64_t, uint64_t, int);
    int (*execute)(void*, uint64_t, uint64_t*);
    void (*mark)(void*, uint64_t, uint32_t);
    void* (*open)(void*);
    int (*invoke)(void*, uint64_t, uint64_t, uint64_t, uint64_t, uint64_t*, char*, size_t);
    void (*close)(void*);
} ArmrWorkerHooks;
typedef struct ArmrSortSnapshot {
    uint64_t started, completed, failed, comparisons, swaps, wall_ns;
    uint64_t executor_setup_wall_ns, comparator_wall_ns, swap_wall_ns;
} ArmrSortSnapshot;
enum ArmrWorkerOp {
    ARMR_WORKER_CREATE, ARMR_WORKER_JOIN, ARMR_WORKER_DETACH, ARMR_WORKER_COUNT,
    ARMR_WORKER_ACTIVE, ARMR_WORKER_EXIT, ARMR_SORT_MODE, ARMR_SORT_ALGORITHM
};
ArmrWorkers* armr_workers_create(ArmrWorkerHooks);
void armr_workers_destroy(ArmrWorkers*);
uint64_t armr_workers_call(const ArmrWorkers*, uint32_t, uint64_t, uint64_t, uint64_t, uint64_t);
/* Sticky first terminal status (including zero); pure cleanup has no status. */
void armr_workers_request_exit_v1(const ArmrWorkers*, int);
int armr_workers_cancellation_requested_v1(const ArmrWorkers*);
int armr_workers_exit_status_v1(const ArmrWorkers*, int*);
int armr_workers_reap(const ArmrWorkers*, uint64_t, size_t*, size_t*);
int armr_workers_finalize(const ArmrWorkers*, void*, char*, size_t);
int armr_workers_snapshot(const ArmrWorkers*, ArmrSortSnapshot*);
ArmrSync* armr_sync_create(void);
void armr_sync_destroy(ArmrSync*);
size_t armr_sync_query(const ArmrSync*, uint32_t);
void armr_sync_text(const ArmrSync*, const ArmrRtHost*, int, char*, size_t);
int armr_sync_call(const ArmrSync*, const ArmrRtHost*, const char*,
                   uint64_t, uint64_t, uint64_t, uint32_t*);

ArmrFiles* armr_files_create(uint64_t transfer, uint64_t path);
void armr_files_destroy(ArmrFiles* files);
/* With a null root, finish configuration by selecting the guest cwd. */
int armr_files_mount(ArmrFiles* files, const char* prefix, const char* root,
                     int writable);
uint64_t armr_files_call(const ArmrRtHost* host, const char* operation,
                         uint64_t a, uint64_t b, uint64_t c, uint64_t d);
uint64_t armr_files_info(const ArmrFiles* files, uint32_t which, size_t* cleanup);

typedef struct ArmrRtRuntime ArmrRtRuntime;
typedef struct ArmrDlServices {
    const ArmrGraph* graph;
    void* context;
    ArmrResolve resolve;
    int (*invoke)(void*, uint64_t, const uint64_t*, uint64_t*);
    int (*sync)(void*);
} ArmrDlServices;
int armr_dl_attach(const ArmrRtRuntime*, ArmrDlServices, const ArmrElfView*,
                   size_t, char*, size_t);
/* 0 counts handles, 1 discards handles at exit, 2 shuts down. */
int armr_dl_control(const ArmrRtRuntime*, uint32_t, size_t*, char*, size_t);

/* Keep the handles alive until all calls return. Names and destructor
 * arrays are copied out, never borrowed across the boundary. */
int armr_rt_env_set(const ArmrRtRuntime*, const char* key, const char* value);
ArmrTime* armr_time_create(void*, int (*sleep)(void*, uint64_t, char*, size_t),
                           int (*now)(void*, int64_t*),
                           int (*parent)(void*, uint64_t, uint64_t*), int enabled);
void armr_time_destroy(ArmrTime*);
int armr_time_lifecycle(const ArmrTime*, const ArmrRtHost*, uint32_t op,
                        size_t* result, char* error, size_t capacity);
uint64_t armr_time_begin(const ArmrTime*);
void armr_time_end(const ArmrTime*, uint64_t generation, void* snapshot);
size_t armr_time_reads(const ArmrTime*);
int armr_time_add(void* bucket, uint64_t requested, uint64_t body, void* overflow);
ArmrThreads* armr_threads_create(void);
void armr_threads_destroy(ArmrThreads*);
enum ArmrThreadOp {
    ARMR_ATTACH, ARMR_ATTACH_AT, ARMR_DETACH, ARMR_STORAGE, ARMR_TID,
    ARMR_GUARD, ARMR_ATTACHED, ARMR_NICE, ARMR_SET_NICE, ARMR_AFFINITY,
    ARMR_SET_AFFINITY, ARMR_ERRNO, ARMR_SET_ERRNO
};
int armr_threads_call(const ArmrThreads*, const ArmrRtHost*, uint32_t op,
                      uint64_t a, uint64_t b, uint64_t* out, char*, size_t);
int armr_thread_rename(const ArmrThreads*, const uint8_t*, size_t, int java);
size_t armr_thread_name(const ArmrThreads*, uint8_t*, size_t);
size_t armr_rt_signal_count(const ArmrRtRuntime*, int stacks);
ArmrTls* armr_tls_create(size_t limit, int trace);
void armr_tls_destroy(ArmrTls*);
enum ArmrTlsOp {
    ARMR_TLS_CREATE, ARMR_TLS_DELETE, ARMR_TLS_GET, ARMR_TLS_SET,
    ARMR_TLS_DISCARD, ARMR_TLS_COMPLETE, ARMR_TLS_DESTRUCTORS, ARMR_TLS_KEYS,
    ARMR_TLS_VALUES, ARMR_TLS_CLEAR, ARMR_TLS_CPP_READY
};
uint64_t armr_tls_call(const ArmrTls*, const ArmrRtHost*, uint32_t op,
                       uint64_t a, uint64_t b);
typedef struct ArmrTlsDestructor { uint64_t function, value; } ArmrTlsDestructor;
size_t armr_tls_pass(const ArmrTls*, const ArmrRtHost*, ArmrTlsDestructor*, size_t);
typedef struct ArmrRtStreams ArmrRtStreams;

size_t armr_rt_asset_count(const ArmrRtRuntime* runtime, int managers);
typedef int (*ArmrRtCopyAsset)(void* out, uint64_t address, size_t length);
int armr_rt_copy_asset(const ArmrRtRuntime* runtime, uint64_t handle,
                       size_t limit, ArmrRtCopyAsset receive, void* out,
                       char* error, size_t capacity);

uint32_t armr_rt_version(void);

/* The guest imports the modules implement. Names are not terminated. */
size_t armr_rt_import_count(void);
uint32_t armr_rt_scalar_fp_inputs_v1(size_t index);
const char* armr_rt_import_name(size_t index, size_t* size);

ArmrRtRuntime* armr_rt_create(const ArmrRtHost* host);
void armr_rt_destroy(ArmrRtRuntime* runtime);
int armr_rt_take_choreographer_frame(const ArmrRtRuntime* runtime, uint64_t* three_words);
int armr_rt_take_looper_fd_callback(const ArmrRtRuntime* runtime, uint64_t* five_words);
int armr_rt_finish_looper_fd_callback(const ArmrRtRuntime* runtime, int32_t fd, uint64_t generation, int32_t keep);
int armr_rt_call(const ArmrRtRuntime* runtime, size_t index,
                 ArmrRtRegisters* registers, uint64_t* sleep_ns, char* error, size_t capacity);
/* The native executor observed a real AArch64 svc #0. Not a guest import. */
int armr_rt_raw_syscall(const ArmrRtRuntime* runtime,
                       ArmrRtRegisters* registers, uint64_t* sleep_ns, char* error, size_t capacity);
/* Closes open streams and releases the guest memory the modules hold. */
int armr_rt_shutdown(const ArmrRtRuntime* runtime, char* error,
                     size_t capacity);
size_t armr_rt_locale_count(const ArmrRtRuntime* runtime);
size_t armr_rt_stream_count(const ArmrRtRuntime* runtime);
/* Data symbols (stdin, __sF, ...). `name` becomes null past the last one. */
int armr_rt_data_symbol(const ArmrRtRuntime* runtime, size_t index,
                        const char** name, size_t* size, uint64_t* address,
                        char* error, size_t capacity);
int armr_rt_process_data_symbol_v1(const ArmrRtRuntime*, size_t, const char**, size_t*, uint64_t*, char*, size_t);
int armr_rt_release_process_symbols_v1(const ArmrRtRuntime*, char*, size_t);
/* Runtime lifecycle callbacks are synchronous native resource operations. */
typedef int (*ArmrBionicOperation)(void*, char*, size_t);
typedef int (*ArmrBionicStage)(void*, uint32_t, char*, size_t);
enum ArmrBionicShutdownStage {
    ARMR_BIONIC_AUDIO, ARMR_BIONIC_JUMPS, ARMR_BIONIC_TIME,
    ARMR_BIONIC_SYNC, ARMR_BIONIC_MODULES, ARMR_BIONIC_JNI,
    ARMR_BIONIC_GLES, ARMR_BIONIC_DYNAMIC_LOADER, ARMR_BIONIC_PROCESS_SYMBOLS
};
int armr_rt_bionic_initialize_v1(const ArmrRtRuntime*, void*, ArmrBionicOperation, char*, size_t);
int armr_rt_bionic_live_v1(const ArmrRtRuntime*, void*, ArmrBionicOperation, char*, size_t);
int armr_rt_bionic_shutdown_v1(const ArmrRtRuntime*, void*, ArmrBionicStage, char*, size_t);


/* Destructors registered with __cxa_atexit, in the order they must run. The
 * next one stays registered until it is completed. */
typedef struct ArmrRtFinalizer {
    uint64_t function;
    uint64_t argument;
    uint64_t dso;
} ArmrRtFinalizer;
size_t armr_rt_finalizer_count(const ArmrRtRuntime* runtime);
int armr_rt_finalizer_next(const ArmrRtRuntime* runtime,
                           ArmrRtFinalizer* next);
int armr_rt_finalizer_complete(const ArmrRtRuntime* runtime,
                               const ArmrRtFinalizer* done);
size_t armr_rt_finalizer_discard(const ArmrRtRuntime* runtime);

/* Separate guest memory mappings. */
size_t armr_rt_mapping_count(const ArmrRtRuntime* runtime);
/* Lines the guest has logged. */
size_t armr_rt_log_count(const ArmrRtRuntime* runtime);

/* Host side of a guest's zlib inflate; returns the zlib status. */
ArmrRtStreams* armr_rt_inflate_create(void);
void armr_rt_inflate_destroy(ArmrRtStreams* streams);
int armr_rt_inflate(const ArmrRtStreams* streams, const ArmrRtHost* host,
                    uint64_t stream);

#ifdef __cplusplus
}
#endif

#endif
