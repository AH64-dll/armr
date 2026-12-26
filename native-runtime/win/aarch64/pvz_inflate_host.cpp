#include "pvz_inflate_host.h"

#include "aarch64_profile_runtime.h"
#include "bionic_runtime.h"
#include "rust_modules.h"

#include <array>
#include <cstdint>
#include <memory>
#include <string>
#include <string_view>

namespace isomr {
namespace {

// Guest vaddr of the payload's statically linked zlib `inflate` (confirmed via
// .eh_frame FDE + Capstone: entry loads strm->state@+0x38, next_out@+0x18).
constexpr std::uint64_t kInflateModuleOffset = 0x28fed74ULL;
// First two instructions of inflate: sub sp,sp,#0xd0 ; stp x29,x30,[sp,#0xc0].
constexpr std::array<std::uint32_t, 2> kExpectedInstructions{0xd10343ffU,
                                                             0xa90c7bfdU};
constexpr std::string_view kImportName = "__armr_pvz_inflate";

// The decoder and its streams are in Rust (crates/armr-runtime/src/inflate.rs).
class Inflate {
public:
    explicit Inflate(BionicRuntime* runtime)
        : host_(&runtime->heap(), &runtime->address_space(),
                &runtime->thread_state(), &runtime->files()),
          streams_(armr_rt_inflate_create()) {}

    int Run(std::uint64_t stream) const {
        return armr_rt_inflate(streams_.get(), host_.get(), stream);
    }

private:
    struct Destroy {
        void operator()(ArmrRtStreams* streams) const {
            armr_rt_inflate_destroy(streams);
        }
    };
    RustHost host_;
    std::unique_ptr<ArmrRtStreams, Destroy> streams_;
};

}  // namespace

bool ConfigurePvzInflateHost(Aarch64ProfileRuntimeConfig* config,
                             std::string* error) {
    if (config == nullptr) {
        if (error != nullptr)
            *error = "PvZ inflate host configuration is invalid";
        return false;
    }
    config->code_substitutions.push_back({
        std::string(kImportName), /*module (root image)*/ "",
        kInflateModuleOffset, kExpectedInstructions,
        [](BionicRuntime* runtime) -> Aarch64ImportRegistry::Handler {
            const auto inflate = std::make_shared<Inflate>(runtime);
            // Guest inflate(z_stream* x0, int x1); the status goes to x0.
            return [inflate](Aarch64ImportRegistry::Registers* registers,
                             std::string*) {
                (*registers)[0] = static_cast<std::uint64_t>(
                    static_cast<std::int64_t>(inflate->Run((*registers)[0])));
                return true;
            };
        }});
    return true;
}

}  // namespace isomr
