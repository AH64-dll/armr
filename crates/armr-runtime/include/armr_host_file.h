/* Trusted host-side bounded input. No guest paths, pointer ownership transfer
 * or temporary allocation: caller keeps its buffer alive until return. */
#ifndef ARMR_HOST_FILE_H
#define ARMR_HOST_FILE_H
#include <stddef.h>
#include <stdint.h>
#ifdef __cplusplus
extern "C" {
#endif

typedef int (*ArmrHostAllocateFileV1)(void* out, size_t size, uint8_t** writable);
int armr_host_read_whole_file_v1(const char* path_utf8, uint64_t max_size,
                                  ArmrHostAllocateFileV1 allocate, void* out,
                                  char* error, size_t error_capacity);

#ifdef __cplusplus
}
#endif
#endif
