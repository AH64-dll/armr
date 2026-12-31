#ifdef _WIN32
#define NOMINMAX
#define WIN32_LEAN_AND_MEAN
#include <windows.h>
#endif

#include "host_platform.h"
#include "armr_heap_layout.h"
#include "armr_frame_timing.h"
#include "armr_profile_file.h"
#include "aarch64_profile_runtime.h"
#include "game_session_lease.h"
#include "bionic_runtime.h"
#include "ctr_entry_bridge.h"
#include "game_profile.h"
#include "live_activity_host.h"
#include "game_script.h"
#include "native_gles.h"
#include "pvz_inflate_host.h"
#ifdef _WIN32
#include "ui/game_window.h"
#endif

#include <cerrno>
#include <atomic>
#include <chrono>
#include <condition_variable>
#include <cstdlib>
#include <cstdio>
#include <cwchar>
#include <mutex>
#include <string>
#include <string_view>
#include <thread>
#include <unordered_set>
#include <utility>
#include <vector>

namespace {

int InsertGuestSoname(void* out, ArmrProfileTextV1 name) noexcept {
    try {
        static_cast<std::unordered_set<std::string>*>(out)->emplace(name.data, name.len);
        return 1;
    } catch (...) { return 0; }
}

void ReportFailure(const char* stage, const std::string& error) {
    const std::size_t recent = error.find(" recent=");
    const std::size_t summary_size =
        recent == std::string::npos ? error.size() : recent;
    std::fprintf(stderr,
                 "ISOMR_CTR_FAILURE_SUMMARY stage=%s error=%.*s\n",
                 stage, static_cast<int>(summary_size), error.c_str());
    std::fprintf(stderr,
                 "ISOMR_CTR_ENTRY stage=%s result=fail error=%s\n",
                 stage, error.c_str());
}

bool ParseAddressArgument(std::wstring_view text, std::uint64_t* value) {
    if (text.empty() || value == nullptr) return false;
    const std::wstring owned(text);
    wchar_t* end = nullptr;
    errno = 0;
    const unsigned long long parsed = std::wcstoull(owned.c_str(), &end, 0);
    if (errno != 0 || end == owned.c_str() || end == nullptr ||
        *end != L'\0' || parsed == 0)
        return false;
    *value = static_cast<std::uint64_t>(parsed);
    return true;
}

// Joins path parts with the host's separator.
std::wstring JoinPath(std::wstring base, std::wstring_view part) {
    base.push_back(isomr::host::kPathSeparatorW);
    base.append(part);
    return base;
}

bool HostPathExists(const std::wstring& path) {
    return isomr::host::PathExists(isomr::host::PathToUtf8(path));
}

}  // namespace

