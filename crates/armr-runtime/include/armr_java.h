#ifndef ARMR_JAVA_H
#define ARMR_JAVA_H
#include "armr_members.h"
#include "armr_refs.h"
#ifdef __cplusplus
extern "C" {
#endif
enum ArmrJavaCall { ARMR_JAVA_OBJECT, ARMR_JAVA_INT, ARMR_JAVA_LONG,
                    ARMR_JAVA_BOOLEAN, ARMR_JAVA_STATIC_OBJECT };
typedef struct ArmrJavaRequest {
    uint64_t method, receiver, args;
    uint32_t kind;
} ArmrJavaRequest;
// 0 unmatched, 1 scalar, 2 String, 3 Integer, 4 Long, -1 error.
int armr_java_call(const ArmrRefs*, const ArmrMembers*, const ArmrSpace*,
                   const ArmrFiles*, ArmrJavaRequest, uint64_t*, void*, ArmrJniReceive);
#ifdef __cplusplus
}
#endif
#endif
