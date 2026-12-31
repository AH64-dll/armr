#ifndef ARMR_REFS_H
#define ARMR_REFS_H
#include "armr_jni.h"
#include "armr_locals.h"
#include "armr_runtime.h"
#ifdef __cplusplus
extern "C" {
#endif
typedef struct ArmrRefs ArmrRefs;
// Metadata-only per-package class-token relations; -1 is unknown, not false.
int armr_jni_package_parent(const ArmrRefs*,const ArmrFiles*,ArmrJniText,void*,ArmrJniReceive);
int armr_jni_package_assignability(const ArmrRefs*,const ArmrFiles*,ArmrJniText,ArmrJniText);
enum ArmrRefKind { ARMR_LOCAL_CLASS, ARMR_LOCAL_OBJECT, ARMR_GLOBAL_CLASS,
                   ARMR_GLOBAL_OBJECT, ARMR_UNPIN, ARMR_RESET_REFS, ARMR_RECLAIM };
enum ArmrRefQuery { ARMR_REF_COUNT, ARMR_REF_FIRST, ARMR_REF_LIVE,
                    ARMR_REF_DELETED, ARMR_REF_PINNED };
enum ArmrRefWrite { ARMR_TEXT_SET, ARMR_TEXT_APPEND, ARMR_TEXT_ACTION };
typedef struct ArmrRefView {
    uint64_t identity, backend, method;
    ArmrJniText name, value;
} ArmrRefView;
// JNI slots 163 and 167 copy the guest input before a local handle is made.
int armr_string_new(const ArmrSpace*, uint32_t, uint64_t, int32_t, void*, ArmrJniReceive);
int armr_string_call(ArmrRefs*, const ArmrHeap*, const ArmrSpace*, const ArmrLocals*,
                     uint64_t, uint32_t, uint64_t, uint64_t, uint64_t*);
// Region: 1 success, -1 Java bounds error, 0 invalid reference or guest output.
int armr_string_region(const ArmrRefs*, const ArmrSpace*,const ArmrLocals*,uint64_t,uint32_t,uint64_t,int32_t,int32_t,uint64_t);
size_t armr_string_count(const ArmrRefs*, int);
int armr_string_clear(ArmrRefs*, const ArmrHeap*);
ArmrRefs* armr_refs_create(void);
void armr_refs_destroy(ArmrRefs*);
uint64_t armr_refs_put(ArmrRefs*, uint32_t, uint64_t, ArmrRefView);
// Read-only spans are borrowed until mutation. Copy before writing.
// JNI 1.6 ref types: 0 invalid, 1 local, 2 global, 3 weak global. The host
// serializes VM state and lends an already-created backend ref when nonzero.
// NIO slots receive guest virtual addresses only. A non-direct buffer has
// address zero and capacity UINT64_MAX; no guest address becomes a host pointer.
uint64_t armr_jni_direct_buffer(ArmrRefs*,const ArmrLocals*,const ArmrHeap*,uint64_t thread,uint32_t slot,uint64_t source,uint64_t capacity);
uint32_t armr_jni_ref_type(const ArmrRefs*, const ArmrLocals*, uint64_t thread, uint64_t source);
uint64_t armr_jni_alias(ArmrRefs*, const ArmrLocals*, const ArmrHeap*, uint64_t thread,
                        uint64_t source, uint32_t ref_type, uint64_t backend);
int armr_refs_get(const ArmrRefs*, uint32_t, uint64_t, ArmrRefView*);
int armr_refs_object(const ArmrRefs*, ArmrJniText, ArmrRefView*);
int armr_refs_write(ArmrRefs*, uint64_t, uint32_t, ArmrJniText);
int armr_refs_append(ArmrRefs*, uint64_t, ArmrJniText, uint64_t);
void armr_refs_clear_backend(ArmrRefs*, uint32_t, uint64_t);
uint64_t armr_refs_query(const ArmrRefs*, uint32_t, uint32_t, uint64_t);
int armr_refs_resolve(const ArmrRefs*, uint64_t, int, int, uint64_t*);
int armr_refs_remove(ArmrRefs*, uint32_t, uint64_t, int);
// Released VM-internal strong aliases; drain at synchronous method/reclaim boundaries.
uint64_t armr_refs_next_retained(ArmrRefs*);
#ifdef __cplusplus
}
#endif
#endif
