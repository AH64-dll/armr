// The runtime modules written in Rust (crates/armr-runtime): libm, number
// parsing, memory and string functions, printf/scanf formatting, stdio
// streams, locales, random numbers, system properties, the Android log,
// Android assets, memory mappings and C++ static destructors.
#pragma once

#include "armr_runtime.h"

#include <cstddef>
#include <initializer_list>
#include <string_view>
#include <cstdint>
#include <vector>
#include <memory>
#include <optional>
#include <string>

namespace isomr {

class Aarch64ImportRegistry;
class BionicFileSystem;
class BionicSync;
class BionicThreads;
class BionicThreadState;
class GuestAddressSpace;
class GuestHeap;
class GuestJni;

// Gives the Rust modules access to this guest's memory, heap and threads.
// Everything but the memory may be null for callers that don't use it.
class RustHost {
public:
    RustHost(GuestHeap* heap, GuestAddressSpace* memory,
             BionicThreadState* threads, BionicFileSystem* files,
             ArmrTls* tls = nullptr, ArmrTime* time = nullptr);
    RustHost(const RustHost&) = delete;
    RustHost& operator=(const RustHost&) = delete;

    const ArmrRtHost* get() const { return &host_; }
    void set_process(BionicSync* sync, BionicThreads* manager) {
        sync_ = sync;
        manager_ = manager;
    }
    void set_jni(GuestJni* jni) { jni_ = jni; }
    void set_registry(const Aarch64ImportRegistry* registry) {
        registry_ = registry;
    }

private:
    struct Access;
    BionicSync* sync_ = nullptr;
    BionicThreads* manager_ = nullptr;
    GuestJni* jni_ = nullptr;
    GuestHeap* heap_ = nullptr;
    GuestAddressSpace* memory_ = nullptr;
    BionicThreadState* threads_ = nullptr;
    const Aarch64ImportRegistry* registry_ = nullptr;
    ArmrRtHost host_{};
};

class RustModules {
public:
    RustModules(GuestHeap* heap, GuestAddressSpace* memory,
                BionicThreadState* threads, BionicFileSystem* files,
             ArmrTls* tls = nullptr, ArmrTime* time = nullptr);

    // Registers every import the modules implement. The handlers use this
    // object, so it must outlive the registry's last dispatch.
    bool RegisterImports(Aarch64ImportRegistry* registry, std::string* error,
                         GuestJni* jni = nullptr, BionicSync* sync = nullptr,
                         BionicThreads* manager = nullptr);
    const ArmrRtRuntime* get() const { return runtime_.get(); }
    int SetEnvironment(const char* key, const char* value) {
        return armr_rt_env_set(runtime_.get(), key, value);
    }
    void BindWorkers(BionicSync* sync, BionicThreads* manager) {
        host_.set_process(sync, manager);
    }
    bool RegisterSubset(Aarch64ImportRegistry* registry, std::string* error,
                        std::initializer_list<std::string_view> names);
    std::size_t alternate_stack_count() const;
    std::size_t action_count() const;
    std::size_t manager_count() const;
    std::size_t asset_count() const;
    bool CopyBufferLocalOnly(std::uint64_t asset, std::size_t maximum_size,
                             std::vector<std::uint8_t>* output,
                             std::string* error);
    bool RegisterProcessSymbols(Aarch64ImportRegistry*, std::string* error);
    bool ReleaseProcessSymbols(std::string* error);
    bool Shutdown(std::string* error);
    std::size_t locale_count() const;
    // Open guest FILE streams, without stdin, stdout and stderr.
    std::size_t stream_count() const;
    // Separate guest memory mappings.
    std::size_t mapping_count() const;
    // Lines the guest has logged.
    std::size_t log_count() const;

    // The guest's static destructors, in the order they must run. The next
    // one stays registered until CompleteFinalizer.
    std::size_t finalizer_count() const;
    std::optional<ArmrRtFinalizer> NextFinalizer();
    bool CompleteFinalizer(const ArmrRtFinalizer& done);
    std::size_t DiscardFinalizers();

private:
    struct Destroy {
        void operator()(ArmrRtRuntime* runtime) const {
            armr_rt_destroy(runtime);
        }
    };
    RustHost host_;
    std::unique_ptr<ArmrRtRuntime, Destroy> runtime_;
};

}  // namespace isomr
