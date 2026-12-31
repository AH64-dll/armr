#ifndef ARMR_NATIVES_H
#define ARMR_NATIVES_H
#include "armr_jni.h"
#include "armr_runtime.h"
#include "armr_refs.h"
#ifdef __cplusplus
extern "C" {
#endif
typedef struct ArmrNatives ArmrNatives;
typedef struct ArmrNativeBatch ArmrNativeBatch;
typedef struct ArmrNativeDescriptor {
    ArmrJniText type, name, signature;
} ArmrNativeDescriptor;
ArmrNatives* armr_natives_create(void);
void armr_natives_destroy(ArmrNatives*);
// Returns 1 on success, 0 for a rejected batch, -1 for unreadable guest memory.
int armr_natives_stage(const ArmrSpace*, uint64_t, int32_t, ArmrNativeBatch**);
void armr_natives_discard(ArmrNativeBatch*);
int armr_natives_commit(ArmrNatives*, ArmrJniText, ArmrNativeBatch*);
typedef int (*ArmrNativeCodeCheck)(void*, uint64_t);
int armr_natives_commit_package(ArmrNatives*,const ArmrRefs*,const ArmrFiles*,ArmrJniText,
    ArmrNativeBatch*,void*,ArmrNativeCodeCheck);
int armr_natives_dex_proven(const ArmrNatives*,uint64_t,uint64_t);
// A null class resets all registrations.
int armr_natives_remove(ArmrNatives*, ArmrJniText);
uint64_t armr_natives_find(const ArmrNatives*, ArmrNativeDescriptor, uint64_t*);
uint64_t armr_natives_resolve(const ArmrNatives*, uint64_t, uint64_t);
// Query size with null. Copy borrowed spans before unlocking the registry.
size_t armr_natives_list(const ArmrNatives*, ArmrNativeDescriptor*, size_t);
typedef struct ArmrNativeRegistrationView {
    ArmrNativeDescriptor descriptor;
    ArmrJniText package;
    int32_t declared_static; // -1 legacy/unverified, 0 instance, 1 static
} ArmrNativeRegistrationView;
size_t armr_natives_list_proven(const ArmrNatives*,ArmrNativeRegistrationView*,size_t);
#ifdef __cplusplus
}
#endif
#endif
