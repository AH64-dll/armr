/* Original owned freestanding ARM64 guest. Compile, do not run host C.
 * The compiler creates and populates a genuine AAPCS64 va_list, independently
 * of the Rust fixture's hand-written register save offsets. */
extern int vsnprintf(char *, unsigned long, const char *, __builtin_va_list);

__attribute__((noinline))
static int wrap(char *out, const char *fmt, ...) {
    __builtin_va_list args;
    __builtin_va_start(args, fmt);
    int result = vsnprintf(out, 256, fmt, args);
    __builtin_va_end(args);
    return result;
}

__attribute__((visibility("default")))
int fixture_entry(char *out) {
    return wrap(out,
        "%d,%d,%d,%d,%d,%d,%d | %.2f,%.2f,%.2f,%.2f,%.2f,%.2f,%.2f,%.2f,%.2f | %s",
        1,2,3,4,5,6,7,1.25,2.25,3.25,4.25,5.25,6.25,7.25,8.25,9.25,"done");
}
