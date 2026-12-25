// SPDX-License-Identifier: MIT
#ifndef ARMR_EGL_SESSION_H
#define ARMR_EGL_SESSION_H
#include "armr_angle.h"
#ifdef __cplusplus
extern "C" {
#endif
// Private, directly linked host calls. ARMR Rust owns the session state and
// performs ordered rollback. Handles are native, never APK-visible.
enum armr_display_kind { ARMR_MESA_HEADLESS=0, ARMR_X11=1, ARMR_WAYLAND=2, ARMR_D3D11=3 };
typedef struct armr_egl_session_api_v1 {
    uint32_t abi_version, struct_size;
    int32_t (*thread_idle)(void);
    uintptr_t (*display)(uint32_t kind, uintptr_t native_display);
    int32_t (*initialize)(uintptr_t d);
    int32_t (*bind_gles)(void);
    uintptr_t (*config)(uintptr_t d, uint32_t pbuffer, uint32_t visual);
    uintptr_t (*surface)(uintptr_t d, uintptr_t config, uintptr_t native_window,
                         uint32_t width, uint32_t height);
    uintptr_t (*context)(uintptr_t d, uintptr_t config);
    int32_t (*bind)(uintptr_t d, uintptr_t s, uintptr_t c);
    int32_t (*configure_draw)(uintptr_t d, uintptr_t s, uint32_t vsync);
    int32_t (*destroy_context)(uintptr_t d, uintptr_t c);
    int32_t (*destroy_surface)(uintptr_t d, uintptr_t s);
    int32_t (*terminate)(uintptr_t d);
} armr_egl_session_api_v1;
const armr_egl_session_api_v1 *armr_egl_get_session_api_v1(void);
typedef struct armr_egl_query_api_v1 {
    uint32_t abi_version,struct_size;
    int32_t (*attribute)(uintptr_t d,uintptr_t config,int32_t key,int32_t *value);
    int32_t (*surface)(uintptr_t d,uintptr_t surface,int32_t key,int32_t *value);
} armr_egl_query_api_v1;
const armr_egl_query_api_v1 *armr_egl_get_query_api_v1(void);
#ifdef __cplusplus
}
#endif
#endif
