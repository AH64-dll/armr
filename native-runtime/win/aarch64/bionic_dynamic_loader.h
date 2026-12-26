#pragma once
#include "armr_runtime.h"

#include "bionic_threads.h"

#include <array>
#include <cstddef>
#include <cstdint>
#include <mutex>
#include <string>
#include <unordered_map>
#include <unordered_set>
#include <utility>
#include <vector>

namespace isomr {

class Aarch64ImportRegistry;
class BionicThreadState;
class Elf64Image;
class Elf64ModuleSet;
struct Elf64LoadedModule;
class GuestAddressSpace;
class GuestHeap;

struct BionicDlPhdrInfo {
    std::uint64_t address = 0;
    std::uint64_t name = 0;
    std::uint64_t program_headers = 0;
    std::uint16_t program_header_count = 0;
    std::array<std::uint8_t, 6> padding{};
    std::uint64_t adds = 0;
    std::uint64_t subtracts = 0;
    std::uint64_t tls_module_id = 0;
    std::uint64_t tls_data = 0;
};

static_assert(sizeof(BionicDlPhdrInfo) == 64);
static_assert(offsetof(BionicDlPhdrInfo, address) == 0);
static_assert(offsetof(BionicDlPhdrInfo, name) == 8);
static_assert(offsetof(BionicDlPhdrInfo, program_headers) == 16);
static_assert(offsetof(BionicDlPhdrInfo, program_header_count) == 24);
static_assert(offsetof(BionicDlPhdrInfo, adds) == 32);
static_assert(offsetof(BionicDlPhdrInfo, subtracts) == 40);
static_assert(offsetof(BionicDlPhdrInfo, tls_module_id) == 48);
static_assert(offsetof(BionicDlPhdrInfo, tls_data) == 56);

class BionicDynamicLoader {
public:
    BionicDynamicLoader(BionicThreadState* threads,
                        BionicThreads::GuestExecutorFactory factory,
                        std::unordered_set<std::string> siblings)
        : threads_(threads), executor_factory_(std::move(factory)),
          allowed_(std::move(siblings)) {}
    void Bind(const ArmrRtRuntime* runtime, Aarch64ImportRegistry* imports) {
        runtime_ = runtime;
        imports_ = imports;
    }
    bool AttachModules(Elf64ModuleSet* modules, std::string* error);
    bool DiscardHandlesForProcessExit(std::size_t* discarded,
                                      std::string* error);
    bool Shutdown(std::string* error);

    std::size_t handle_count() const;

private:
    bool Control(std::uint32_t op, std::size_t* count, std::string* error) const;
    BionicThreadState* threads_;
    BionicThreads::GuestExecutorFactory executor_factory_;
    std::unordered_set<std::string> allowed_;
    const ArmrRtRuntime* runtime_ = nullptr;
    Aarch64ImportRegistry* imports_ = nullptr;
    Elf64ModuleSet* modules_ = nullptr;
};
}  // namespace isomr
