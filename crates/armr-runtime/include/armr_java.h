#ifndef ARMR_JAVA_H
#define ARMR_JAVA_H
#include "armr_members.h"
#include "armr_refs.h"
#ifdef __cplusplus
extern "C" {
#endif
enum ArmrJavaCall { ARMR_JAVA_OBJECT, ARMR_JAVA_INT, ARMR_JAVA_LONG,
                    ARMR_JAVA_BOOLEAN, ARMR_JAVA_STATIC_OBJECT,
                    ARMR_JAVA_FLOAT, ARMR_JAVA_VOID, ARMR_JAVA_NEW_OBJECT };
typedef struct ArmrJavaRequest {
    uint64_t method, receiver, args, thread;
    uint32_t kind;
} ArmrJavaRequest;
// Native input is borrowed only during armr_java_with_args. A null saved
// pointer denotes jvalue[] (stack = caller-owned array). Otherwise stack
// is SP. The V callback borrows its synthetic va_list until it returns.
typedef struct ArmrJavaSavedArgs {
    uint64_t general[5], vector[8][2];
} ArmrJavaSavedArgs;
typedef int (*ArmrJavaInvoke)(void*, uint64_t);
int armr_java_with_args(const ArmrHeap*, uint64_t, const ArmrJavaSavedArgs*,
                        void*, ArmrJavaInvoke);
// Store the launch package once per runtime; an empty name is unconfigured.
int armr_java_configure_package(ArmrRefs*, ArmrJniText);
// With a source identity, copy the event instead of using the supplied fields.
int armr_motion_set(ArmrRefs*, uint64_t, uint64_t, int32_t, float, float, int64_t);
// 0 unmatched, 1 scalar, 2 String, 3 object (class and payload), 4 little-endian int[],
// 5 guest exception (class and message), -1 invalid runtime/arguments.
int armr_java_call(const ArmrRefs*, const ArmrMembers*, const ArmrLocals*,
                   const ArmrSpace*,
                   const ArmrFiles*, ArmrJavaRequest, uint64_t*, void*, void*, ArmrJniReceive);
#ifdef __cplusplus
}
#endif
#endif
