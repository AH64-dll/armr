#pragma once
#include <cstdint>
namespace armr::guest_counter {
// Both host adapters supply steady-clock nanoseconds, not host CPU cycles.
inline constexpr std::uint32_t hz = 1'000'000'000u;
// The pinned Dynarmic frontend implements CNTPCT_EL0 but not CNTVCT_EL0.
// In this process-local virtual clock the guest offset is zero. Map only
// that exact read in the code fetch handed to the translator, preserving Rt.
// Guest-visible code/data, other system registers and all writes are untouched.
constexpr std::uint32_t decoder_word(std::uint32_t w) noexcept {
    return (w & ~std::uint32_t{31}) == 0xd53be040u ? 0xd53be020u | (w & 31u) : w;
}
static_assert(decoder_word(0xd53be05cu)==0xd53be03cu);
static_assert(decoder_word(0xd53be05fu)==0xd53be03fu);
static_assert(decoder_word(0xd53be000u)==0xd53be000u);
static_assert(decoder_word(0xd51be040u)==0xd51be040u);
}
