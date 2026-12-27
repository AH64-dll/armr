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
// Copy scalar extras to a newly registered local Bundle under the VM lock.
int armr_bundle_snapshot(const ArmrRefs*, uint64_t source_identity, uint64_t destination);
// Frozen C ABI tags returned by armr_java_call; see jni_dispatch_abi.rs.
enum ArmrJavaReplyTag { ARMR_REPLY_ERROR = -1, ARMR_REPLY_UNMATCHED = 0,
    ARMR_REPLY_SCALAR = 1, ARMR_REPLY_STRING = 2, ARMR_REPLY_OBJECT = 3,
    ARMR_REPLY_INT_ARRAY = 4, ARMR_REPLY_THROW = 5, ARMR_REPLY_LOCAL_ALIAS = 6,
    ARMR_REPLY_BUNDLE_SNAPSHOT = 7 };
int armr_java_call(const ArmrRefs*, const ArmrMembers*, const ArmrLocals*,
                   const ArmrSpace*,
                   const ArmrFiles*, ArmrJavaRequest, uint64_t*, void*, void*, ArmrJniReceive);
#ifdef __cplusplus
}
#endif
#endif
