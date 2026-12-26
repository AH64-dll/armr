#pragma once

#include "import_registry.h"

#include <cstddef>
#include <cstdint>
#include <string>

// Implemented by the Rust formatter; see rust_modules.cpp.
namespace isomr {

class GuestAddressSpace;
class GuestHeap;

bool FormatBionicVariadicCall(
    GuestHeap* heap, GuestAddressSpace* memory,
    const Aarch64ImportRegistry::Registers& registers,
    std::size_t named_general_arguments, std::uint64_t format_address,
    std::string* output, std::string* error);

bool FormatBionicVaList(GuestAddressSpace* memory,
                        std::uint64_t format_address,
                        std::uint64_t list_address,
                        std::string* output, std::string* error);

}  // namespace isomr
