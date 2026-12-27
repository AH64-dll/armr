#ifndef ARMR_ARRAYS_H
#define ARMR_ARRAYS_H
#include "armr_runtime.h"
#include "armr_jni.h"
#ifdef __cplusplus
extern "C" {
#endif
typedef struct ArmrArrays ArmrArrays;
typedef struct ArmrElement {
    uint64_t identity, method;
    int32_t is_class;
    ArmrJniText type, value;
} ArmrElement;
int armr_objects_create(ArmrArrays*, uint64_t, ArmrJniText, size_t, const ArmrElement*);
int armr_objects_get(const ArmrArrays*, uint64_t, size_t, ArmrElement*, void*, void*, ArmrJniReceive);
int armr_objects_set(ArmrArrays*, uint64_t, size_t, const ArmrElement*);
size_t armr_objects_length(const ArmrArrays*, uint64_t, ArmrJniText);
size_t armr_objects_count(const ArmrArrays*);
int armr_objects_retained(const ArmrArrays*, uint64_t);
void armr_objects_remove(ArmrArrays*, uint64_t);
uint64_t armr_objects_next(ArmrArrays*);
enum ArmrArrayOp { ARMR_ARRAY_NEW, ARMR_ARRAY_GET, ARMR_ARRAY_RELEASE,
                   ARMR_ARRAY_READ, ARMR_ARRAY_WRITE };
ArmrArrays* armr_arrays_create(void);
void armr_arrays_destroy(ArmrArrays*);
size_t armr_arrays_length(const ArmrArrays*, uint64_t, size_t);
size_t armr_arrays_count(const ArmrArrays*, size_t, int);
int armr_arrays_input(ArmrArrays*, uint64_t, size_t, const void*, size_t, int);
int armr_arrays_copy(const ArmrArrays*, uint64_t, size_t, void*, size_t);
int armr_arrays_remove(ArmrArrays*, const ArmrHeap*, uint64_t);
int armr_arrays_call(ArmrArrays*, const ArmrHeap*, const ArmrSpace*, uint32_t,
                     size_t, uint64_t, const uint64_t*, uint64_t*, char*, size_t);
#ifdef __cplusplus
}
#endif
#endif
