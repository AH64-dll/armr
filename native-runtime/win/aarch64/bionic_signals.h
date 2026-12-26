#pragma once

#include <cstddef>
#include <cstdint>
#include <mutex>
#include <string>
#include <unordered_map>

namespace isomr {

class Aarch64ImportRegistry;
class BionicThreadState;
class GuestAddressSpace;

struct BionicSignalStack {
    std::uint64_t stack_pointer = 0;
    std::int32_t flags = 0;
    std::uint32_t padding = 0;
    std::uint64_t size = 0;
};

static_assert(sizeof(BionicSignalStack) == 24);

struct BionicSignalAction {
    std::int32_t flags = 0;
    std::uint32_t padding = 0;
    std::uint64_t handler = 0;
    std::uint64_t mask = 0;
    std::uint64_t restorer = 0;
};

static_assert(sizeof(BionicSignalAction) == 32);

}  // namespace isomr
