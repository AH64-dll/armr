// Rust entry into the existing pinned Dynarmic host during Stage A.
// Data memory, faults, permissions and instruction checks stay on the old path.
#include "include/armr_cpu.h"
#include "../../native-runtime/win/aarch64/aarch64_guest_session.h"
#include <algorithm>
#include <cstring>
#include <string_view>

static_assert(sizeof(void*) == 8 && sizeof(armr_cpu_arg_v1) == 24);
static_assert(sizeof(armr_cpu_result_v1) == 280 && sizeof(armr_cpu_api_v1) == 24);

armr_cpu_session* armr::borrow_legacy_session(isomr::Aarch64GuestSession& s) noexcept {
    return reinterpret_cast<armr_cpu_session*>(&s);
}

namespace {
uint32_t fail(armr_cpu_result_v1& out, uint32_t code, std::string_view why) noexcept {
    const auto n = std::min(why.size(), sizeof(out.diagnostic) - 1);
    if (n != 0) std::memcpy(out.diagnostic, why.data(), n);
    out.diagnostic[n] = '\0';
    return code;
}

extern "C" uint32_t call_entry(armr_cpu_session* opaque, uint64_t pc, uint64_t budget,
                               const armr_cpu_arg_v1* args, uint32_t argc,
                               armr_cpu_result_v1* out) noexcept {
    if (!out) return ARMR_CPU_BAD_INPUT;
    *out = {};
    if (!opaque || !pc || (pc & 3) || !budget || argc > ARMR_CPU_MAX_ARGS || (argc && !args))
        return fail(*out, ARMR_CPU_BAD_INPUT, "invalid guest call");
    try {
        auto& s = *reinterpret_cast<isomr::Aarch64GuestSession*>(opaque);
        std::vector<isomr::Aarch64CallArgument> values;
        values.reserve(argc);
        for (uint32_t i = 0; i < argc; ++i) {
            const auto& a = args[i];
            if (a.reserved || a.kind > ARMR_CPU_VECTOR128)
                return fail(*out, ARMR_CPU_BAD_INPUT, "invalid argument tag");
            using A = isomr::Aarch64CallArgument;
            switch (a.kind) {
                case ARMR_CPU_GPR: values.push_back(A::General64(a.lo)); break;
                case ARMR_CPU_F32: values.push_back(A::Float32Bits(static_cast<uint32_t>(a.lo))); break;
                case ARMR_CPU_F64: values.push_back(A::Float64Bits(a.lo)); break;
                case ARMR_CPU_VECTOR128: values.push_back(A::Vector128Bits({a.lo, a.hi})); break;
            }
        }
        isomr::Aarch64CallResult result{};
        std::string why;
        if (!s.SetInstructionBudgetForNextCall(budget, &why))
            return fail(*out, ARMR_CPU_BAD_INPUT, why);
        if (!s.CallEntry(pc, values, &result, &why))
            return fail(*out, ARMR_CPU_GUEST_FAILURE, why);
        out->x0 = result.x0;
        out->v0_lo = result.v0[0];
        out->v0_hi = result.v0[1];
        return ARMR_CPU_OK;
    } catch (...) {
        return fail(*out, ARMR_CPU_HOST_FAILURE, "native CPU backend failure");
    }
}
extern "C" uint32_t request_halt(armr_cpu_session* opaque) noexcept {
    if (!opaque) return ARMR_CPU_BAD_INPUT;
    try {
        reinterpret_cast<isomr::Aarch64GuestSession*>(opaque)->RequestHalt();
        return ARMR_CPU_OK;
    } catch (...) { return ARMR_CPU_HOST_FAILURE; }
}
const armr_cpu_api_v1 kApi{ARMR_CPU_ABI_V1, sizeof(armr_cpu_api_v1), call_entry, request_halt};
}
extern "C" const armr_cpu_api_v1* armr_cpu_get_api(uint32_t version) {
    return version == ARMR_CPU_ABI_V1 ? &kApi : nullptr;
}
