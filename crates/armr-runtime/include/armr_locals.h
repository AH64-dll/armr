#ifndef ARMR_LOCALS_H
#define ARMR_LOCALS_H
#include "armr_jni.h"
#ifdef __cplusplus
extern "C" {
#endif
typedef struct ArmrLocals ArmrLocals;
typedef int (*ArmrLocalRefs)(void*, const uint64_t*, size_t);
enum ArmrLocalOp {
    ARMR_LOCAL_OWNER, ARMR_LOCAL_TRACK, ARMR_LOCAL_FORGET, ARMR_LOCAL_PUSH,
    ARMR_LOCAL_DETACH, ARMR_LOCAL_PENDING, ARMR_LOCAL_CLEAR, ARMR_LOCAL_BIND,
    ARMR_LOCAL_ENSURE
};
ArmrLocals* armr_locals_create(void);
void armr_locals_destroy(ArmrLocals*);
uint64_t armr_local_op(const ArmrLocals*, uint32_t, uint64_t, uint64_t);
int armr_local_refs(const ArmrLocals*, uint64_t, int, uint64_t, void*, ArmrLocalRefs);
int armr_local_throw(const ArmrLocals*, uint64_t, ArmrJniText, ArmrJniText, uint64_t);
int armr_local_exception(const ArmrLocals*, uint64_t, void*, void*, uint64_t*, ArmrJniReceive);
#ifdef __cplusplus
}
#endif
#endif
