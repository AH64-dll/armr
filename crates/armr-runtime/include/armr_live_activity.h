#pragma once
#include <stddef.h>
#include <stdint.h>
#include "armr_runtime.h"

#ifdef __cplusplus
extern "C" {
#endif
typedef struct ArmrLiveActivity ArmrLiveActivity;
typedef struct ArmrLiveActivityCallbacks {
    void* context;
    uint64_t (*code)(void*, uint64_t);
    /* 1=returned, 0=fault, -2=observed nonreturning clean process exit. */
    int (*invoke)(void*, uint64_t, const uint64_t*, size_t, uint64_t*);
} ArmrLiveActivityCallbacks;
typedef struct ArmrLiveActivityInput {
    uint64_t vm, env, clazz, asset_manager, entry, window;
    uint32_t width, height;
} ArmrLiveActivityInput;

/* Owner-thread only, with borrowed runtime/callbacks and owned pinned guest ABI
 * allocations. The native caller must drop the activity before shutting down
 * the actual guest runtime. Native input is optional; saved bytes are used only for actual explicit recreation. */
int armr_live_activity_open_v1(const ArmrRtRuntime*, const char* package,
                               ArmrLiveActivityInput, ArmrLiveActivityCallbacks,
                               ArmrLiveActivity**, char*, size_t);
/* V2 accepts exact host-owned saved bytes copied into a distinct guest
 * pinned allocation. No bytes denotes an ordinary new Activity. */
#define ARMR_NATIVE_ACTIVITY_MAX_SAVED_BYTES (1024u * 1024u)
int armr_live_activity_open_v2(const ArmrRtRuntime*, const char* package,
                               ArmrLiveActivityInput, ArmrLiveActivityCallbacks,
                               const uint8_t*, size_t, ArmrLiveActivity**, char*, size_t);
/* worker_rendering is 0 for the prior strict owner-draw contract or 1
 * for independently presented guest output. Real frames still required. */
int armr_live_activity_open_v3(const ArmrRtRuntime*, const char*, ArmrLiveActivityInput,
                               ArmrLiveActivityCallbacks, const uint8_t*, size_t, uint32_t worker_rendering,
                               ArmrLiveActivity**, char*, size_t);
int armr_live_activity_worker_redraw_hint_v1(ArmrLiveActivity*, char*, size_t);
int armr_live_activity_finish_requested_v1(ArmrLiveActivity*, uint32_t*, char*, size_t);
/* Executes the actual saved-instance callback once into max-sized owner
 * output; callback malloc bytes are copied and released by real ownership. */
int armr_live_activity_save_v1(ArmrLiveActivity*, uint8_t*, size_t, size_t*, char*, size_t);
int armr_live_activity_draw_v1(ArmrLiveActivity*, char*, size_t);
/* Owner thread feeds one supported host motion/key transition while focused.
 * Apps without registered queue callbacks keep the redraw-only route. */
int armr_live_activity_motion_v1(ArmrLiveActivity*, int32_t, float, float, int64_t, char*, size_t);
/* Device/contact are opaque integer identities, never host pointers. Action 3 cancels all, 4 cancels only if that contact is still active. */
int armr_live_activity_contact_v1(ArmrLiveActivity*,int32_t,int64_t,int64_t,float,float,float,int64_t,char*,size_t);
/* Standardized physical samples: A/B/X/Y, back/guide/start, sticks, shoulders, dpad U/D/L/R.
 * lx/ly/rx/ry are signed; both triggers are 0..32767. Disconnected ends held state. */
typedef struct ArmrLiveGamepad { uint32_t connected, buttons; int16_t axes[6]; } ArmrLiveGamepad;
int armr_live_activity_gamepad_v1(ArmrLiveActivity*,const ArmrLiveGamepad*,int64_t,char*,size_t);
int armr_live_activity_key_v1(ArmrLiveActivity*, int32_t, int32_t, int64_t, char*, size_t);
/* End actual held keys before deactivation, with canceled release flags. */
int armr_live_activity_cancel_keys_v1(ArmrLiveActivity*, int64_t, char*, size_t);
/* Actual desktop states: 0 focus lost, 1 focus gained, 2 minimized, 3
 * restored. Minimize pauses retaining surface; restore resumes without
 * inventing focus. Flags out: bit0 visible/resumed, bit1 effective focus. */
int armr_live_activity_window_state_v1(ArmrLiveActivity*, uint32_t, uint32_t*, char*, size_t);
/* Actual pending + issued queue events for bounded worker close drain. */
int armr_live_activity_pending_input_v1(ArmrLiveActivity*, size_t*, char*, size_t);
int armr_live_activity_finish_v1(ArmrLiveActivity*, char*, size_t);
/* final_process=1 only for true terminal host closure, never recreation. */
int armr_live_activity_finish_v2(ArmrLiveActivity*, uint32_t final_process, char*, size_t);
/* Proves the actual old worker(s) exited before releasing pinned storage,
 * even if a successor Activity now needs a distinct pinned address. */
int armr_live_activity_mark_quiesced_v1(ArmrLiveActivity*, char*, size_t);
/* -1: invalid explicit setting; 0: leave default; 1: validated W x H. */
int armr_live_activity_initial_viewport_v1(uint32_t* width, uint32_t* height);
void armr_live_activity_drop_v1(ArmrLiveActivity*);
#ifdef __cplusplus
}
#endif
