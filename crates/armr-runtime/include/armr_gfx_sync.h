#ifndef ARMR_GFX_SYNC_H
#define ARMR_GFX_SYNC_H
#include <stdint.h>
#include <stddef.h>
#ifdef __cplusplus
extern "C" {
#endif
typedef struct ArmrSyncs ArmrSyncs;
typedef uint32_t (*ArmrSyncDriver)(void*,uint32_t,uint64_t,const uint64_t*,uint64_t*,int32_t*,int32_t*);
typedef int32_t (*ArmrSyncWrite)(void*,uint64_t,const void*,size_t);
#define ARMR_SYNC_BAD_MEMORY UINT32_MAX
ArmrSyncs* armr_syncs_new_v1(void);
void armr_syncs_drop_v1(ArmrSyncs*);
const char* armr_sync_name_v1(uint32_t);
uint32_t armr_sync_dispatch_v1(ArmrSyncs*,uint32_t,const uint64_t (*)[5],uint64_t*,void*,
    ArmrSyncDriver,ArmrSyncWrite);
uint32_t armr_sync_shutdown_v1(ArmrSyncs*,void*,ArmrSyncDriver);
#ifdef __cplusplus
}
#endif
#endif
