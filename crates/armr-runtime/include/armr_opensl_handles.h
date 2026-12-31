#pragma once
#include <stddef.h>
#include <stdint.h>

#ifdef __cplusplus
extern "C" {
#endif
typedef struct ArmrSlHandles ArmrSlHandles;
typedef struct { char symbol[48]; uint8_t uuid[16]; } ArmrSlIidDefinition;
typedef struct { uint8_t uuid[16]; uint32_t required; } ArmrSlIidRequest;
uint32_t armr_sl_iid_count_v1(void);
uint32_t armr_sl_iid_definition_v1(uint32_t, ArmrSlIidDefinition*);
uint32_t armr_sl_iid_kind_v1(const uint8_t*);
uint32_t armr_sl_negotiate_v1(uint32_t,const ArmrSlIidRequest*,size_t,uint32_t*);
typedef struct ArmrSlHandleView {
    uint64_t handle, engine, mix;
    uint32_t kind, realized;
} ArmrSlHandleView;
typedef struct ArmrSlHandleBinding {
    uint64_t handle;
    uint32_t kind, reserved;
} ArmrSlHandleBinding;
typedef struct ArmrSlVolumeRequest {
    /* COM headers define interface as a macro on Windows. Keep the same ABI. */
    uint64_t interface_handle, arg;
    uint32_t slot, stereo;
} ArmrSlVolumeRequest;
typedef struct ArmrSlControlReply { uint32_t value, width; } ArmrSlControlReply;
typedef int32_t (*ArmrSlApplyControl)(void*,uint32_t,int16_t,uint32_t);
ArmrSlHandles* armr_sl_handles_create_v1(void);
uint32_t armr_sl_handles_volume_v1(ArmrSlHandles*,const ArmrSlVolumeRequest*,void*,ArmrSlApplyControl,ArmrSlControlReply*);
uint32_t armr_sl_handles_config_v1(ArmrSlHandles*,uint64_t,const uint8_t*,size_t,uint32_t,uint32_t*);
void armr_sl_handles_destroy_v1(ArmrSlHandles*);
uint32_t armr_sl_handles_add_v1(ArmrSlHandles*,const ArmrSlHandleView*,const ArmrSlHandleBinding*,size_t);
uint32_t armr_sl_handles_realize_v1(ArmrSlHandles*,uint64_t);
uint32_t armr_sl_handles_state_v1(const ArmrSlHandles*,uint64_t,uint32_t*);
uint32_t armr_sl_handles_get_v1(const ArmrSlHandles*,uint64_t,uint32_t,uint64_t*);
uint32_t armr_sl_handles_owner_v1(const ArmrSlHandles*,uint64_t,uint32_t,uint32_t,ArmrSlHandleView*);
uint32_t armr_sl_handles_parent_v1(const ArmrSlHandles*,uint64_t,uint64_t);
uint32_t armr_sl_handles_remove_v1(ArmrSlHandles*,uint64_t,uint32_t published);
size_t armr_sl_handles_count_v1(const ArmrSlHandles*);
void armr_sl_handles_clear_v1(ArmrSlHandles*);
#ifdef __cplusplus
}
#endif
