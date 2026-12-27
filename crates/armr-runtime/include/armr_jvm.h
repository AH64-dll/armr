#ifndef ARMR_JVM_H
#define ARMR_JVM_H
#include "armr_jni.h"
#ifdef __cplusplus
extern "C" {
#endif
typedef struct ArmrJvm ArmrJvm;
enum ArmrJvmOp {
    ARMR_VM_START, ARMR_VM_ATTACH, ARMR_VM_DETACH, ARMR_VM_VERSION,
    ARMR_VM_CLASS, ARMR_VM_METHOD, ARMR_VM_CALL_OBJECT, ARMR_VM_CALL_VOID,
    ARMR_VM_GET_CLASS, ARMR_VM_GLOBAL, ARMR_VM_DELETE_LOCAL,
    ARMR_VM_DELETE_GLOBAL, ARMR_VM_DELETE_METHOD, ARMR_VM_SAME,
    ARMR_VM_EXCEPTION, ARMR_VM_CLEAR, ARMR_VM_REFERENCES, ARMR_VM_METHODS,
    ARMR_VM_THREADS, ARMR_VM_SHUTDOWN
};
typedef struct ArmrJvmRequest {
    uint32_t op;
    int32_t flag;
    uint64_t a, b;
    ArmrJniText name, signature;
} ArmrJvmRequest;
ArmrJvm* armr_jvm_create(void);
int armr_jvm_request(const ArmrJvm*, ArmrJvmRequest, uint64_t*, char*, size_t);
void armr_jvm_destroy(ArmrJvm*);
#ifdef __cplusplus
}
#endif
#endif
