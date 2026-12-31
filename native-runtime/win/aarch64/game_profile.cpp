#include "game_profile.h"
#include "armr_profile_file.h"
#include "host_platform.h"

#include <utility>

namespace isomr {
namespace {

int ReceiveProfile(void* out, const ArmrProfileViewV1* view) noexcept {
    try {
        GameProfile p;
        const auto copy = [](ArmrProfileTextV1 text) {
            return std::string(text.data, text.len);
        };
        p.id = copy(view->id);
        p.display_name = copy(view->name);
        p.driver = view->native_activity ? GameDriver::kNativeActivity
            : view->pvz ? GameDriver::kPvz : GameDriver::kUnity;
        p.payload_dir = copy(view->payload);
        p.data_dir = copy(view->data);
        p.root_lib = copy(view->root_lib);
        p.package_name = copy(view->package_name);
        p.package_version = copy(view->package_version);
        p.package_code_path = copy(view->package_code_path);
        p.exe = copy(view->exe);
        p.script = copy(view->script);
        p.native_activity_entry = copy(view->native_activity_entry);
        p.native_activity_worker_render = view->native_activity_worker_render != 0;
        p.native_activity_guest_owner_render = view->native_activity_guest_owner_render != 0;
        p.native_activity_recreate_once = view->native_activity_recreate_once != 0;
        p.desc = copy(view->description);
        p.render_timeout = view->render_timeout;
        p.heap_capacity_mib = view->heap_capacity_mib;
        p.host_inflate = view->host_inflate != 0;
        p.compact_heap = view->compact_heap != 0;
        *static_cast<GameProfile*>(out) = std::move(p);
        return 1;
    } catch (...) {
        return 0;
    }
}
}  // namespace

bool LoadGameProfile(const std::wstring& path, GameProfile* profile,
                     std::string* error) {
    char message[512]{};
    const auto utf8 = host::PathToUtf8(path);
    if (!armr_load_game_profile_v1(utf8.c_str(), ReceiveProfile, profile,
                                   message, sizeof(message))) {
        if (error) *error = message;
        return false;
    }
    return true;
}

bool ValidateNativeActivityEntry(GameProfile& profile, std::uint32_t* fixed_orientation, std::string* error) {
    if (profile.driver != GameDriver::kNativeActivity) return true;
    std::string entry;
    const auto receive = [](void* out, ArmrProfileTextV1 text) noexcept -> int {
        try {
            static_cast<std::string*>(out)->assign(text.data, text.len);
            return 1;
        } catch (...) { return 0; }
    };
    char message[512]{};
    if (!armr_validate_native_activity_entry_v2(profile.payload_dir.c_str(),
            profile.package_name.c_str(), profile.root_lib.c_str(), receive,
            &entry, fixed_orientation, message, sizeof(message))) {
        if (error) *error = message;
        return false;
    }
    if (entry != profile.native_activity_entry) {
        if (error) *error = "NativeActivity entry changed before game ownership was acquired; relaunch.";
        return false;
    }
    profile.native_activity_entry = std::move(entry);
    return true;
}

std::wstring FindGamesDirectory() {
    std::wstring directory;
    const auto receive = [](void* out, ArmrProfileTextV1 text) noexcept -> int {
        try {
            auto& path = *static_cast<std::wstring*>(out);
            path = host::PathFromUtf8(std::string(text.data, text.len));
            return !path.empty();
        } catch (...) {
            return 0;
        }
    };
    if (!armr_find_games_directory_v1(receive, &directory)) return {};
    return directory;
}

std::wstring ResolveGameProfilePath(const std::wstring& game_id) {
    // A direct --game argument is an id, never a path.
    if (game_id.empty() || game_id == L"." || game_id == L".." ||
        game_id.find_first_of(L"/\\:") != std::wstring::npos) return {};
    const std::wstring games = FindGamesDirectory();
    if (games.empty()) return std::wstring();
    return games + host::kPathSeparatorW + game_id + L".profile";
}
}  // namespace isomr
