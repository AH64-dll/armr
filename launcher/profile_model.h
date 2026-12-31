#pragma once

// The portable native launcher model is also usable without the Windows GUI.
// All profile validation, discovery, and argv construction belong to Rust.

#include "armr_gui_profile.h"

#include <cstdint>
#include <string>
#include <utility>
#include <vector>

namespace armr_launcher {

struct Profile {
    std::string id, name, desc, driver, exe, root_lib;
    std::uint64_t render_timeout = 600;
    bool staged = false;
};

struct Library {
    std::string root;
    std::vector<Profile> games;
    std::vector<std::string> diagnostics;
};

struct Launch {
    std::string exe, cwd, data_dir, args;
};

inline std::string Copy(ArmrGuiTextV1 text) {
    return std::string(text.data, text.len);
}

inline bool ReadLibrary(Library& result, std::string& error) {
    Library next;
    const auto root = [](void* out, ArmrGuiTextV1 text) noexcept -> int {
        try {
            static_cast<Library*>(out)->root = Copy(text);
            return 1;
        } catch (...) { return 0; }
    };
    const auto profile = [](void* out, const ArmrGuiProfileV1* card) noexcept -> int {
        try {
            static_cast<Library*>(out)->games.push_back(Profile{
                Copy(card->id), Copy(card->name), Copy(card->description),
                Copy(card->driver), Copy(card->exe), Copy(card->root_lib),
                card->timeout, card->staged != 0});
            return 1;
        } catch (...) { return 0; }
    };
    const auto diagnostic = [](void* out, ArmrGuiTextV1 text) noexcept -> int {
        try {
            static_cast<Library*>(out)->diagnostics.push_back(Copy(text));
            return 1;
        } catch (...) { return 0; }
    };
    char message[512]{};
    if (!armr_gui_read_library_v1(root, profile, diagnostic, &next,
                                  message, sizeof(message))) {
        error = message;
        return false;
    }
    result = std::move(next);
    return true;
}

inline bool PrepareLaunch(const std::string& root, const std::string& id,
                          const char* timeout, const char* extra,
                          Launch& result, std::string& error) {
    Launch next;
    const auto receive = [](void* out, const ArmrGuiLaunchV1* plan) noexcept -> int {
        try {
            *static_cast<Launch*>(out) = Launch{
                Copy(plan->exe), Copy(plan->cwd), Copy(plan->data_dir),
                Copy(plan->windows_args)};
            return 1;
        } catch (...) { return 0; }
    };
    char message[512]{};
    if (!armr_gui_prepare_launch_v1(root.c_str(), id.c_str(), timeout, extra,
                                   receive, &next, message, sizeof(message))) {
        error = message;
        return false;
    }
    result = std::move(next);
    return true;
}

struct SessionLine {
    std::string text;
    bool error = false;
};
struct SessionPoll {
    std::vector<SessionLine> lines;
    bool running = false;
    int exit_code = 0;
};

class Session {
public:
    Session() = default;
    ~Session() { Reset(); }
    Session(const Session&) = delete;
    Session& operator=(const Session&) = delete;

    bool Start(const std::string& root, const std::string& id,
               const char* timeout, const char* extra,
               std::string& error) {
        if (handle_) { error = "Session already owned."; return false; }
        char message[512]{};
        if (!armr_gui_start_session_v1(root.c_str(), id.c_str(), timeout, extra,
                                       &handle_, message, sizeof(message))) {
            error = message;
            return false;
        }
        return true;
    }

    bool Poll(SessionPoll& result, std::string& error) {
        SessionPoll next;
        int running = 0;
        char message[512]{};
        const auto log = [](void* out, ArmrGuiTextV1 text, int is_error) noexcept -> int {
            try {
                static_cast<SessionPoll*>(out)->lines.push_back({Copy(text), is_error != 0});
                return 1;
            } catch (...) { return 0; }
        };
        if (!armr_gui_poll_session_v1(handle_, log, &next, &running, &next.exit_code,
                                      message, sizeof(message))) {
            error = message;
            return false;
        }
        next.running = running != 0;
        result = std::move(next);
        return true;
    }

    bool Stop(std::string& error) {
        char message[512]{};
        if (!armr_gui_stop_session_v1(handle_, message, sizeof(message))) {
            error = message;
            return false;
        }
        return true;
    }

    void Reset() noexcept {
        if (handle_) armr_gui_destroy_session_v1(handle_);
        handle_ = nullptr;
    }
private:
    void* handle_ = nullptr;
};

} // namespace armr_launcher
