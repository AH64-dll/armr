// The runtime modules written in Rust (crates/armr-runtime): libm, number
// parsing, memory and string functions, printf/scanf formatting, stdio
// streams, locales, random numbers and system properties.
#pragma once

#include "armr_runtime.h"

#include <cstddef>
#include <memory>
#include <string>

namespace isomr {

class Aarch64ImportRegistry;
class BionicFileSystem;
class BionicThreadState;
class GuestAddressSpace;
class GuestHeap;

// Gives the Rust modules access to this guest's memory, heap and threads.
// Everything but the memory may be null for callers that don't use it.
class RustHost {
public:
    RustHost(GuestHeap* heap, GuestAddressSpace* memory,
             BionicThreadState* threads, BionicFileSystem* files);
    RustHost(const RustHost&) = delete;
    RustHost& operator=(const RustHost&) = delete;

    const ArmrRtHost* get() const { return &host_; }

private:
    struct Access;
    GuestHeap* heap_ = nullptr;
    GuestAddressSpace* memory_ = nullptr;
    BionicThreadState* threads_ = nullptr;
    BionicFileSystem* files_ = nullptr;
    ArmrRtHost host_{};
};

class RustModules {
public:
    RustModules(GuestHeap* heap, GuestAddressSpace* memory,
                BionicThreadState* threads, BionicFileSystem* files);

    // Registers every import the modules implement. The handlers use this
    // object, so it must outlive the registry's last dispatch.
    bool RegisterImports(Aarch64ImportRegistry* registry, std::string* error);
    bool Shutdown(std::string* error);
    std::size_t locale_count() const;
    // Open guest FILE streams, without stdin, stdout and stderr.
    std::size_t stream_count() const;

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
