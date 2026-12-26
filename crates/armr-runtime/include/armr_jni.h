#ifndef ARMR_JNI_H
#define ARMR_JNI_H
#include <stdint.h>
#include <stddef.h>
#ifdef __cplusplus
extern "C" {
#endif

typedef struct ArmrJniText {
    const char* data;
    size_t length;
} ArmrJniText;
typedef int (*ArmrJniReceive)(void*, const char*, size_t);
typedef int (*ArmrJniUnits)(void*, const uint16_t*, size_t);
enum ArmrJniSlotKind { ARMR_JNI_RESERVED = 1, ARMR_JNI_IMPLEMENTED, ARMR_JNI_UNSUPPORTED };
int armr_jni_slot(int, size_t, void*, ArmrJniReceive);
typedef struct ArmrJniVaList {
    uint64_t stack, general_top, vector_top;
    int32_t general_offset, vector_offset;
} ArmrJniVaList;
int armr_jni_va_valid(const ArmrJniVaList*);
uint64_t armr_jni_general(const ArmrJniVaList*, size_t);
struct ArmrHeap;
uint64_t armr_jni_allocate(const struct ArmrHeap*, uint32_t, ArmrJniText, ArmrJniText);
int armr_jni_recover(const struct ArmrHeap*, uint64_t, void*, ArmrJniReceive);
int armr_jni_matches(ArmrJniText, ArmrJniText, int);
int armr_jni_descriptor(ArmrJniText, int);
int armr_jni_decode(ArmrJniText, void*, ArmrJniUnits, size_t*, size_t*);
int armr_jni_encode(const uint16_t*, size_t, void*, ArmrJniReceive);
int armr_jni_scalar(ArmrJniText, ArmrJniText, ArmrJniText, uint32_t*);
int armr_jni_lookup(ArmrJniText, ArmrJniText, void*, ArmrJniReceive);
int armr_jni_integer(ArmrJniText, ArmrJniText, int32_t*);
int armr_jni_string(ArmrJniText, ArmrJniText, void*, ArmrJniReceive);

#ifdef __cplusplus
}
#endif
#endif
