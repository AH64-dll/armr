/* The view and its UTF-8 slices are borrowed only during the callback.
 * The file path is a terminated trusted local UTF-8 path to games/<id>.profile.
 * The callback must copy wanted fields synchronously and never throw across the ABI. */
#ifndef ARMR_PROFILE_FILE_H
#define ARMR_PROFILE_FILE_H
#include <stddef.h>
#include <stdint.h>
#ifdef __cplusplus
extern "C" {
#endif

typedef struct ArmrProfileTextV1 {
    const char* data;
    size_t len;
} ArmrProfileTextV1;
/* Returns seconds in [1,86400] or zero for an invalid borrowed UTF-8 argument. */
uint64_t armr_profile_parse_timeout_v1(ArmrProfileTextV1 text);
typedef struct ArmrProfileViewV1 {
    ArmrProfileTextV1 id, name, payload, data, root_lib, package_name,
        package_version, package_code_path, exe, script, description;
    uint64_t render_timeout;
    uint32_t heap_capacity_mib, pvz, host_inflate, compact_heap;
    /* Native-only route revalidated against this payload's actual manifest. */
    uint32_t native_activity;
    ArmrProfileTextV1 native_activity_entry;
    uint32_t native_activity_worker_render, native_activity_recreate_once;
    uint32_t native_activity_guest_owner_render;
} ArmrProfileViewV1;
typedef int (*ArmrReceiveProfileTextV1)(void*, ArmrProfileTextV1);
/* Caller owns the selected game lease before revalidating. */
int armr_validate_native_activity_entry_v1(const char* payload_utf8,
    const char* package_utf8, const char* root_library_utf8,
    ArmrReceiveProfileTextV1 receive, void* out, char* error, size_t error_capacity);
/* Same under-lease admission, also reports fixed NDK orientation: 0 none, 1 portrait, 2 landscape. */
int armr_validate_native_activity_entry_v2(const char* payload_utf8,
    const char* package_utf8, const char* root_library_utf8,
    ArmrReceiveProfileTextV1 receive, void* out, uint32_t* fixed_orientation, char* error, size_t error_capacity);
int armr_find_games_directory_v1(ArmrReceiveProfileTextV1 receive, void* out);
/* Fixed NDK SONAME identities, not a guarantee of any symbol or graphics version. */
int armr_profile_visit_android_sonames_v1(ArmrReceiveProfileTextV1 receive, void* out);
/* Discover eligible ARM64 siblings only in the selected trusted payload.
 * Full checked ELF preflight remains separate. */
int armr_profile_native_siblings_v1(const char* payload_utf8,
                                    ArmrReceiveProfileTextV1 receive, void* out,
                                    char* error, size_t error_capacity);
typedef int (*ArmrReceiveProfileV1)(void*, const ArmrProfileViewV1*);
int armr_load_game_profile_v1(const char* path_utf8, ArmrReceiveProfileV1 receive,
                              void* out, char* error, size_t error_capacity);
#ifdef __cplusplus
}
#endif
#endif
