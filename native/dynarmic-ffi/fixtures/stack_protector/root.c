/* Original self-authored stack-protection fixture. The actual compiler inserts
 * guard reads/comparison and calls the non-returning failure import. */
typedef __UINT64_TYPE__ u64;
extern u64 armr_guard_checkpoint(const volatile unsigned char *, u64);
__attribute__((noinline,visibility("default"))) u64 fixture_protected(u64 seed) {
    volatile unsigned char bytes[32];
    for(unsigned i=0; i<32; ++i) bytes[i]=(unsigned char)(seed+i);
    u64 sum=armr_guard_checkpoint(bytes,32);
    return sum + bytes[0] + bytes[31];
}
#ifdef GLOBAL_GUARD
/* This is an ordinary unauthorized store to the original test's own guard
 * data. The checked guest map must fault, never make the guard writable. */
extern volatile u64 __stack_chk_guard;
__attribute__((visibility("default"))) u64 fixture_guard_write(void) {
    __stack_chk_guard=1;
    return 99;
}
/* Check the runtime's documented TP-relative guard against the data symbol
 * without exposing either value. This is an original ABI query, not a claim
 * that the compiler emitted a TP-relative stack-protector sequence. */
__attribute__((visibility("default"))) u64 fixture_tls_matches(void) {
    u64 tp;
    __asm__ volatile("mrs %0,tpidr_el0" : "=r"(tp));
    return __stack_chk_guard != 0 && *((volatile u64*)(tp+40)) == __stack_chk_guard;
}
#endif
