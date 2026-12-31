/* Native launcher model and owned host sessions.
 * Callback data is borrowed only during each call. Copy synchronously.
 * Native callers must not throw exceptions across these C functions. */
#ifndef ARMR_GUI_PROFILE_H
#define ARMR_GUI_PROFILE_H
#include <stddef.h>
#include <stdint.h>
#ifdef __cplusplus
extern "C" {
#endif

typedef struct ArmrGuiTextV1 {
    const char* data;
    size_t len;
} ArmrGuiTextV1;
typedef struct ArmrGuiProfileV1 {
    ArmrGuiTextV1 id, name, description, driver, exe, root_lib;
    uint64_t timeout;
    uint32_t staged;
} ArmrGuiProfileV1;
typedef struct ArmrGuiLaunchV1 {
    ArmrGuiTextV1 exe, cwd, data_dir, windows_args;
} ArmrGuiLaunchV1;
typedef int (*ArmrGuiTextReceiverV1)(void*, ArmrGuiTextV1);
typedef int (*ArmrGuiProfileReceiverV1)(void*, const ArmrGuiProfileV1*);
typedef int (*ArmrGuiLaunchReceiverV1)(void*, const ArmrGuiLaunchV1*);

int armr_gui_read_library_v1(ArmrGuiTextReceiverV1 root,
    ArmrGuiProfileReceiverV1 card, ArmrGuiTextReceiverV1 diagnostic,
    void* out, char* error, size_t capacity);
int armr_gui_prepare_launch_v1(const char* root, const char* id,
    const char* timeout, const char* extra, ArmrGuiLaunchReceiverV1 receive,
    void* out, char* error, size_t capacity);

/* The opaque session is exclusively owned by one GUI thread. Start takes
 * the same control/ownership path as the CLI. Poll callbacks are bounded and
 * synchronous. Stop requests graceful exit and escalates only the retained
 * child after a timeout. Destroy consumes the session and has a bounded
 * shutdown budget. */
typedef int (*ArmrGuiLogReceiverV1)(void*, ArmrGuiTextV1, int is_error);
int armr_gui_start_session_v1(const char* root, const char* id,
    const char* timeout, const char* extra, void** session,
    char* error, size_t capacity);
int armr_gui_poll_session_v1(void* session, ArmrGuiLogReceiverV1 log,
    void* out, int* running, int* exit_code, char* error, size_t capacity);
int armr_gui_stop_session_v1(void* session, char* error, size_t capacity);
void armr_gui_destroy_session_v1(void* session);

#ifdef __cplusplus
}
#endif
#endif
