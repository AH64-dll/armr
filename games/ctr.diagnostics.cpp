#include "aarch64_profile_runtime.h"

#include "aarch64_guest_session.h"
#include "bionic_runtime.h"
#include "elf64_modules.h"

#include "host_platform.h"

#include <algorithm>
#include <array>
#include <chrono>
#include <cstdio>
#include <limits>
#include <memory>
#include <sstream>
#include <set>
#include <utility>
#include <atomic>

namespace isomr {


// Optional diagnostic breakpoints for this game build. Only the session
// owner installs hooks. A module can arrive later via dlopen, so retry
// each missing set independently on the next guest entry.
void Aarch64ProfileRuntime::InstallDiagnostics(Aarch64GuestSession* session) const {
    if (!session) return;
    static const bool raise_probe = host::Env("ISOMR_RAISE_PROBE").starts_with("1");
    const auto install_raise_probe =
        [this, session]() -> bool {
        // The exported il2cpp_raise_exception is only the public API;
        // managed `throw` sites call the internal raise helper at
        // libil2cpp+0x2674e88 (140 callers in this build), ThrowHelper
        // /icall raises reach vm::Exception::Raise at +0x26758b8, and
        // everything funnels into __cxa_throw. The PLT binds
        // __cxa_throw to the first exporting module in load order (not
        // necessarily libil2cpp's local copy), so read the live GOT.
        const Elf64Image* il2cpp =
            modules_->FindModuleByBasename("libil2cpp.so");
        if (il2cpp == nullptr) return false;
        const std::optional<std::uint64_t> cxa_throw =
            modules_->FindExport("__cxa_throw");
        // The GOT slot for libil2cpp's __cxa_throw JUMP_SLOT is at
        // base+0x5c22a98; its live value is the actually-bound target
        // (may be another module's copy).
        std::uint64_t cxa_bound = 0;
        runtime_->address_space().Read(il2cpp->guest_base() + 0x5c22a98,
                                       &cxa_bound, 8);
        static bool reported = false;
        if (!reported) {
            reported = true;
            std::fprintf(
                stderr,
                "ISOMR_RAISE_SETUP cxa_export=%llx cxa_got=%llx\n",
                static_cast<unsigned long long>(
                    cxa_throw ? *cxa_throw : 0),
                static_cast<unsigned long long>(cxa_bound));
            for (const Elf64LoadedModule& loaded :
                 modules_->LoadedModulesRootFirst()) {
                if (loaded.image == nullptr) continue;
                std::fprintf(
                    stderr, "ISOMR_MODULE %s base=%llx size=%llx\n",
                    loaded.name.c_str(),
                    static_cast<unsigned long long>(
                        loaded.image->guest_base()),
                    static_cast<unsigned long long>(
                        loaded.image->mapped_size()));
            }
            std::fflush(stderr);
        }
        for (std::uint64_t raise_off :
             {0x2674e88ULL, 0x26758b8ULL, 0x26f72b0ULL}) {
            std::uint64_t raise_address = 0;
            if (raise_off == 0x26f72b0ULL) {
                raise_address =
                    cxa_bound != 0
                        ? cxa_bound
                        : (cxa_throw ? *cxa_throw : 0);
            } else {
                raise_address = il2cpp->guest_base() + raise_off;
            }
            if (raise_address == 0) continue;
            {
                std::string breakpoint_error;
                session->AddOwnerThreadExecutionBreakpoint(
                    raise_address,
                    [this, raise_off](Aarch64PausedExecutionState* state,
                                std::string*) {
                        // Every managed throw funnels through raise
                        // thunks. At 0x2674e88 the thunk saved the real
                        // caller LR at *(sp); at 0x26758b8 the caller is
                        // in x30 directly (no save yet). Dedupe on the
                        // callsite so repeated first-chance raises cannot
                        // consume the log budget.
                        static std::set<std::uint64_t> seen_sites;
                        std::uint64_t caller = state->registers[30];
                        if (raise_off == 0x2674e88ULL)
                            runtime_->address_space().Read(
                                state->stack_pointer, &caller, 8);
                        // x0 is the exception object on the managed
                        // raise paths; at __cxa_throw it is an
                        // Il2CppExceptionWrapper whose first field is
                        // the Il2CppException*.
                        std::uint64_t exception = state->registers[0];
                        if (raise_off == 0x26f72b0ULL) {
                            std::uint64_t inner = 0;
                            if (runtime_->address_space().Read(
                                    exception, &inner, 8) && inner != 0)
                                exception = inner;
                        }
                        // Dedupe per (callsite, exception type, entry):
                        // __cxa_throw's caller is always Raise, so the
                        // klass keeps distinct exception types visible.
                        std::uint64_t key_klass = 0;
                        runtime_->address_space().Read(
                            exception, &key_klass, 8);
                        const bool deduped =
                            !seen_sites
                                 .insert(caller ^ (key_klass << 1) ^
                                         raise_off)
                                 .second ||
                            seen_sites.size() > 24;
                        if (!deduped) {
                        const auto describe =
                            [this](std::uint64_t address) -> std::string {
                            if (modules_ != nullptr) {
                                for (const Elf64LoadedModule& loaded :
                                     modules_
                                         ->LoadedModulesRootFirst()) {
                                    if (loaded.image == nullptr)
                                        continue;
                                    const std::uint64_t base =
                                        loaded.image->guest_base();
                                    if (address >= base &&
                                        address - base <
                                            loaded.image
                                                ->mapped_size()) {
                                        char buf[96];
                                        std::snprintf(
                                            buf, sizeof(buf),
                                            "%s+0x%llx",
                                            loaded.name.c_str(),
                                            static_cast<unsigned long long>(
                                                address - base));
                                        return buf;
                                    }
                                }
                            }
                            char raw[24];
                            std::snprintf(raw, sizeof(raw), "0x%llx",
                                          static_cast<unsigned long long>(
                                              address));
                            return raw;
                        };
                        // Resolve the exception's managed class name:
                        // x0 -> Il2CppException -> klass -> name char*.
                        std::string class_name;
                        std::uint64_t klass = 0;
                        if (runtime_->address_space().Read(
                                exception, &klass, 8) &&
                            klass != 0) {
                            for (std::uint64_t off = 0x08; off <= 0x58;
                                 off += 8) {
                                std::uint64_t name_ptr = 0;
                                if (!runtime_->address_space().Read(
                                        klass + off, &name_ptr, 8) ||
                                    name_ptr < 0x4000000000ULL ||
                                    name_ptr > 0x7fffffffffffULL)
                                    continue;
                                char name[96]{};
                                if (runtime_->address_space().Read(
                                        name_ptr, name, sizeof(name) - 1)) {
                                    bool printable = true;
                                    std::size_t len = 0;
                                    for (; len < sizeof(name) - 1 &&
                                           name[len] != '\0'; ++len)
                                        if (name[len] < 0x20 ||
                                            name[len] > 0x7e)
                                            printable = false;
                                    if (printable && len > 3) {
                                        class_name += "|";
                                        class_name += name;
                                    }
                                }
                            }
                        }
                        // Il2CppException fields begin at +0x10; dump
                        // any Il2CppString fields (_message, _paramName)
                        // as UTF-16LE for the managed throw context.
                        const auto read_guest_string =
                            [this](std::uint64_t str_obj) -> std::string {
                            std::uint32_t len = 0;
                            if (str_obj < 0x4000000000ULL ||
                                str_obj > 0x7fffffffffffULL ||
                                !runtime_->address_space().Read(
                                    str_obj + 0x10, &len, 4) ||
                                len == 0 || len > 512)
                                return {};
                            std::wstring wide(
                                len > 128 ? 128 : len, L'\0');
                            if (!runtime_->address_space().Read(
                                    str_obj + 0x14, wide.data(),
                                    wide.size() * 2))
                                return {};
                            std::string out;
                            for (wchar_t ch : wide)
                                out += (ch >= 0x20 && ch < 0x7f)
                                           ? static_cast<char>(ch)
                                           : '?';
                            return out;
                        };
                        std::string fields;
                        for (std::uint64_t off = 0x10; off <= 0x40;
                             off += 8) {
                            std::uint64_t field = 0;
                            if (!runtime_->address_space().Read(
                                    exception + off, &field, 8))
                                break;
                            const std::string text =
                                read_guest_string(field);
                            if (!text.empty()) {
                                fields += " [+" +
                                          std::to_string(off) +
                                          "]=\"" + text + "\"";
                            }
                        }
                        std::string line;
                        char part[220];
                        std::snprintf(
                            part, sizeof(part),
                            "ISOMR_RAISE@%llx x0=%llx class=%s site=%s "
                            "sp=%llx fields=%s",
                            static_cast<unsigned long long>(raise_off),
                            static_cast<unsigned long long>(exception),
                            class_name.c_str(),
                            describe(caller).c_str(),
                            static_cast<unsigned long long>(
                                state->stack_pointer),
                            fields.c_str());
                        line += part;
                        // il2cpp codegen does not keep a standard x29
                        // chain at the raise entry; scan the live stack
                        // for module-range words (return addresses)
                        // instead.
                        std::array<std::uint64_t, 256> window{};
                        const std::uint64_t sp = state->stack_pointer;
                        std::size_t got = 0;
                        if (runtime_->address_space().Read(
                                sp, window.data(), sizeof(window))) {
                            for (std::uint64_t word : window) {
                                if (got >= 16) break;
                                if (word < 0x4100000000ULL ||
                                    word > 0x4300000000ULL ||
                                    (word & 3U) != 0)
                                    continue;
                                line += " <" + describe(word) + ">";
                                ++got;
                            }
                        }
                        std::fprintf(stderr, "%s\n", line.c_str());
                        std::fflush(stderr);
                        }
                        // The breakpoint substitutes the trapped
                        // instruction at compile time: resuming at the
                        // same PC would re-trap forever, so emulate the
                        // displaced prologue instruction and continue
                        // at the next one. This must run even for
                        // deduped hits or the session deadlocks.
                        const std::uint64_t trapped_pc =
                            state->program_counter;
                        state->program_counter = trapped_pc + 4;
                        if (raise_off == 0x2674e88ULL) {
                            // stp x30, x19, [sp, #-0x10]!
                            state->stack_pointer -= 0x10;
                            const std::uint64_t saved_lr =
                                state->registers[30];
                            const std::uint64_t saved_x19 =
                                state->registers[19];
                            runtime_->address_space().Write(
                                state->stack_pointer, &saved_lr, 8);
                            runtime_->address_space().Write(
                                state->stack_pointer + 8, &saved_x19, 8);
                        } else if (raise_off == 0x26758b8ULL) {
                            // sub sp, sp, #0x60
                            state->stack_pointer -= 0x60;
                        }
                        // 0x26f72b0 (paciasp) executes as a no-op.
                        return true;
                    },
                    &breakpoint_error);
                }
            }
        // Catalog-decode diagnostic: ReadObjectFromByteArray's UTF-16
        // record read at libil2cpp+0x5292680 is `blr x9` calling
        // Encoding.GetString(bytes,index,count). Capture the failing
        // call's array, index, count and the raw bytes feeding it.
        const std::uint64_t gs_site = il2cpp->guest_base() + 0x5292680ULL;
        {
            std::string breakpoint_error;
            session->AddOwnerThreadExecutionBreakpoint(
                gs_site,
                [this](Aarch64PausedExecutionState* state,
                       std::string*) {
                    const std::uint64_t bytes = state->registers[1];
                    const std::uint32_t index =
                        static_cast<std::uint32_t>(state->registers[2]);
                    const std::uint32_t count =
                        static_cast<std::uint32_t>(state->registers[3]);
                    std::uint32_t arr_len = 0;
                    runtime_->address_space().Read(
                        bytes + 0x18, &arr_len, 4);
                    const bool failing =
                        arr_len < index ||
                        static_cast<std::uint64_t>(arr_len - index) <
                            count;
                    if (failing) {
                        std::array<std::uint8_t, 64> dump{};
                        std::size_t got = 0;
                        if (bytes != 0 &&
                            runtime_->address_space().Read(
                                bytes + 0x20, dump.data(),
                                dump.size())) {
                            got = dump.size();
                        }
                        std::string hex;
                        for (std::size_t i = 0; i < got; ++i) {
                            char b[4];
                            std::snprintf(b, sizeof(b), "%02x", dump[i]);
                            hex += b;
                        }
                        // Bytes just before the failing index hold the
                        // int32 length prefix this record was built
                        // from.
                        std::array<std::uint8_t, 16> ctx{};
                        std::size_t ctx_got = 0;
                        if (bytes != 0 && index >= 8 &&
                            runtime_->address_space().Read(
                                bytes + 0x20 + index - 8, ctx.data(),
                                ctx.size())) {
                            ctx_got = ctx.size();
                        }
                        std::string ctxhex;
                        for (std::size_t i = 0; i < ctx_got; ++i) {
                            char b[4];
                            std::snprintf(b, sizeof(b), "%02x", ctx[i]);
                            ctxhex += b;
                        }
                        std::fprintf(
                            stderr,
                            "ISOMR_GETSTRING_FAIL bytes=%llx "
                            "arr_len=%u index=%u count=%u head=%s "
                            "ctx[-8]=%s\n",
                            static_cast<unsigned long long>(bytes),
                            arr_len, index, count, hex.c_str(),
                            ctxhex.c_str());
                        std::fflush(stderr);
                    }
                    // Emulate `blr x9`: link to pc+4, branch to x9.
                    state->registers[30] = state->program_counter + 4;
                    state->program_counter = state->registers[9];
                    return true;
                },
                &breakpoint_error);
        }
        return true;
    };
    // JobQueue lane diagnostic: ISOMR_LANE_PROBE=1 installs an
    // owner-thread execution breakpoint on the job-lane enqueue retry
    // branch at libunity+0x5babf4. The first few hits dump the lane's
    // ring counters, its neighbor lane's wake word, and the stack so a
    // producer-side full-ring spin can be attributed; the breakpoint
    // then removes itself. Default off.
    static const bool lane_probe = host::Env("ISOMR_LANE_PROBE").starts_with("1");
    const auto install_lane_probe =
        [this, session]() -> bool {
        const Elf64Image* unity =
            modules_->FindModuleByBasename("libunity.so");
        if (unity == nullptr) return false;
        const std::uint64_t base = unity->guest_base();
        const std::uint64_t site = base + 0x5babf4ULL;
        const auto describe =
            [this](std::uint64_t address) -> std::string {
            if (modules_ != nullptr) {
                for (const Elf64LoadedModule& loaded :
                     modules_->LoadedModulesRootFirst()) {
                    if (loaded.image == nullptr) continue;
                    const std::uint64_t mbase =
                        loaded.image->guest_base();
                    if (address >= mbase &&
                        address - mbase <
                            loaded.image->mapped_size()) {
                        char buf[96];
                        std::snprintf(
                            buf, sizeof(buf), "%s+0x%llx",
                            loaded.name.c_str(),
                            static_cast<unsigned long long>(
                                address - mbase));
                        return buf;
                    }
                }
            }
            char raw[24];
            std::snprintf(raw, sizeof(raw), "0x%llx",
                          static_cast<unsigned long long>(address));
            return raw;
        };
        std::string breakpoint_error;
        if (!session->AddOwnerThreadExecutionBreakpoint(
                site,
                [this, base, site, session,
                 describe](Aarch64PausedExecutionState* state,
                           std::string*) {
                // Transient ring-full hits happen on several lanes;
                // the stall signature is consecutive hits on one lane.
                static std::size_t hits = 0, streak = 0;
                static std::uint64_t last_lane = 0;
                static bool retired = false;
                if (retired) {
                    // Removal takes call_mutex_, which CallEntry holds
                    // while this callback runs — self-deadlock. Keep the
                    // trap armed but emulate the branch and return.
                    state->program_counter = base + 0x5babe0ULL;
                    return true;
                }
                ++hits;
                // Inside the retry loop x20 is lane+0x80 (the ring head
                // pointer) and x19 the packed handle being pushed.
                const std::uint64_t ring = state->registers[20];
                const std::uint64_t lane =
                    ring >= 0x80 ? ring - 0x80 : 0;
                streak = (lane == last_lane) ? streak + 1 : 0;
                last_lane = lane;
                auto& as = runtime_->address_space();
                const auto r64 = [&as](std::uint64_t a) {
                    std::uint64_t v = 0;
                    as.Read(a, &v, 8);
                    return v;
                };
                const auto r32 = [&as](std::uint64_t a) {
                    std::uint32_t v = 0;
                    as.Read(a, &v, 4);
                    return v;
                };
                std::string line;
                char part[160];
                const std::uint64_t head =
                    lane ? r64(lane + 0x80) : 0;
                std::snprintf(
                    part, sizeof(part),
                    "ISOMR_LANE hit=%zu lane=0x%llx handle=0x%llx "
                    "x2=0x%llx word=0x%x head=0x%llx tail40=0x%llx "
                    "tail48=0x%llx tag=0x%x flag=0x%x nword=0x%x "
                    "pword=0x%x lr=%s",
                    hits, static_cast<unsigned long long>(lane),
                    static_cast<unsigned long long>(
                        state->registers[19]),
                    static_cast<unsigned long long>(
                        state->registers[2]),
                    lane ? r32(lane) : 0,
                    static_cast<unsigned long long>(head),
                    lane ? r64(lane + 0xc0) : 0ULL,
                    lane ? r64(lane + 0xc8) : 0ULL,
                    lane ? (r32(lane + 0x814c) & 0xffff) : 0,
                    lane ? ((r32(lane + 0x814c) >> 16) & 0xff) : 0,
                    lane ? r32(lane + 0x8180) : 0,
                    lane ? r32(lane - 0x8180) : 0,
                    describe(state->registers[30]).c_str());
                line += part;
                // Oldest ring slots: repeated handles would mean the
                // backlog is duplicated work, not distinct groups.
                if (lane) {
                    line += " ring=[";
                    for (int slot = 0; slot < 4; ++slot) {
                        std::snprintf(
                            part, sizeof(part), "%s0x%llx",
                            slot ? " " : "",
                            static_cast<unsigned long long>(r64(
                                lane + 0x100 +
                                ((head + slot) & 0xfffULL) * 8)));
                        line += part;
                    }
                    line += "]";
                }
                // A JobQueue context keeps its lane-array base in field
                // 0; for lane[0] that base equals the lane itself, so a
                // stack word pointing at memory whose first field is the
                // lane is a context candidate. Its +0x48 word counts
                // active drainers and +0x34 the lane count.
                std::array<std::uint64_t, 256> window{};
                if (as.Read(state->stack_pointer, window.data(),
                            sizeof(window))) {
                    int scanned = 0;
                    bool ctx_found = false;
                    for (std::uint64_t word : window) {
                        if (word == lane) {
                            std::snprintf(part, sizeof(part),
                                          " ctxsp=0x%llx",
                                          static_cast<unsigned long long>(
                                              state->stack_pointer +
                                              scanned * 8));
                            line += part;
                        } else if (!ctx_found && lane &&
                                   word >= 0x4000000000ULL &&
                                   word <= 0x8000000000ULL &&
                                   (word & 7U) == 0 &&
                                   r64(word) == lane) {
                            ctx_found = true;
                            std::snprintf(
                                part, sizeof(part),
                                " ctx=0x%llx drainers=0x%x "
                                "lanes=0x%x meta=0x%llx",
                                static_cast<unsigned long long>(word),
                                r32(word + 0x48), r32(word + 0x34),
                                static_cast<unsigned long long>(
                                    r64(lane + 0x8140)));
                            line += part;
                        } else if (word >= 0x4100000000ULL &&
                                   word <= 0x4300000000ULL &&
                                   (word & 3U) == 0 &&
                                   line.size() < 1800) {
                            line += " <" + describe(word) + ">";
                        }
                        ++scanned;
                    }
                }
                // First hit also dumps the full register file: the
                // enqueue's caller regs (x21-x28) may still hold the
                // JobQueue ctx and element pointer.
                if (hits == 1) {
                    std::string regs = "ISOMR_LANE regs";
                    for (int r = 0; r <= 30; ++r) {
                        std::snprintf(part, sizeof(part), " x%d=0x%llx",
                                      r,
                                      static_cast<unsigned long long>(
                                          state->registers[r]));
                        regs += part;
                    }
                    std::fprintf(stderr, "%s\n", regs.c_str());
                }
                // Resolve the head element's live state word. The queue
                // keeps the element-array base at +8; candidate queue
                // pointers are callee-saved regs and stack words whose
                // +8 is itself a plausible heap pointer. A stale head
                // handle (state seq != handle gen, or bit59 clear)
                // wedges the ring permanently.
                if (lane && hits <= 2) {
                    const std::uint64_t head_handle =
                        r64(lane + 0x100 + (head & 0xfffULL) * 8);
                    const std::uint32_t head_gen =
                        static_cast<std::uint32_t>(head_handle >> 32);
                    const std::uint64_t head_idx =
                        head_handle & 0xffffffffULL;
                    std::string extra;
                    const auto try_queue =
                        [&](std::uint64_t q, const char* tag) {
                        if (q < 0x4000000000ULL || q > 0x8000000000ULL ||
                            (q & 7U) != 0)
                            return;
                        const std::uint64_t elem_base = r64(q + 8);
                        if (elem_base < 0x4000000000ULL ||
                            elem_base > 0x8000000000ULL)
                            return;
                        const std::uint64_t elem =
                            elem_base + head_idx * 64;
                        const std::uint64_t estate = r64(elem);
                        const std::uint32_t seq =
                            static_cast<std::uint32_t>(estate);
                        std::snprintf(
                            part, sizeof(part),
                            " %s:q=0x%llx ebase=0x%llx estate=0x%llx"
                            "(seq=0x%x queued=%u refs=%u)%s",
                            tag,
                            static_cast<unsigned long long>(q),
                            static_cast<unsigned long long>(elem_base),
                            static_cast<unsigned long long>(estate),
                            seq,
                            static_cast<unsigned>((estate >> 59) & 1),
                            static_cast<unsigned>((estate >> 32) & 0xff),
                            seq == head_gen ? " MATCH" : " STALE");
                        extra += part;
                    };
                    for (int r = 21; r <= 28; ++r)
                        try_queue(state->registers[r], "reg");
                    for (std::uint64_t word : window)
                        try_queue(word, "sp");
                    line += extra;
                }
                std::fprintf(stderr, "%s\n", line.c_str());
                std::fflush(stderr);
                // Emulate `b 0x5babe0` (the trapped loop-back branch).
                state->program_counter = base + 0x5babe0ULL;
                if (streak >= 5 || hits >= 60) retired = true;
                return true;
                },
                &breakpoint_error)) {
            std::fprintf(stderr, "ISOMR_LANE setup failed: %s\n",
                         breakpoint_error.c_str());
            std::fflush(stderr);
            return false;
        }
        // WaitForJobGroupID drain probe at libunity+0x5b9604: the waiter's
        // work-stealing tail. `tbz w0,#0,#0x5b9644` selects the per-index
        // callback loop (bit0 set) or the group-counter decrement path.
        // Each pass dumps the group state word, the batch range, the
        // current element's claimed counter, and the lane ring so a
        // livelock (repeating range / frozen counter) is distinguishable
        // from a slow serial drain. Throttled; emulates the tbz.
        if (!session->AddOwnerThreadExecutionBreakpoint(
                base + 0x5b9604ULL,
                [this, base, describe](Aarch64PausedExecutionState* state,
                                       std::string*) {
                static std::size_t hits = 0, dumps = 0;
                static std::int64_t last_start = -1, last_end = -1;
                static std::uint64_t last_gstate = 0, last_handle = 0;
                static std::size_t handle_hits = 0;
                ++hits;
                const std::uint64_t w0 =
                    state->registers[0] & 0xffffffffULL;
                state->program_counter =
                    base + ((w0 & 1) ? 0x5b9608ULL : 0x5b9644ULL);
                const std::uint64_t cur_handle = state->registers[19];
                if (cur_handle != last_handle) {
                    last_handle = cur_handle;
                    handle_hits = 0;
                }
                ++handle_hits;
                const bool dump =
                    hits <= 6 || handle_hits <= 3 ||
                    (handle_hits % 1024) == 0;
                if (!dump || dumps >= 120) return true;
                ++dumps;
                auto& as = runtime_->address_space();
                const auto r64 = [&as](std::uint64_t a) {
                    std::uint64_t v = 0;
                    as.Read(a, &v, 8);
                    return v;
                };
                const auto r32 = [&as](std::uint64_t a) {
                    std::uint32_t v = 0;
                    as.Read(a, &v, 4);
                    return v;
                };
                const std::uint64_t grp = state->registers[20];
                const std::uint64_t lane = state->registers[21];
                const std::uint64_t list = r64(grp + 0x20);
                const std::uint64_t gstate = r64(grp);
                const std::uint64_t lo = r64(state->stack_pointer + 0x8);
                const std::int64_t start =
                    static_cast<std::int32_t>(lo >> 32);
                const std::int64_t end =
                    static_cast<std::int32_t>(lo & 0xffffffffULL);
                const std::uint64_t elem = state->registers[28];
                // Resolve the lane's ring-head element state: the queue
                // ctx (x22, handed to the completion call) keeps the
                // element-array base at +8; elements stride 64. A stale
                // head handle (gen mismatch vs element seq) fails the
                // pop claim check and wedges the ring.
                const std::uint64_t head = r64(lane + 0x80);
                const std::uint64_t hhandle = r64(
                    lane + 0x100 + (head & 0xfffULL) * 8);
                const std::uint64_t ctx = state->registers[22];
                const std::uint64_t earr = r64(ctx + 8);
                const std::uint64_t helem =
                    earr + (hhandle & 0xffffffffULL) * 64;
                const std::uint64_t hestate =
                    (earr >= 0x4000000000ULL &&
                     earr <= 0x8000000000ULL)
                        ? r64(helem) : 0;
                // Cached Unity CPU-topology globals: the count/flag pair
                // at libunity+0x134bb90 (JobWorkerCount = count-1 when
                // flag<=0) and the online-mask at +0x12c1734 (-1 when
                // the enumeration produced nothing).
                const std::uint32_t cpu_n = r32(base + 0x134bb90ULL);
                const std::uint32_t cpu_flag = r32(base + 0x134bb94ULL);
                const std::uint32_t onl = r32(base + 0x12c1734ULL);
                // libunity+0x13472c0: global per-CPU entry array built by
                // 0x7353f0 (count at +0, entries at +0x20 stride 0x20:
                // +0 capacity float, +8 online flag, +0x10 mask word,
                // +0x18 cpu-part key for the capacity-class table).
                std::string cpus;
                {
                    const std::uint64_t g =
                        r64(base + 0x13472c0ULL);
                    if (g != 0) {
                        const std::uint32_t n = r32(g);
                        char hdr[48];
                        std::snprintf(hdr, sizeof(hdr),
                                      "g=0x%llx n=%u",
                                      static_cast<unsigned long long>(g),
                                      n);
                        cpus = hdr;
                        for (unsigned i = 0;
                             i < n && i < 6; ++i) {
                            const std::uint64_t e2 =
                                g + 0x20 + i * 0x20;
                            char row[96];
                            std::snprintf(
                                row, sizeof(row),
                                " {%u:f0=%08x f=%02x m=%08x k=%08x}",
                                i, r32(e2), r32(e2 + 8) & 0xff,
                                r32(e2 + 0x10), r32(e2 + 0x18));
                            cpus += row;
                        }
                    }
                }
                char part[704];
                std::snprintf(
                    part, sizeof(part),
                    "ISOMR_WAIT hit=%zu hh=%zu grp=0x%llx handle=0x%llx "
                    "gstate=0x%llx(pend=%u done=%u) f18=%u f19=%u "
                    "list=0x%llx l0=%u l8=%u elemarr=0x%llx "
                    "range=%lld..%lld%s%s elem=0x%llx eclaim=0x%llx "
                    "cb=%s lane=0x%llx head=0x%llx tail=0x%llx "
                    "nword=0x%x hhdl=0x%llx ctx=0x%llx earr=0x%llx "
                    "hest=0x%llx(seq=0x%x q=%u refs=%u)%s "
                    "drainers=0x%x ring+1=0x%llx ring+2=0x%llx "
                    "meta8140=0x%llx cpu_n=%d cpu_flag=%d onl=0x%x "
                    "cpus=%s",
                    hits, handle_hits,
                    static_cast<unsigned long long>(grp),
                    static_cast<unsigned long long>(
                        state->registers[19]),
                    static_cast<unsigned long long>(gstate),
                    static_cast<unsigned>((gstate >> 32) & 0xff),
                    static_cast<unsigned>((gstate >> 40) & 0xff),
                    r32(grp + 0x18) & 0xff, r32(grp + 0x19) & 0xff,
                    static_cast<unsigned long long>(list),
                    list ? r32(list) : 0, list ? r32(list + 8) : 0,
                    static_cast<unsigned long long>(
                        list ? r64(list + 0x10) : 0),
                    static_cast<long long>(start),
                    static_cast<long long>(end),
                    (start == last_start && end == last_end)
                        ? " SAME-RANGE" : "",
                    (gstate == last_gstate) ? " GST-SAME" : " GST-MOVED",
                    static_cast<unsigned long long>(elem),
                    (elem >= 0x4000000000ULL &&
                     elem <= 0x8000000000ULL)
                        ? r64(elem) : 0ULL,
                    describe(state->registers[27]).c_str(),
                    static_cast<unsigned long long>(lane),
                    static_cast<unsigned long long>(r64(lane + 0x80)),
                    static_cast<unsigned long long>(r64(lane + 0xc8)),
                    r32(lane + 0x8180),
                    static_cast<unsigned long long>(hhandle),
                    static_cast<unsigned long long>(ctx),
                    static_cast<unsigned long long>(earr),
                    static_cast<unsigned long long>(hestate),
                    static_cast<std::uint32_t>(hestate),
                    static_cast<unsigned>((hestate >> 59) & 1),
                    static_cast<unsigned>((hestate >> 32) & 0xff),
                    (static_cast<std::uint32_t>(hestate) ==
                     static_cast<std::uint32_t>(hhandle >> 32))
                        ? " HMATCH" : " HSTALE",
                    r32(ctx + 0x48),
                    static_cast<unsigned long long>(r64(
                        lane + 0x100 +
                        ((head + 1) & 0xfffULL) * 8)),
                    static_cast<unsigned long long>(r64(
                        lane + 0x100 +
                        ((head + 2) & 0xfffULL) * 8)),
                    static_cast<unsigned long long>(
                        r64(lane + 0x8140)),
                    static_cast<std::int32_t>(cpu_n),
                    static_cast<std::int32_t>(cpu_flag), onl,
                    cpus.c_str());
                last_start = start; last_end = end;
                last_gstate = gstate;
                std::fprintf(stderr, "%s\n", part);
                std::fflush(stderr);
                return true;
                },
                &breakpoint_error)) {
            std::fprintf(stderr, "ISOMR_WAIT setup failed: %s\n",
                         breakpoint_error.c_str());
            std::fflush(stderr);
        }
        // Per-element callback probe at libunity+0x5b9614 (`blr x27`):
        // fires once per job-element invocation inside the drain loop,
        // exposing the live index w26, the range end at [sp+8], and the
        // element claim word. A corrupted element total shows up as an
        // astronomical end or an index that never reaches it.
        // Emulation: x30 <- 0x5b9618, pc <- x27.
        if (!session->AddOwnerThreadExecutionBreakpoint(
                base + 0x5b9614ULL,
                [this, base, describe](Aarch64PausedExecutionState* state,
                                       std::string*) {
                static std::size_t hits = 0, dumps = 0;
                static std::uint32_t last_idx = 0xffffffffU;
                static std::size_t same_idx = 0;
                ++hits;
                const std::uint64_t cb = state->registers[27];
                state->registers[30] = base + 0x5b9618ULL;
                state->program_counter = cb;
                const std::uint32_t idx =
                    static_cast<std::uint32_t>(state->registers[26]);
                if (idx == last_idx) ++same_idx; else same_idx = 0;
                last_idx = idx;
                const bool dump = hits <= 4 || (hits % 8192) == 0 ||
                                  (same_idx != 0 &&
                                   (same_idx & (same_idx - 1)) == 0 &&
                                   same_idx >= 64);
                if (!dump || dumps >= 100) return true;
                ++dumps;
                auto& as = runtime_->address_space();
                const auto r64 = [&as](std::uint64_t a) {
                    std::uint64_t v = 0;
                    as.Read(a, &v, 8);
                    return v;
                };
                const auto r32 = [&as](std::uint64_t a) {
                    std::uint32_t v = 0;
                    as.Read(a, &v, 4);
                    return v;
                };
                const std::uint64_t elem = state->registers[28];
                const std::uint64_t grp = state->registers[20];
                std::fprintf(
                    stderr,
                    "ISOMR_WCB hit=%zu idx=0x%x same=%zu end=0x%x "
                    "elem=0x%llx eclaim=0x%llx grp=0x%llx "
                    "gstate=0x%llx job=0x%llx cb=%s\n",
                    hits, idx, same_idx,
                    r32(state->stack_pointer + 8),
                    static_cast<unsigned long long>(elem),
                    (elem >= 0x4000000000ULL &&
                     elem <= 0x8000000000ULL)
                        ? r64(elem) : 0ULL,
                    static_cast<unsigned long long>(grp),
                    static_cast<unsigned long long>(r64(grp)),
                    static_cast<unsigned long long>(
                        state->registers[23]),
                    describe(cb).c_str());
                std::fflush(stderr);
                return true;
                },
                &breakpoint_error)) {
            std::fprintf(stderr, "ISOMR_WCB setup failed: %s\n",
                         breakpoint_error.c_str());
            std::fflush(stderr);
        }
        // JobQueue worker-count setter probe at libunity+0x5b9d84:
        // `[ctx+0x48] = min([ctx+0x38], w1)`; a stored -1 suppresses the
        // per-lane kick loop (kick predicate treats it as "all lanes
        // active") while 0 selects inline drain. Fires once during
        // Unity init. Emulates `sub sp, sp, #0x30`.
        if (!session->AddOwnerThreadExecutionBreakpoint(
                base + 0x5b9d84ULL,
                [this, base, describe](Aarch64PausedExecutionState* state,
                                       std::string*) {
                static std::size_t hits = 0;
                ++hits;
                const std::uint64_t ctx = state->registers[0];
                const std::uint32_t req =
                    static_cast<std::uint32_t>(state->registers[1]);
                auto& as = runtime_->address_space();
                std::uint32_t maxf = 0, oldf = 0;
                // Guest heap/arena pointers sit at 0x7100_xxxxxxxx
                // (~123TB) — far above the 0x8000000000 bound used for
                // module addresses. as.Read fails cleanly on unmapped
                // addresses, so accept any plausibly-mapped guest pointer.
                if (ctx >= 0x4000000000ULL && ctx < 0x800000000000ULL) {
                    as.Read(ctx + 0x38, &maxf, 4);
                    as.Read(ctx + 0x48, &oldf, 4);
                }
                std::uint32_t cpu_n = 0, cpu_flag = 0, onl = 0;
                as.Read(base + 0x134bb90ULL, &cpu_n, 4);
                as.Read(base + 0x134bb94ULL, &cpu_flag, 4);
                as.Read(base + 0x12c1734ULL, &onl, 4);
                std::fprintf(
                    stderr,
                    "ISOMR_SETWC hit=%zu ctx=0x%llx req=0x%x(%d) "
                    "max38=0x%x(%d) old48=0x%x(%d) cpu_n=%d "
                    "cpu_flag=%d onl=0x%x lr=%s\n",
                    hits,
                    static_cast<unsigned long long>(ctx), req,
                    static_cast<std::int32_t>(req), maxf,
                    static_cast<std::int32_t>(maxf), oldf,
                    static_cast<std::int32_t>(oldf),
                    static_cast<std::int32_t>(cpu_n),
                    static_cast<std::int32_t>(cpu_flag), onl,
                    describe(state->registers[30]).c_str());
                std::fflush(stderr);
                // ISOMR_CTR_JQMAX=N: A/B override of the JobQueue
                // max-worker cap at ctx+0x38, applied only when the real
                // field reads 0 (min(0,req)=0 would force serial inline
                // drain and strand the spawned lanes). A nonzero cap is
                // left untouched so Unity's intent is preserved.
                if (maxf == 0 && host::EnvSet("ISOMR_CTR_JQMAX")) {
                    const std::uint32_t cap = static_cast<std::uint32_t>(
                        host::EnvInt("ISOMR_CTR_JQMAX", 0));
                    if (cap > 0 && ctx >= 0x4000000000ULL &&
                        ctx < 0x800000000000ULL) {
                        as.Write(ctx + 0x38, &cap, 4);
                        std::fprintf(stderr,
                                     "ISOMR_CTR_JQMAX wrote "
                                     "ctx+0x38=%u (was 0)\n",
                                     cap);
                        std::fflush(stderr);
                    }
                }
                state->stack_pointer -= 0x30;
                state->program_counter = base + 0x5b9d88ULL;
                return true;
                },
                &breakpoint_error)) {
            std::fprintf(stderr, "ISOMR_SETWC setup failed: %s\n",
                         breakpoint_error.c_str());
            std::fflush(stderr);
        }
        // CPU-topology mask-computer probe at libunity+0x734df4
        // (`ldr w8, [x0]` — the per-core entry array's count field).
        // 0xf770ac fills the 0x20-stride entries from /proc/cpuinfo and
        // /sys/devices/system/cpu; the function derives the
        // (little,big) mask pair that becomes the cached CPU count. Dump
        // the raw entries so a parse failure (count=0, flags clear,
        // keys unrecognised) is distinguishable from a downstream mask
        // bug. Emulates the ldr.
        if (!session->AddOwnerThreadExecutionBreakpoint(
                base + 0x734df4ULL,
                [this, base](Aarch64PausedExecutionState* state,
                             std::string*) {
                static std::size_t hits = 0;
                ++hits;
                const std::uint64_t arr = state->registers[0];
                auto& as = runtime_->address_space();
                std::uint32_t count = 0;
                if (arr >= 0x4000000000ULL && arr <= 0x8000000000ULL)
                    as.Read(arr, &count, 4);
                std::string entries;
                for (unsigned i = 0;
                     i < count && i < 12 && entries.size() < 512; ++i) {
                    std::uint8_t raw[0x20] = {};
                    as.Read(arr + i * 0x20, raw, sizeof(raw));
                    char row[160];
                    std::snprintf(
                        row, sizeof(row),
                        " [%u]f0=%08x flg=%02x m10=%08x%08x "
                        "k18=%08x cap=%08x",
                        i,
                        *reinterpret_cast<std::uint32_t*>(raw),
                        raw[8],
                        *reinterpret_cast<std::uint32_t*>(raw + 0x10),
                        *reinterpret_cast<std::uint32_t*>(raw + 0x14),
                        *reinterpret_cast<std::uint32_t*>(raw + 0x18),
                        *reinterpret_cast<std::uint32_t*>(raw + 0x1c));
                    entries += row;
                }
                std::fprintf(
                    stderr,
                    "ISOMR_CPUM hit=%zu arr=0x%llx count=%u%s\n",
                    hits, static_cast<unsigned long long>(arr), count,
                    entries.c_str());
                std::fflush(stderr);
                std::uint32_t w8 = 0;
                as.Read(arr, &w8, 4);
                state->registers[8] = w8;
                state->program_counter = base + 0x734df8ULL;
                return true;
                },
                &breakpoint_error)) {
            std::fprintf(stderr, "ISOMR_CPUM setup failed: %s\n",
                         breakpoint_error.c_str());
            std::fflush(stderr);
        }
        // Lazy-singleton store probe at libunity+0x65aedc
        // (`stlr x0, [x20]`): the allocator writes the ctor result into
        // the slot word. Dumps the stored pointer plus the slot's
        // allocator params (+8 id, +0x10 context) so a null store is
        // distinguishable from a later clear. Emulates the store via a
        // plain guest write.
        if (!session->AddOwnerThreadExecutionBreakpoint(
                base + 0x65aedcULL,
                [this, base](Aarch64PausedExecutionState* state,
                             std::string*) {
                static std::size_t hits = 0;
                ++hits;
                const std::uint64_t slot = state->registers[20];
                const std::uint64_t value = state->registers[0];
                auto& as = runtime_->address_space();
                std::uint64_t p8 = 0, p10 = 0;
                as.Read(slot + 8, &p8, 8);
                as.Read(slot + 0x10, &p10, 8);
                std::fprintf(
                    stderr,
                    "ISOMR_SLOT hit=%zu slot=0x%llx store=0x%llx "
                    "s+8=0x%llx s+10=0x%llx\n",
                    hits, static_cast<unsigned long long>(slot),
                    static_cast<unsigned long long>(value),
                    static_cast<unsigned long long>(p8),
                    static_cast<unsigned long long>(p10));
                std::fflush(stderr);
                as.Write(slot, &value, 8);
                state->program_counter = base + 0x65aee0ULL;
                return true;
                },
                &breakpoint_error)) {
            std::fprintf(stderr, "ISOMR_SLOT setup failed: %s\n",
                         breakpoint_error.c_str());
            std::fflush(stderr);
        }
        // Cache-gate probe at libunity+0x73549c (`tbz w0, #0` after the
        // 0x76ccdc refresh call on the cpuinfo record cache at
        // buffer+0x408). w0 bit0 decides whether the record-applier
        // 0x7356a8 runs — that applier is what sets each entry's flag
        // byte, and flags gate the mask bits in 0x734df0. Emulates the
        // tbz branch.
        if (!session->AddOwnerThreadExecutionBreakpoint(
                base + 0x73549cULL,
                [this, base](Aarch64PausedExecutionState* state,
                             std::string*) {
                static std::size_t hits = 0;
                ++hits;
                const std::uint32_t w0 =
                    static_cast<std::uint32_t>(state->registers[0]);
                std::fprintf(stderr,
                             "ISOMR_CGATE hit=%zu w0=0x%x data=%u\n",
                             hits, w0, w0 & 1);
                std::fflush(stderr);
                if ((w0 & 1) == 0)
                    state->program_counter = base + 0x7354b8ULL;
                else
                    state->program_counter = base + 0x7354a0ULL;
                return true;
                },
                &breakpoint_error)) {
            std::fprintf(stderr, "ISOMR_CGATE setup failed: %s\n",
                         breakpoint_error.c_str());
            std::fflush(stderr);
        }
        // Record-applier probe at libunity+0x7356a8 entry. Dumps the
        // buffer count and the record-list head ({ptr,count} at [x1] and
        // [x1+0x10]) plus a preview of the first record strings — this is
        // the parsed /proc/cpuinfo line list whose "processor"/"CPU part"
        // records set entry flags and keys. Emulates `sub sp, sp, #0x80`.
        if (!session->AddOwnerThreadExecutionBreakpoint(
                base + 0x7356a8ULL,
                [this, base](Aarch64PausedExecutionState* state,
                             std::string*) {
                static std::size_t hits = 0;
                ++hits;
                const std::uint64_t buf = state->registers[0];
                const std::uint64_t rec = state->registers[1];
                auto& as = runtime_->address_space();
                std::uint32_t n = 0;
                std::uint64_t rp = 0, rc = 0;
                as.Read(buf, &n, 4);
                as.Read(rec, &rp, 8);
                as.Read(rec + 0x10, &rc, 8);
                std::string preview;
                for (unsigned i = 0; i < rc && i < 4; ++i) {
                    std::uint64_t lp = 0, ll = 0;
                    as.Read(rp + i * 0x10, &lp, 8);
                    as.Read(rp + i * 0x10 + 8, &ll, 8);
                    char line[96] = {};
                    const std::size_t take =
                        ll < sizeof(line) - 1 ? static_cast<std::size_t>(ll)
                                              : sizeof(line) - 1;
                    if (take > 0) as.Read(lp, line, take);
                    preview += " [";
                    preview += line;
                    preview += "]";
                }
                std::fprintf(
                    stderr,
                    "ISOMR_HINTS hit=%zu buf=0x%llx n=%u rec=0x%llx "
                    "rp=0x%llx rc=%llu%s\n",
                    hits, static_cast<unsigned long long>(buf), n,
                    static_cast<unsigned long long>(rec),
                    static_cast<unsigned long long>(rp),
                    static_cast<unsigned long long>(rc),
                    preview.c_str());
                std::fflush(stderr);
                // emulate `sub sp, sp, #0x80`
                state->stack_pointer -= 0x80;
                state->program_counter = base + 0x7356acULL;
                return true;
                },
                &breakpoint_error)) {
            std::fprintf(stderr, "ISOMR_HINTS setup failed: %s\n",
                         breakpoint_error.c_str());
            std::fflush(stderr);
        }
        // Producer-handle probe at libunity+0x76cd18 (`cbz x25` inside the
        // file-provider refresh 0x76ccdc). x25 = the provider's [+0x98]
        // handle — if zero the refresh body is skipped wholesale and the
        // record cache stays empty (the observed data=0 outcome).
        // Emulates the cbz.
        if (!session->AddOwnerThreadExecutionBreakpoint(
                base + 0x76cd18ULL,
                [this, base](Aarch64PausedExecutionState* state,
                             std::string*) {
                static std::size_t hits = 0;
                ++hits;
                const std::uint64_t producer = state->registers[25];
                auto& as = runtime_->address_space();
                std::uint64_t ring_lo = 0, ring_hi = 0, src = 0;
                as.Read(state->registers[19] + 0x160, &ring_lo, 8);
                as.Read(state->registers[19] + 0x170, &ring_hi, 8);
                as.Read(state->registers[19] + 0x20, &src, 8);
                if (hits <= 12) {
                    std::fprintf(
                        stderr,
                        "ISOMR_PROD hit=%zu prov=0x%llx src=0x%llx "
                        "ring=0x%llx/0x%llx\n",
                        hits,
                        static_cast<unsigned long long>(producer),
                        static_cast<unsigned long long>(src),
                        static_cast<unsigned long long>(ring_lo),
                        static_cast<unsigned long long>(ring_hi));
                    std::fflush(stderr);
                }
                if (producer == 0)
                    state->program_counter = base + 0x76cdc4ULL;
                else
                    state->program_counter = base + 0x76cd1cULL;
                return true;
                },
                &breakpoint_error)) {
            std::fprintf(stderr, "ISOMR_PROD setup failed: %s\n",
                         breakpoint_error.c_str());
            std::fflush(stderr);
        }
        return true;
    };

    if (raise_probe && !(session->diagnostics_ & 1) && install_raise_probe())
        session->diagnostics_ |= 1;
    if (lane_probe && !(session->diagnostics_ & 2) && install_lane_probe())
        session->diagnostics_ |= 2;
}

void Aarch64ProfileRuntime::TraceRoutine(std::uint64_t function, bool ok) const {
    static const bool enabled = host::Env("ISOMR_LANE_PROBE").starts_with("1");
    if (!enabled) return;
    static std::set<std::uint64_t> seen;
    static std::mutex mutex;
    const std::lock_guard lock(mutex);
    if (!seen.insert(function).second) return;
    const auto resolved = modules_->ResolveCodeAddress(function);
    std::fprintf(stderr, "ISOMR_EXEC fn=%s+0x%llx ok=%d\n",
                 resolved ? resolved->module.c_str() : "?",
                 static_cast<unsigned long long>(resolved ? resolved->offset : 0),
                 ok ? 1 : 0);
    std::fflush(stderr);
}
}  // namespace isomr
