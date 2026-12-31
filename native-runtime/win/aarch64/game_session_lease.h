#pragma once
#include "host_platform.h"
#include <cstddef>
#include <string>

extern "C" int armr_game_session_begin(const unsigned char*, std::size_t,
                                       const unsigned char*, std::size_t);
extern "C" void armr_game_session_end();

// Host ownership only. No locks, handles or native paths enter the Android ABI.
class GameSessionLease {
public:
    GameSessionLease(const std::wstring& payload, const std::wstring& data) {
        const auto p = isomr::host::PathToUtf8(payload);
        const auto d = isomr::host::PathToUtf8(data);
        held_ = armr_game_session_begin(reinterpret_cast<const unsigned char*>(p.data()),p.size(),
                                        reinterpret_cast<const unsigned char*>(d.data()),d.size()) == 0;
    }
    GameSessionLease(const GameSessionLease&) = delete;
    GameSessionLease& operator=(const GameSessionLease&) = delete;
    ~GameSessionLease() { if (held_) armr_game_session_end(); }
    explicit operator bool() const { return held_; }
private:
    bool held_ = false;
};
