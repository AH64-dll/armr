/* Original freestanding ELF. A real linker relocates this const pointer. */
typedef __UINT64_TYPE__ u64;
static volatile u64 mutable_value = 4;
__attribute__((visibility("default"))) volatile u64 *const fixture_anchor = &mutable_value;
__attribute__((visibility("default"))) u64 fixture_relro_good(void) {
    mutable_value += 3;
    return *fixture_anchor;
}
__attribute__((visibility("default"))) u64 fixture_mutable_address(void) {
    return (u64)&mutable_value;
}
/* Deliberate invalid store to the guest's own linker-protected address.
 * AArch64 STR avoids asking the C compiler to optimize undefined behavior.
 */
__attribute__((visibility("default"))) u64 fixture_relro_write(void) {
    u64 address = (u64)&fixture_anchor, replacement = 0;
    __asm__ volatile("str %1,[%0]" :: "r"(address), "r"(replacement) : "memory");
    return 99;
}
