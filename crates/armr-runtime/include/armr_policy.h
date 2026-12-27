#ifndef ARMR_POLICY_H
#define ARMR_POLICY_H
#include "armr_runtime.h"
#include "armr_jni.h"
#ifdef __cplusplus
extern "C" {
#endif
typedef struct ArmrPolicy ArmrPolicy;
ArmrPolicy* armr_policy_create(void);
// No desktop JVM: retain truthful offline answers even without a profile file.
ArmrPolicy* armr_policy_create_offline(void);
void armr_policy_destroy(ArmrPolicy*);
size_t armr_policy_load(ArmrPolicy*, ArmrJniText, char*, size_t);
// 0 absent, 1 integer, 2 vector bits, 3 string, 4 object, 5 array, -1 error.
int armr_policy_find(const ArmrPolicy*, ArmrJniText, ArmrJniText, ArmrJniText,
                     ArmrJniText, uint64_t*, void*, ArmrJniReceive);
int armr_jni_file_size(const ArmrFiles*, ArmrJniText, uint64_t*);
#ifdef __cplusplus
}
#endif
#endif
