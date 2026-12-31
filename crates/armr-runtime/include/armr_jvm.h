#ifndef ARMR_JVM_H
#define ARMR_JVM_H
#include "armr_refs.h"
#ifdef __cplusplus
extern "C" {
#endif
/* The return value of guest JNI_OnLoad is a 32-bit jint, not a host VM version. */
int armr_jni_library_version_supported_v1(uint32_t guest_jint);
typedef struct ArmrJvm ArmrJvm;
enum ArmrJvmOp {
    ARMR_VM_START, ARMR_VM_ATTACH, ARMR_VM_DETACH, ARMR_VM_VERSION,
    ARMR_VM_CLASS, ARMR_VM_METHOD, ARMR_VM_CALL_OBJECT, ARMR_VM_CALL_VOID,
    ARMR_VM_GET_CLASS, ARMR_VM_GLOBAL, ARMR_VM_DELETE_LOCAL,
    ARMR_VM_DELETE_GLOBAL, ARMR_VM_DELETE_METHOD, ARMR_VM_SAME,
    ARMR_VM_EXCEPTION, ARMR_VM_CLEAR, ARMR_VM_REFERENCES, ARMR_VM_METHODS,
    ARMR_VM_THREADS, ARMR_VM_SHUTDOWN, ARMR_VM_LOCAL, ARMR_VM_WEAK,
    ARMR_VM_SUPER, ARMR_VM_ASSIGNABLE, ARMR_VM_INSTANCE,
    ARMR_VM_FIELD, ARMR_VM_DELETE_FIELD, ARMR_VM_FIELDS,
    ARMR_VM_TO_FIELD, ARMR_VM_FROM_FIELD, ARMR_VM_TO_METHOD, ARMR_VM_FROM_METHOD
};
typedef struct ArmrJvmRequest {
    uint32_t op;
    int32_t flag;
    uint64_t a, b;
    ArmrJniText name, signature;
} ArmrJvmRequest;
ArmrJvm* armr_jvm_create(void);
int armr_jvm_class_name(const ArmrJvm*,uint64_t,void*,ArmrJniReceive);
int armr_jvm_request(const ArmrJvm*, ArmrJvmRequest, uint64_t*, char*, size_t);
typedef struct ArmrJvmConstructor {
    uint64_t thread, guest_class, method_token, arguments;
    uint32_t jvalues; // 0 = guest va_list; 1 = guest jvalue array
} ArmrJvmConstructor;
// The guest class and result are IDs in this VM's guest heap, never host pointers.
int armr_jvm_construct(const ArmrJvm*, ArmrRefs*, const ArmrLocals*, const ArmrHeap*,
                       const ArmrSpace*, ArmrJvmConstructor, uint64_t*, char*, size_t);
// Exact primitive widths (Z/B/C/S/I/J/F/D = 0..7, reference = 8).
// A reference input/output is an opaque desktop registry token, never a guest VA.
typedef struct ArmrJvmFieldRequest {
    uint64_t receiver, field, value;
    uint32_t kind, is_static, write;
} ArmrJvmFieldRequest;
int armr_jvm_field(const ArmrJvm*, ArmrJvmFieldRequest, uint64_t*, char*, size_t);
void armr_jvm_destroy(ArmrJvm*);
#ifdef __cplusplus
}
#endif
#endif
