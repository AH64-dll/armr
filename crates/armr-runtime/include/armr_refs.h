#ifndef ARMR_REFS_H
#define ARMR_REFS_H
#include "armr_jni.h"
#ifdef __cplusplus
extern "C" {
#endif
typedef struct ArmrRefs ArmrRefs;
enum ArmrRefKind { ARMR_LOCAL_CLASS, ARMR_LOCAL_OBJECT, ARMR_GLOBAL_CLASS,
                   ARMR_GLOBAL_OBJECT, ARMR_UNPIN, ARMR_RESET_REFS };
enum ArmrRefQuery { ARMR_REF_COUNT, ARMR_REF_FIRST, ARMR_REF_LIVE,
                    ARMR_REF_DELETED, ARMR_REF_PINNED };
typedef struct ArmrRefInput {
    uint64_t address, identity, backend;
    ArmrJniText name;
    void* ptr;
    void (*destroy)(void*);
} ArmrRefInput;
ArmrRefs* armr_refs_create(void);
void armr_refs_destroy(ArmrRefs*);
// Consumes the record even on failure. Returned pointers from get/object
// are borrowed until the corresponding erase, under the JNI mutex.
uint64_t armr_refs_put(ArmrRefs*, uint32_t, ArmrRefInput);
void* armr_refs_get(const ArmrRefs*, uint32_t, uint64_t);
void* armr_refs_object(const ArmrRefs*, int (*)(const void*));
uint64_t armr_refs_query(const ArmrRefs*, uint32_t, uint32_t, uint64_t);
int armr_refs_resolve(const ArmrRefs*, uint64_t, int, int, uint64_t*);
int armr_refs_remove(ArmrRefs*, uint32_t, uint64_t, int);
#ifdef __cplusplus
}
#endif
#endif
