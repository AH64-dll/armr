#include <algorithm>

#include "bionic_dynamic_loader.h"
#include "bionic_thread_state.h"
#include "elf64_modules.h"
#include "import_registry.h"
namespace isomr {
bool BionicDynamicLoader::AttachModules(Elf64ModuleSet* modules,
                                        std::string* error) {
    if (!runtime_ || !modules || modules_) return false;
    ArmrDlServices services{};
    services.graph = modules->get();
    services.context = this;
    services.resolve = [](void* p, const uint8_t* name,
                          size_t size) noexcept -> uint64_t {
        try {
            auto* loader = static_cast<BionicDynamicLoader*>(p);
            return loader->imports_
                ->Resolve(
                    std::string_view(reinterpret_cast<const char*>(name), size))
                .value_or(0);
        } catch (...) {
            return 0;
        }
    };
    services.invoke = [](void* p, uint64_t pc, const uint64_t* args,
                         uint64_t* out) noexcept -> int {
        try {
            auto* loader = static_cast<BionicDynamicLoader*>(p);
            auto thread = loader->threads_->CurrentErrnoAddress();
            if (!thread || !loader->executor_factory_) return 0;
            std::string detail;
            auto call = loader->executor_factory_(*thread, &detail);
            std::array<uint64_t, 8> arguments{};
            std::copy_n(args, arguments.size(), arguments.begin());
            return call && call(pc, arguments, out, &detail);
        } catch (...) {
            return 0;
        }
    };
    services.sync = [](void* p) noexcept -> int {
        try {
            auto* set = static_cast<BionicDynamicLoader*>(p)->modules_;
            std::unique_lock lock(set->mutex_);
            set->AppendViews();
            return 1;
        } catch (...) {
            return 0;
        }
    };
    std::vector<ArmrElfView> names;
    for (const auto& name : allowed_)
        names.push_back(
            {reinterpret_cast<const uint8_t*>(name.data()), name.size()});
    char buf[512]{};
    if (!armr_dl_attach(runtime_, services, names.data(), names.size(), buf,
                        sizeof buf)) {
        if (error) *error = buf;
        return false;
    }
    modules_ = modules;
    return true;
}
bool BionicDynamicLoader::Control(uint32_t op, size_t* count,
                                  std::string* error) const {
    if (!runtime_ || !count) return false;
    *count = 0;
    char buf[256]{};
    if (armr_dl_control(runtime_, op, count, buf, sizeof buf)) return true;
    if (error) *error = buf;
    return false;
}
size_t BionicDynamicLoader::handle_count() const {
    size_t count = 0;
    Control(0, &count, nullptr);
    return count;
}
bool BionicDynamicLoader::Shutdown(std::string* error) {
    size_t ignored = 0;
    return Control(2, &ignored, error);
}
bool BionicDynamicLoader::DiscardHandlesForProcessExit(size_t* count,
                                                       std::string* error) {
    return Control(1, count, error);
}
}  // namespace isomr
