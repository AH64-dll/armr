#ifndef ARMR_MEMBERS_H
#define ARMR_MEMBERS_H
#include "armr_runtime.h"
#include "armr_jni.h"
#ifdef __cplusplus
extern "C" {
#endif
typedef struct ArmrMembers ArmrMembers;
typedef struct ArmrMemberView {
    uint64_t identity, backend;
    int32_t is_static;
    ArmrJniText type, name, signature;
} ArmrMemberView;
ArmrMembers* armr_members_create(void);
void armr_members_destroy(ArmrMembers*);
// With no heap, look up an ID without creating one.
uint64_t armr_member_id(ArmrMembers*, const ArmrHeap*, ArmrMemberView);
// Output bytes are borrowed until the corresponding member is removed.
int armr_member_get(const ArmrMembers*, uint64_t, ArmrMemberView*);
int armr_member_remove(ArmrMembers*, const ArmrHeap*, uint64_t);
size_t armr_member_count(const ArmrMembers*);
uint64_t armr_member_first(const ArmrMembers*);
#ifdef __cplusplus
}
#endif
#endif