// The probe works on wide strings on both hosts: wmain hands them over on
// Windows, and main below converts the UTF-8 arguments on Linux.
static int ProbeMain(int argc, wchar_t** argv) {
    armr_startup_begin_v1();
    std::setvbuf(stdout, nullptr, _IONBF, 0);
    // Surface what threw when a worker's uncaught exception reaches
    // std::terminate; without this the process dies via fastfail with no
    // diagnostic at all.
    std::set_terminate([]() {
        if (const auto eptr = std::current_exception()) {
            try {
                std::rethrow_exception(eptr);
            } catch (const std::exception& e) {
                std::fprintf(stderr, "ISOMR_TERMINATE what=%s\n", e.what());
            } catch (...) {
                std::fprintf(stderr, "ISOMR_TERMINATE unknown exception\n");
            }
        } else {
            std::fprintf(stderr, "ISOMR_TERMINATE no active exception\n");
        }
        std::fflush(nullptr);
        std::abort();
    });

    // `--game <id>` selects a title through its games/<id>.profile manifest:
    // the profile supplies the payload/data/lib paths plus package identity,
    // engine driver, and per-game feature flags, so the probe carries no
    // game-specific constants. The resolved paths are rewritten into the
    // positional <lib> <payload> <data> form the rest of the launcher uses.
    isomr::GameProfile game_profile;
    bool has_game_profile = false;
    std::wstring resolved_lib, resolved_payload, resolved_data;
    std::wstring resolved_script;
    std::wstring game_compat_path;  // games/<id>.compat (tracked defaults)
    // games/lib/play-services-absent.compat: shared, lowest-priority answers
    // that report Google Play services as not installed.
    std::wstring shared_compat_path;
    std::vector<std::wstring> opt_storage;
    std::vector<wchar_t*> arg_storage;
    if (argc >= 2 && argv != nullptr && argv[1] != nullptr &&
        std::wcscmp(argv[1], L"--game") == 0) {
        if (argc < 3 || argv[2] == nullptr) {
            std::fputs("usage: ArmrCtrEntryProbe --game <id> "
                       "[native-render-timeout=N] [present-pacing=10..360] "
                       "[native-instruction-budget=N] "
                       "[breakpoint=<address>] "
                       "[sync-trace] [lane-probe]\n",
                       stderr);
            return 2;
        }
        std::string profile_error;
        const std::wstring profile_path =
            isomr::ResolveGameProfilePath(argv[2]);
        if (profile_path.empty() ||
            !isomr::LoadGameProfile(profile_path, &game_profile,
                                    &profile_error)) {
            std::fprintf(stderr, "game '%s': %s\n",
                         isomr::host::PathToUtf8(argv[2]).c_str(),
                         profile_error.c_str());
            return 2;
        }
        has_game_profile = true;
        const std::wstring games_dir = isomr::FindGamesDirectory();
        // The typed Rust profile loader resolved the same paths used by
        // "armr import". Do not join that absolute path to the root twice.
        resolved_payload = isomr::host::PathFromUtf8(game_profile.payload_dir);
        resolved_data = isomr::host::PathFromUtf8(game_profile.data_dir);
        resolved_lib = JoinPath(resolved_payload, isomr::host::PathFromUtf8(game_profile.root_lib));
        // Lifecycle script: profile `script=` names a file under games/;
        // absent it, games/<id>.lua is tried so a script alone opts a game
        // into the scripted path. Missing file = legacy C++ driver path.
        const std::wstring script_name = isomr::host::PathFromUtf8(
            game_profile.script.empty() ? game_profile.id + ".lua"
                                        : game_profile.script);
        const std::wstring script_path = JoinPath(games_dir, script_name);
        const bool script_disabled = isomr::host::EnvFlag("ARMR_NO_SCRIPT");
        if (game_profile.driver != isomr::GameDriver::kNativeActivity && !script_disabled && HostPathExists(script_path))
            resolved_script = script_path;
        const std::wstring compat_path =
            JoinPath(games_dir, isomr::host::PathFromUtf8(game_profile.id) + L".compat");
        if (HostPathExists(compat_path)) game_compat_path = compat_path;
        const std::wstring play_services_path = JoinPath(
            JoinPath(games_dir, L"lib"), L"play-services-absent.compat");
        if (HostPathExists(play_services_path))
            shared_compat_path = play_services_path;
        arg_storage.push_back(argv[0]);
        arg_storage.push_back(resolved_lib.data());
        arg_storage.push_back(resolved_payload.data());
        arg_storage.push_back(resolved_data.data());
        for (int i = 3; i < argc; ++i) arg_storage.push_back(argv[i]);
        arg_storage.push_back(nullptr);
        argc = static_cast<int>(arg_storage.size()) - 1;
        argv = arg_storage.data();
        std::printf("ISOMR_GAME id=%s name=%s driver=%s lib=%s\n",
                    game_profile.id.c_str(), game_profile.display_name.c_str(),
                    game_profile.driver == isomr::GameDriver::kNativeActivity ? "native_activity" :
                        game_profile.driver == isomr::GameDriver::kPvz ? "pvz" : "unity",
                    game_profile.root_lib.c_str());
    }
    if (argc < 4 || argv == nullptr || argv[1] == nullptr ||
        argv[2] == nullptr || argv[3] == nullptr) {
        std::fputs(
            "usage: ArmrCtrEntryProbe <libmain.so> <payload-root> <data-root> "
            "[breakpoint=<address>]\n"
            "   or: ArmrCtrEntryProbe --game <id> [options]\n",
            stderr);
        return 2;
    }

    isomr::Aarch64ProfileRuntimeConfig config;
    // Forensic write watch on the LawnApp object (block size 8112,
    // measured via DescribeRange at ISOMR_STRASSIGN): trap every write
    // to the ResourceManager pointer slot at +0x940 with before/after
    // snapshots and guest pc/lr.
    // The LawnApp+0x940 corruption it trapped is fixed; the watch forces
    // slow-path memory callbacks (10-50x) and PvZ1's load never completes
    // inside a render budget with it on, so frame-flow runs leave it off.
    config.heap_watch_allocation_size = 0;
    config.heap_watch_range_offset = 0;
    config.heap_watch_range_size = 0;
    // Unity repeatedly over-reserves 512 MiB, trims each mapping to a
    // 256 MiB-aligned arena, and commits only the pages it uses. The freed
    // ~256 MiB head/tail holes can never satisfy the next contiguous 512 MiB
    // reservation, so each cycle consumes a fresh stride — ~14 cycles
    // exhausted an 8 GiB arena during CTR's bundle load (run219 ENOMEM).
    // Keep generous sparse virtual address capacity; this is not an eager
    // host allocation.
    // Profile capacity was range-checked by the shared Rust parser.
    // Preserve the unprofiled launcher's historical 32 GiB address window.
    const std::size_t heap_mib = has_game_profile ? game_profile.heap_capacity_mib : 32768U;
    config.heap_capacity = heap_mib * 1024U * 1024U;
    // A profile must opt into relocation. Existing commercial profiles keep
    // their legacy address assumptions. Users can explicitly select a named
    // layout or the older numeric base, but not an ambiguous mix of both.
    {
        const auto override_base = isomr::host::Env("ARMR_GUEST_HEAP_BASE");
        const auto override_layout = isomr::host::Env("ARMR_HEAP_LAYOUT");
        if ((!override_base.empty() && !override_layout.empty()) ||
            (!override_layout.empty() && override_layout != "compact" && override_layout != "legacy")) {
            std::fputs("Choose ARMR_HEAP_LAYOUT=compact or legacy, or set only ARMR_GUEST_HEAP_BASE.\n", stderr);
            return 2;
        }
        const std::string choice = !override_base.empty() ? override_base :
            !override_layout.empty() ? override_layout :
            (has_game_profile && game_profile.compact_heap ? "compact" : "legacy");
        const auto chosen = armr_profile_heap_base_v1(
            reinterpret_cast<const uint8_t*>(choice.data()), choice.size(), config.heap_base,
            config.heap_capacity, config.first_module_base, config.import_base);
        if (!chosen) {
            std::fputs("Invalid or overlapping guest heap placement; no guest was launched.\n", stderr);
            return 2;
        }
        config.heap_base = chosen;
        if (choice != "legacy")
            std::printf("ISOMR_DIRECT_HEAP base=0x%llx\n", static_cast<unsigned long long>(chosen));
    }
    // PvZ1's OBB central-directory parse, EA service init, and the guest
    // zlib inflate of main.rsb (30 MB compressed -> 35 MB raw) are all
    // CPU-heavy; the earlier 100M, 8G, and 4T budgets all exhausted
    // mid-load. The menu-scene deserialize runs inside a single
    // nativeRender call and is a genuinely enormous serial workload
    // (object graph still growing past ~600 MiB at the 4T cap), so give
    // it a much larger per-call budget; tunable via
    // native-instruction-budget=N below.
    config.instruction_budget =
        std::size_t{4096} * 1000U * 1000U * 1000U * 16U;
    // The bounded owner-thread NativeActivity route does not use the legacy
    // enormous Unity loading call budget. One blocked guest redraw or start
    // must return a diagnostic rather than trapping the owner indefinitely.
    if (has_game_profile && game_profile.driver == isomr::GameDriver::kNativeActivity)
        config.instruction_budget = 100000000;
    // PvZ's EAAudioCore drives the OpenSL ES engine entry points; the
    // timed-discard shim answers them without an audio device.
    config.opensl_mode = isomr::NativeOpenSlMode::kTimedDiscard;
    // Match the accepted Candy launcher default: high-resolution waitable
    // timers. The kSleepFor default rounds every nanosleep/futex-timeout to
    // the ~15.6ms Windows timer tick, which is a uniform per-wait slowdown for
    // a sync-heavy title like CTR.
    config.nanosleep_backend =
        isomr::BionicNanosleepBackend::kHighResolutionWaitable;
    const GameSessionLease lease(argv[2], argv[3]);
    if (!lease) {
        std::fputs("Could not reserve game payload and save directories; close the other launcher and retry.\n", stderr);
        return 2;
    }
    if (has_game_profile) {
        std::string admission_error;
        std::uint32_t fixed_orientation=0;
        if (!isomr::ValidateNativeActivityEntry(game_profile, &fixed_orientation, &admission_error)) {
            ReportFailure("native-activity-admission", admission_error);
            return 2;
        }
        if(game_profile.driver==isomr::GameDriver::kNativeActivity) {
            std::uint32_t width=0,height=0;
            const int override_mode=armr_live_activity_initial_viewport_v1(&width,&height);
            if(override_mode<0) {
                std::fputs("Invalid ARMR_NATIVE_VIEWPORT: use WIDTHxHEIGHT, 64..4096 per axis, max 8388608 pixels.\n",stderr);
                return 2;
            }
            if(override_mode>0) {
                isomr::NativeGles::SetProcessInitialSurfaceSize(static_cast<std::int32_t>(width),static_cast<std::int32_t>(height));
            } else if(fixed_orientation==1 || fixed_orientation==2) {
                std::int32_t w=0,h=0;
                isomr::NativeGles::ProcessLogicalSurfaceSize(&w,&h);
                if ((fixed_orientation==1 && w>h) || (fixed_orientation==2 && h>w)) std::swap(w,h);
                isomr::NativeGles::SetProcessInitialSurfaceSize(w,h);
                std::fprintf(stderr,"ARMR_ACTIVITY_DISPLAY manifest=%s logical=%dx%d\n",fixed_orientation==1?"portrait":"landscape",w,h);
            }
        }
    }
    config.file_mounts = {{"/app", argv[2]}, {"/data", argv[3], true}};
    // Unity resolves jar:file://!/assets/... Addressables URLs to the bare
    // in-archive path (/assets/...) rather than sourceDir!entry, so expose
    // the payload's extracted assets tree at the same absolute path. Mounts
    // are longest-prefix matched, so /app and /data still win where they
    // overlap; a missing assets directory simply skips the mount.
    {
        std::wstring assets_root = JoinPath(argv[2], L"assets");
        config.file_mounts.push_back({"/assets", std::move(assets_root)});
    }
    config.guest_current_directory = "/data";
    if (!armr_profile_visit_android_sonames_v1(InsertGuestSoname, &config.host_dependencies)) {
        ReportFailure("android-namespace", "cannot establish host-backed Android library names");
        return 2;
    }
    // Discover eligible native sibling names using the same mounted,
    // descriptor-validated Rust platform services as the guest files layer.
    {
        const auto payload = isomr::host::PathToUtf8(argv[2]);
        char catalog_error[512]{};
        if (!armr_profile_native_siblings_v1(payload.c_str(),
            InsertGuestSoname, &config.dlopen_sibling_libraries, catalog_error, sizeof catalog_error)) {
            ReportFailure("native-sibling-catalog", catalog_error);
            return 2;
        }
    }
    config.fail_closed_unimplemented_imports = true;
    // The dispatch journal serializes every imported-call record (name,
    // args, result string) under a mutex on the hot memcpy/malloc/mutex
    // paths — thousands of contended writes a second during resource
    // streaming. It exists only to feed the watchdog's stall tail dump.
    // Default it off; opt back in with ISOMR_IMPORT_JOURNAL=1.
    config.import_journal_enabled = [] {
        return isomr::host::EnvFlag("ISOMR_IMPORT_JOURNAL");
    }();
    // Package identity comes from the selected game profile. The legacy
    // positional launch (no profile) falls back to the CTR default that
    // predated profiles.
    config.jni_compatibility.package_name =
        has_game_profile ? game_profile.package_name : "com.zeptolab.ctr.ads";
    config.jni_compatibility.package_code_path =
        has_game_profile ? game_profile.package_code_path : "/app";
    config.jni_compatibility.package_version =
        has_game_profile && !game_profile.package_version.empty()
            ? game_profile.package_version
            : "4.0.2";
    std::uint64_t native_render_timeout =
        has_game_profile ? game_profile.render_timeout : 600;
    for (int argi = 4; argi < argc; ++argi) {
        constexpr std::wstring_view kBreakpointPrefix = L"breakpoint=";
        constexpr std::wstring_view kRenderTimeoutPrefix =
            L"native-render-timeout=";
        constexpr std::wstring_view kInstructionBudgetPrefix =
            L"native-instruction-budget=";
        const std::wstring_view option(argv[argi]);
        constexpr std::wstring_view kPresentPacingPrefix = L"present-pacing=";
        if (option.starts_with(kPresentPacingPrefix)) {
            const std::wstring fps_text(
                option.substr(kPresentPacingPrefix.size()));
            const wchar_t* fps_begin = fps_text.c_str();
            wchar_t* fps_end = nullptr;
            const double fps = std::wcstod(fps_begin, &fps_end);
            if (fps_end == fps_begin || *fps_end != L'\0' ||
                !(fps >= 10.0 && fps <= 360.0)) {
                std::fputs("invalid present pacing\n", stderr);
                return 2;
            }
            isomr::NativeGles::SetProcessPresentPacingFps(fps);
            std::printf("ISOMR_PRESENT_PACING config=%.3f\n", fps);
            continue;
        }
        if (option.starts_with(kRenderTimeoutPrefix)) {
            const auto arg = option.substr(kRenderTimeoutPrefix.size());
            // Numeric settings are ASCII on both hosts; the Rust profile parser
            // validates the entire string, not just a leading digit prefix.
            std::string text;
            if (arg.size() <= 256 * 1024) {
                text.reserve(arg.size());
                for (const auto c : arg) {
                    if (static_cast<unsigned long>(c) > 127) {
                        text.clear();
                        break;
                    }
                    text.push_back(static_cast<char>(c));
                }
            }
            const auto timeout = armr_profile_parse_timeout_v1({text.data(), text.size()});
            if (!timeout) {
                std::fputs("invalid native render timeout\n", stderr);
                return 2;
            }
            native_render_timeout = timeout;
            std::printf("ISOMR_CTR_RENDER_TIMEOUT config=%llu\n",
                        static_cast<unsigned long long>(timeout));
        } else if (option.starts_with(kInstructionBudgetPrefix)) {
            std::uint64_t budget = 0;
            try {
                budget = std::stoull(std::wstring(
                    option.substr(kInstructionBudgetPrefix.size())));
            } catch (const std::exception&) {
                budget = 0;
            }
            if (budget == 0) {
                std::fputs("invalid native instruction budget\n", stderr);
                return 2;
            }
            config.instruction_budget = budget;
            std::printf("ISOMR_CTR_INSTRUCTION_BUDGET config=%llu\n",
                        static_cast<unsigned long long>(budget));
        } else if (option.starts_with(kBreakpointPrefix)) {
            if (!ParseAddressArgument(
                    option.substr(kBreakpointPrefix.size()),
                    &config.memory_capture.breakpoint_address)) {
                std::fputs("invalid breakpoint option\n", stderr);
                return 2;
            }
            std::printf(
                "ISOMR_CTR_BREAKPOINT config=address0x%llx\n",
                static_cast<unsigned long long>(
                    config.memory_capture.breakpoint_address));
        } else if (option == L"sync-trace") {
            isomr::host::SetEnv("ISOMR_SYNC_TRACE", "1");
            std::puts("ISOMR_CTR_SYNC_TRACE config=enabled");
        } else if (option == L"lane-probe") {
            isomr::host::SetEnv("ISOMR_LANE_PROBE", "1");
            std::puts("ISOMR_CTR_LANE_PROBE config=enabled");
        } else {
            std::fputs("unrecognized option\n", stderr);
            return 2;
        }
    }
    // Host-side zlib inflate for the PvZ payload: the guest's statically
    // linked inflate runs under Dynarmic at ~1/100 host speed, which is the
    // dominant main.rsb load cost. Redirect its entry to a worker-safe SVC
    // stub handled by the resumable host decoder. Default on; set
    // ARMR_HOST_INFLATE=0 to keep guest inflate for A/B comparison.
    // The engine driver comes from the profile; the legacy positional launch
    // falls back to matching the root library filename for "libpvz".
    const bool game_pvz1_early =
        has_game_profile
            ? (game_profile.driver == isomr::GameDriver::kPvz)
            : (std::wstring(argv[1]).find(L"libpvz") != std::wstring::npos);
    const bool host_inflate_enabled =
        has_game_profile ? game_profile.host_inflate : game_pvz1_early;
    if (host_inflate_enabled) {
        const std::string flag = isomr::host::Env("ARMR_HOST_INFLATE");
        const bool enabled = flag.empty() || flag.front() != '0';
        if (enabled) {
            std::string inflate_error;
            if (!isomr::ConfigurePvzInflateHost(&config, &inflate_error)) {
                std::fprintf(stderr, "ISOMR_HOST_INFLATE config-fail %s\n",
                             inflate_error.c_str());
            } else {
                std::puts("ISOMR_HOST_INFLATE config=on");
            }
        } else {
            std::puts("ISOMR_HOST_INFLATE config=off");
        }
    }
    // The ARMR game window is the native shell that hosts the guest surface.
    // It is created before runtime.Load because gles_.Initialize (inside the
    // load) needs the host window to parent the display child under. The
    // guest logical surface stays fixed; the shell scales the presented
    // image and isolates chrome clicks from guest input. ARMR_GAME_WINDOW=0
    // keeps the legacy standalone window.
#ifdef _WIN32
    isomr::GameWindow game_window;
    bool game_window_active = false;
    if (has_game_profile &&
        isomr::GameWindow::IsEnabledByEnvironment()) {
        std::int32_t logical_w = 1280, logical_h = 720;
        isomr::NativeGles::ProcessLogicalSurfaceSize(&logical_w, &logical_h);
        const std::wstring title = isomr::host::PathFromUtf8(game_profile.display_name);
        std::string window_error;
        if (game_window.Create(title, logical_w, logical_h, &window_error)) {
            isomr::NativeGles::SetProcessHostWindow(game_window.hwnd());
            isomr::GameWindowCaps caps;
            caps.fullscreen = true;
            // Audio + remapping controls only appear behind a real host
            // capability; the OpenSL timed-discard shim produces no audio
            // sink, so those stay hidden (spec: no dead chrome).
            caps.audio = false;
            caps.input_mapping = false;
            game_window.SetCaps(caps);
            game_window_active = true;
            std::fprintf(stderr,
                         "ISOMR_GAME_WINDOW state=created title=%s\n",
                         game_profile.display_name.c_str());
        } else {
            std::fprintf(stderr,
                         "ISOMR_GAME_WINDOW state=create-fail error=%s\n",
                         window_error.c_str());
        }
    }
#endif  // The game-window shell is Windows-only; Linux uses the plain
        // game window that NativeGles opens.
    isomr::Aarch64ProfileRuntime runtime(std::move(config));

    std::string error;
    if (!runtime.Load(argv[1], &error)) {
        ReportFailure("load", error);
        return 3;
    }
    armr_startup_mark_v1(ARMR_STARTUP_MODULES_LOADED);
    std::printf(
        "ISOMR_CTR_ENTRY stage=load result=pass modules=%zu imports=%zu initializers=%zu\n",
        runtime.module_count(), runtime.import_count(),
        runtime.initializer_count());
#ifdef _WIN32
    if (game_window_active) {
        // The display child now exists under the shell; hand it to the
        // shell so aspect-fit layout can position it.
        game_window.AttachSurface(runtime.bionic()->gles().window_handle());
        std::fprintf(stderr,
                     "ISOMR_GAME_WINDOW state=attached surface=%p\n",
                     static_cast<void*>(
                         runtime.bionic()->gles().window_handle()));
    }
#endif
    {
        // Per-game compat policy: data-root/compat-overrides.txt turns
        // unsupported JNI methods into configured results without a
        // rebuild. Absence keeps the fail-closed behavior.
        const std::string narrow_data = isomr::host::PathToUtf8(argv[3]);
        // Live activity stream for the ArmrCallView debugger window:
        // one short ISOMR_EV line per guest JNI call, file open/stat,
        // network socket touch, and texture upload. Opt-in via
        // ISOMR_EVENT_STREAM=1 — the per-call fprintf dominates the frame
        // budget on an instrumented run.
        if (isomr::host::Env("ISOMR_EVENT_STREAM").starts_with('1'))
            runtime.bionic()->imports().EnableEventStream();
        // Three layers, first match wins: an optional user-local
        // data-root/compat-overrides.txt, the tracked per-game defaults in
        // games/<id>.compat, then the shared games/lib/*.compat answers.
        std::string compat_error;
        std::size_t loaded =
            runtime.bionic()->jni().LoadCompatOverrides(
                narrow_data + "/compat-overrides.txt", &compat_error);
        if (compat_error.empty() && !game_compat_path.empty()) {
            loaded = runtime.bionic()->jni().LoadCompatOverrides(
                isomr::host::PathToUtf8(game_compat_path), &compat_error);
        }
        if (compat_error.empty() && !shared_compat_path.empty()) {
            loaded = runtime.bionic()->jni().LoadCompatOverrides(
                isomr::host::PathToUtf8(shared_compat_path), &compat_error, /*offline_only=*/true);
        }
        if (!compat_error.empty()) {
            std::fprintf(stderr, "ISOMR_COMPAT_OVERRIDES error=%s\n",
                         compat_error.c_str());
            return 2;
        }
        std::printf("ISOMR_COMPAT_OVERRIDES loaded=%zu\n", loaded);
        }
    isomr::GameScript game_script;
    if (!resolved_script.empty()) {
        const std::string script_path_narrow = isomr::host::PathToUtf8(resolved_script);
        std::string script_load_error;
        if (!game_script.Load(resolved_script, &script_load_error)) {
            ReportFailure("game-script", script_load_error);
            return 8;
        }
        game_script.BindRuntime(&runtime);
        std::fprintf(stderr,
                     "ISOMR_CTR_ENTRY stage=game-script result=pass "
                     "path=%s\n",
                     script_path_narrow.c_str());
        runtime.bionic()->jni().set_scripted_jni_handler(
            [&game_script](isomr::ScriptedJniContext& ctx) {
                return game_script.TryJniOverride(ctx);
            });
    }
    // Platform NativeActivity loads the named native entry directly. There
    // is no Java System.loadLibrary call in an admitted DEX-free manifest.
    const bool direct_activity = has_game_profile &&
        game_profile.driver == isomr::GameDriver::kNativeActivity;
    std::string jni_on_load_error;
    if (!direct_activity && !runtime.CallDependencyJniOnLoads(&jni_on_load_error)) {
        ReportFailure("dependency-jni-on-load", jni_on_load_error);
        return 7;
    }
    if (game_script.loaded()) {
        if (game_script.HasHook("pre_initializers") &&
            !game_script.CallHook("pre_initializers", &error)) {
            ReportFailure("pre-initializers", error);
            return 8;
        }
    }
    if (!runtime.RunInitializers(&error)) {
        ReportFailure("initializers", error);
        return 4;
    }
    armr_startup_mark_v1(ARMR_STARTUP_INITIALIZERS_DONE);
    std::puts("ISOMR_CTR_ENTRY stage=initializers result=pass");

    if (direct_activity) {
        if (!isomr::activity_host::Run(&runtime,game_profile,native_render_timeout,&error)) {
            ReportFailure("native-activity",error);
            // Failed native Activity ownership is terminal in this isolated
            // game child. Do not run guest finalizers or release guest heap
            // under a worker that did not actually exit. OS cleanup is not
            // reported as a successful orderly Activity shutdown.
            isomr::activity_host::CancelActivityProcess(*runtime.bionic());
            std::fflush(nullptr);
            std::_Exit(8);
        }
        // Guest code is no longer callable after a real process exit.
        const auto mode=runtime.bionic()->threads().process_exit_requested()
            ? isomr::Aarch64ProfileShutdownMode::kGuestProcessExit
            : isomr::Aarch64ProfileShutdownMode::kRunGuestFinalizers;
        if (!runtime.Shutdown(&error,mode)) {
            ReportFailure("native-activity-shutdown",error);
            return 10;
        }
        std::puts("ARMR_NATIVE_ACTIVITY_SHUTDOWN=pass");
        return 0;
    }

    std::uint64_t version = 0;
    if (!runtime.CallJniOnLoad(&version, &error)) {
        ReportFailure("libmain-jni-on-load", error);
        return 5;
    }
    std::printf(
        "ISOMR_CTR_ENTRY stage=libmain-jni-on-load result=pass version=0x%08llx registered=%zu\n",
        static_cast<unsigned long long>(version),
        runtime.bionic()->jni().registered_native_count());
    for (const auto& method :
         runtime.bionic()->jni().AllRegisteredNatives()) {
        std::printf("ISOMR_CTR_NATIVE class=%s name=%s signature=%s\n",
                    method.class_type.c_str(), method.name.c_str(),
                    method.signature.c_str());
    }

    // Scripted games take over here: the script's main() owns lifecycle,
    // breakpoints, the frame loop, and input. It normally never returns
    // (the watchdog exits the process); a returning main gets the generic
    // shutdown path.
    if (game_script.loaded()) {
        // Hand the configured frame budget to the script's main().
        isomr::host::SetEnv("ARMR_RENDER_TIMEOUT",
                            std::to_string(native_render_timeout).c_str());
        std::string script_error;
        const bool main_ok = game_script.CallHook("main", &script_error);
        // A close on the ARMR game window is a user quit. The running game's
        // guest worker threads sit blocked in emulated syscalls and can never
        // be joined cooperatively, so the orderly BionicThreads teardown
        // would hang forever. Terminate the process and let the OS reap every
        // thread, handle, and the surface/shell window — the correct
        // close=quit path for a real game window.
#ifdef _WIN32
        if (game_window_active &&
            runtime.bionic()->gles().window_close_requested()) {
            std::fflush(nullptr);
            // Persist host UI prefs + placement before the hard exit; the
            // GameWindow destructor never runs under TerminateProcess.
            game_window.Shutdown();
            TerminateProcess(GetCurrentProcess(), main_ok ? 0u : 8u);
        }
#endif
        game_script.RequestStop();
        game_script.JoinThreads();
        if (!main_ok) {
            ReportFailure("script-main", script_error);
            return 8;
        }
        std::string shutdown_error;
        if (!runtime.Shutdown(&shutdown_error)) {
            ReportFailure("script-shutdown", shutdown_error);
            return 10;
        }
        std::puts("ARMR_SCRIPT_SHUTDOWN=pass");
        return 0;
    }

    isomr::CtrEntryResult result;
    if (!isomr::CtrEntryBridge::LoadUnity(&runtime, "/app", &result,
                                          &error)) {
        ReportFailure("native-loader-load", error);
        return 6;
    }
    const bool has_native_render =
        runtime.bionic()->jni().FindRegisteredNative(
            "com/unity3d/player/UnityPlayer", "nativeRender", "()Z")
            .has_value();
    std::printf(
        "ISOMR_CTR_ENTRY stage=native-loader-load result=pass loaded=%u modules=%zu registered=%zu native-render=%u\n",
        result.unity_loaded ? 1U : 0U, result.module_count,
        result.registered_native_count, has_native_render ? 1U : 0U);
    for (const auto& method :
         runtime.bionic()->jni().RegisteredNativesForClass(
             "com/unity3d/player/UnityPlayer")) {
        std::printf(
            "ISOMR_CTR_NATIVE class=%s name=%s signature=%s\n",
            method.class_type.c_str(), method.name.c_str(),
            method.signature.c_str());
    }
    if (!has_native_render) {
        ReportFailure("unity-registration",
                      "UnityPlayer.nativeRender()Z is unavailable");
        return 7;
    }

    bool rendered = false;
    bool render_call = false;
    std::mutex render_mutex;
    std::condition_variable render_condition;
    bool render_finished = false;
    std::string dispatcher_error;
    std::string render_error;
    // Unity presents through the host window; ANGLE blocks on vsync for
    // hidden windows, so surface it (owner thread) before rendering.
    std::string show_error;
    if (!runtime.bionic()->gles().Show(&show_error)) {
        ReportFailure("window-show", show_error);
        return 8;
    }
    std::printf("ISOMR_CTR_ENTRY stage=window-show result=pass\n");
    std::thread render_thread([&] {
        std::string attach_error;
        const bool attached =
            runtime.bionic()->AttachCurrentThread(&attach_error);
        if (!attached) {
            render_error = "CTR render thread attach failed: " +
                           attach_error;
        } else {
            using Clock = std::chrono::steady_clock;
            auto slot = Clock::now();
            render_call = isomr::CtrEntryBridge::RenderUnityOnce(
                &runtime, &rendered, &render_error);
            if (render_call) {
                // Unity's lifecycle expects nativeRender to be driven once
                // per frame. Render frames until the process ends; UI tasks
                // are dispatched by the launcher thread between frames.
                std::size_t frames = 1;
                while (render_call) {
                    // A render/present that already took a tick (including
                    // driver vsync) should not pay an additional fixed sleep.
                    using Ns = std::chrono::nanoseconds;
                    constexpr std::uint64_t period = 16'000'000;
                    const auto now = Clock::now();
                    const auto elapsed = std::chrono::duration_cast<Ns>(now - slot).count();
                    const auto delay = armr_frame_delay(period, elapsed > 0 ? elapsed : 0);
                    slot = now + Ns(delay);
                    if (delay != 0) std::this_thread::sleep_until(slot);
                    render_call = isomr::CtrEntryBridge::RenderUnityFrame(
                        &runtime, &rendered, &render_error);
                    if (render_call) ++frames;
                    if (frames % 120 == 0)
                        std::fprintf(stdout,
                            "ISOMR_CTR_FRAMES count=%zu\n", frames);
                }
                std::fprintf(stdout, "ISOMR_CTR_FRAMES total=%zu\n", frames);
            }
        }
        if (attached) {
            std::string detach_error;
            if (!runtime.bionic()->DetachCurrentThread(&detach_error)) {
                if (render_error.empty())
                    render_error = "CTR render thread detach failed: " +
                                   detach_error;
                render_call = false;
            }
        }
        const std::lock_guard lock(render_mutex);
        render_finished = true;
        render_condition.notify_all();
    });

    std::thread watchdog([&] {
        std::unique_lock lock(render_mutex);
        if (render_condition.wait_for(
                lock, std::chrono::seconds(native_render_timeout),
                [&] { return render_finished; }))
            return;
        lock.unlock();
        std::fprintf(
            stderr,
            "ISOMR_CTR_WATCHDOG stage=native-render result=fail "
            "pending-ui=%zu pcs=%s\n",
            runtime.bionic()->jni().pending_ui_task_count(),
            runtime.DescribeWorkerGuestPcs().c_str());
        std::fprintf(
            stderr,
            "ISOMR_CTR_WATCHDOG_THREADS threads=%s imports=%s\n",
            runtime.bionic()->threads().DescribeThreads().c_str(),
            runtime.bionic()
                ->imports()
                .RecentDispatchJournal(32)
                .c_str());
        ReportFailure(
            "native-render-watchdog",
            "nativeRender did not complete within the configured timeout");
        std::fflush(nullptr);
        std::_Exit(8);
    });
    while (true) {
        {
            const std::lock_guard lock(render_mutex);
            if (render_finished) break;
        }
        for (const std::uint64_t native_handle :
             runtime.bionic()->jni().TakeReadyPendingUiTaskHandles()) {
            std::string callback_error;
            if (!isomr::CtrEntryBridge::InvokeRunnable(
                    &runtime, native_handle, &callback_error)) {
                if (dispatcher_error.empty()) {
                    dispatcher_error =
                        "CTR UI Runnable dispatch failed: " +
                        callback_error;
                }
                std::fprintf(
                    stderr,
                    "ISOMR_CTR_UI_TASK result=fail handle=0x%llx error=%s\n",
                    static_cast<unsigned long long>(native_handle),
                    callback_error.c_str());
                std::fprintf(
                    stderr,
                    "ISOMR_CTR_UI_TRACE handle=0x%llx jni-notes=%s recent=%s\n",
                    static_cast<unsigned long long>(native_handle),
                    runtime.bionic()
                        ->imports()
                        .RecentJniSemanticNotesForCurrentThread(32)
                        .c_str(),
                    runtime.bionic()
                        ->imports()
                        .RecentDispatchedNamesForCurrentThread(64)
                        .c_str());
            } else {
                std::printf(
                    "ISOMR_CTR_UI_TASK result=pass handle=0x%llx\n",
                    static_cast<unsigned long long>(native_handle));
            }
        }
        std::unique_lock lock(render_mutex);
        render_condition.wait_for(lock, std::chrono::milliseconds(2),
                                  [&] { return render_finished; });
    }
    render_thread.join();
    watchdog.join();
    {
        if (!dispatcher_error.empty()) {
            ReportFailure("ui-dispatch", dispatcher_error);
            return 8;
        }
    }
    if (!render_call) {
        ReportFailure("native-render", render_error);
        return 8;
    }
    std::printf(
        "ISOMR_CTR_ENTRY stage=native-render result=pass continue=%u\n",
        rendered ? 1U : 0U);

    if (!isomr::CtrEntryBridge::UnloadUnity(&runtime, &error)) {
        ReportFailure("native-loader-unload", error);
        return 9;
    }
    std::puts("ISOMR_CTR_ENTRY stage=native-loader-unload result=pass");
    if (!runtime.Shutdown(&error)) {
        ReportFailure("shutdown", error);
        return 10;
    }
    std::puts("ISOMR_NATIVE_CTR_ENTRY=pass");
    return 0;
}

#ifdef _WIN32
int wmain(int argc, wchar_t** argv) { return ProbeMain(argc, argv); }
#else
int main(int argc, char** argv) {
    std::vector<std::wstring> wide_arguments;
    wide_arguments.reserve(static_cast<std::size_t>(argc));
    for (int index = 0; index < argc; ++index)
        wide_arguments.push_back(isomr::host::PathFromUtf8(argv[index]));
    std::vector<wchar_t*> wide_argv;
    for (std::wstring& argument : wide_arguments)
        wide_argv.push_back(argument.data());
    wide_argv.push_back(nullptr);
    return ProbeMain(argc, wide_argv.data());
}
#endif
