/* C interface of the Rust runtime modules (crates/armr-runtime). It mirrors
 * crates/armr-runtime/src/abi.rs; change both together and raise the version
 * there and here. Functions returning int give 1 for success and 0 for
 * failure, with a message in `error`. */
#ifndef ARMR_RUNTIME_H
#define ARMR_RUNTIME_H

#include <stddef.h>
#include <stdint.h>

#define ARMR_RT_VERSION 2u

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
typedef struct ArmrRtHost {
    void* context;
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
    /* Guest file descriptors. Paths and buffers are guest addresses. A
     * negative result is a failure that has set the guest's errno. */
    int (*file_open)(void* context, uint64_t path, uint64_t flags,
                     uint64_t mode);
    int (*file_close)(void* context, int descriptor);
    int64_t (*file_read)(void* context, int descriptor, uint64_t to,
                         uint64_t size);
    int64_t (*file_write)(void* context, int descriptor, uint64_t from,
                          uint64_t size);
    int64_t (*file_seek)(void* context, int descriptor, int64_t offset,
                         int origin);
} ArmrRtHost;

typedef struct ArmrRtRuntime ArmrRtRuntime;
typedef struct ArmrRtStreams ArmrRtStreams;

uint32_t armr_rt_version(void);

/* The guest imports the modules implement. Names are not terminated. */
size_t armr_rt_import_count(void);
const char* armr_rt_import_name(size_t index, size_t* size);

ArmrRtRuntime* armr_rt_create(const ArmrRtHost* host);
void armr_rt_destroy(ArmrRtRuntime* runtime);
int armr_rt_call(const ArmrRtRuntime* runtime, size_t index,
                 ArmrRtRegisters* registers, char* error, size_t capacity);
/* Closes open streams and releases the guest memory the modules hold. */
int armr_rt_shutdown(const ArmrRtRuntime* runtime, char* error,
                     size_t capacity);
size_t armr_rt_locale_count(const ArmrRtRuntime* runtime);
size_t armr_rt_stream_count(const ArmrRtRuntime* runtime);
/* Data symbols (stdin, __sF, ...). `name` becomes null past the last one. */
int armr_rt_data_symbol(const ArmrRtRuntime* runtime, size_t index,
                        const char** name, size_t* size, uint64_t* address,
                        char* error, size_t capacity);

/* printf formatting for other modules. The arguments are in the guest
 * va_list, or when that is 0, follow `named` general-register arguments. */
int armr_rt_format(const ArmrRtHost* host, const ArmrRtRegisters* registers,
                   size_t named, uint64_t va_list_address, uint64_t format,
                   ArmrRtText text, void* text_context, char* error,
                   size_t capacity);

/* Host side of a guest's zlib inflate; returns the zlib status. */
ArmrRtStreams* armr_rt_inflate_create(void);
void armr_rt_inflate_destroy(ArmrRtStreams* streams);
int armr_rt_inflate(const ArmrRtStreams* streams, const ArmrRtHost* host,
                    uint64_t stream);

#ifdef __cplusplus
}
#endif

#endif
