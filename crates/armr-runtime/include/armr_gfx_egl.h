#ifndef ARMR_GFX_EGL_H
#define ARMR_GFX_EGL_H
#include <stddef.h>
#include <stdint.h>
#ifdef __cplusplus
extern "C" {
#endif
typedef struct ArmrEglState ArmrEglState;
typedef struct ArmrEglAttributes { int32_t words[69]; uint32_t len,no_match; } ArmrEglAttributes;
enum { ARMR_EGL_CONFIG=0,ARMR_EGL_CONTEXT=1,ARMR_EGL_PBUFFER=2,ARMR_EGL_WINDOW=3 };
#define ARMR_EGL_BAD_MEMORY UINT32_MAX
typedef int32_t (*ArmrEglRead)(void*,uint64_t,void*,size_t);
typedef int32_t (*ArmrEglWrite)(void*,uint64_t,const void*,size_t);
typedef uint32_t (*ArmrEglMatch)(void*,const int32_t*,size_t,int32_t*);
ArmrEglState* armr_egl_state_new_v1(void);
void armr_egl_state_drop_v1(ArmrEglState*);
void armr_egl_set_error_v1(const ArmrEglState*,uint32_t);
uint32_t armr_egl_take_error_v1(const ArmrEglState*);
enum { ARMR_EGL_DISPLAY_OBJECT=1,ARMR_EGL_CONFIG_OBJECT=2,
       ARMR_EGL_CONTEXT_OBJECT=3,ARMR_EGL_SURFACE_OBJECT=4,ARMR_EGL_SYNC_OBJECT=5 };
#define ARMR_EGL_ROOT UINT32_C(0x80000000)
uint64_t armr_egl_add_v2(const ArmrEglState*,uint32_t kind,uint64_t native,uint32_t flags);
uint64_t armr_egl_resolve_v2(const ArmrEglState*,uint32_t kind,uint64_t guest);
uint64_t armr_egl_current_v2(const ArmrEglState*,uint32_t kind,uint64_t native);
uint32_t armr_egl_flags_v2(const ArmrEglState*,uint32_t kind,uint64_t guest);
int32_t armr_egl_prepare_binding_v2(const ArmrEglState*,uint64_t context,uint64_t surface);
void armr_egl_bind_v2(const ArmrEglState*,uint64_t context,uint64_t surface);
int32_t armr_egl_bound_v2(const ArmrEglState*,uint64_t native_context,uint64_t native_surface);
uint32_t armr_egl_retire_v2(const ArmrEglState*,uint32_t kind,uint64_t guest);
uint64_t armr_egl_first_v2(const ArmrEglState*,uint32_t kind);
void armr_egl_reset_v2(const ArmrEglState*);
int32_t armr_egl_active_v3(const ArmrEglState*);
int32_t armr_egl_activate_v3(const ArmrEglState*);
int32_t armr_egl_deactivate_v3(const ArmrEglState*);
typedef uint32_t (*ArmrEglSyncDriver)(void*,uint32_t,uint64_t,uint64_t,uint32_t,uint64_t,uint64_t*,int32_t*);
const char* armr_egl_sync_name_v1(uint32_t);
uint32_t armr_egl_sync_dispatch_v1(const ArmrEglState*,uint32_t,const uint64_t (*)[4],uint64_t*,void*,
    ArmrEglSyncDriver,ArmrEglRead,ArmrEglWrite);
uint32_t armr_egl_attributes_v1(uint64_t,uint32_t,void*,ArmrEglRead,ArmrEglWrite,ArmrEglAttributes*);
typedef uint32_t (*ArmrEglConfigs)(void*,const int32_t*,uint64_t*,size_t,size_t*);
uint32_t armr_egl_choose_v2(const ArmrEglState*,uint32_t,const uint64_t*,void*,ArmrEglRead,ArmrEglWrite,ArmrEglConfigs);
uint32_t armr_egl_choose_v1(uint32_t,const uint64_t*,uint64_t,void*,ArmrEglRead,ArmrEglWrite,ArmrEglMatch);
uint32_t armr_egl_ints_v1(uint64_t,int32_t,uint64_t,int32_t,uint32_t,void*,ArmrEglRead,ArmrEglWrite);
int32_t armr_egl_config_value_v1(int32_t,int32_t);
#ifdef __cplusplus
}
#endif
#endif
