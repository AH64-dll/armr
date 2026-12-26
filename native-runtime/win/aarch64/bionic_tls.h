#pragma once
#include "rust_modules.h"

#include <cstddef>
#include <cstdint>
#include <deque>
#include <mutex>
#include <optional>
#include <string>
#include <unordered_map>
#include <vector>

namespace isomr {

class Aarch64ImportRegistry;
class BionicThreadState;
class GuestAddressSpace;

using BionicTlsDestructorCall = ArmrTlsDestructor;

class BionicTls {
public:
    BionicTls(BionicThreadState* threads, GuestAddressSpace* address_space,
              std::size_t maximum_keys = 128);

    int KeyCreate(std::uint64_t key_address, std::uint64_t destructor);
    int KeyDelete(std::uint32_t key);
    std::uint64_t GetSpecific(std::uint32_t key) const;
    int SetSpecific(std::uint32_t key, std::uint64_t value);

    bool HasCppDestructor() const { return Call(ARMR_TLS_CPP_READY) != 0; }
    std::vector<BionicTlsDestructorCall> DrainCurrentDestructorPass();
    // Process-exit only: drops the current thread's queued destructor calls
    // and values without running them, matching _exit semantics.
    std::size_t DiscardCurrentThreadDestructors();
    bool CompleteCurrentDestructorCall();
    bool ClearCurrentThreadValues(std::string* error);
    std::size_t current_thread_destructor_count() const;
    std::size_t key_count() const;
    std::size_t thread_value_count() const;

    ArmrTls* get() const { return state_.get(); }

private:
    std::uint64_t Call(ArmrTlsOp op, std::uint64_t a = 0, std::uint64_t b = 0) const;
    std::unique_ptr<ArmrTls, decltype(&armr_tls_destroy)> state_;
    RustHost host_;
};

}  // namespace isomr
