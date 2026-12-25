/* The pointer arrays generate real mixed relative and symbol relocations,
 * including descending addends, a weak undefined pointer, GOT and PLT. */
typedef __UINT64_TYPE__ u64;
static volatile u64 values[] = {11, 22, 33, 44};
extern volatile u64 dep_values[];
extern volatile u64 optional_value __attribute__((weak));
extern u64 transform(u64);
volatile u64 *volatile owned_ptrs[] = {&values[1], &values[3], &values[0], &values[2]};
volatile u64 *volatile imported_ptrs[] = {&dep_values[2], &dep_values[0], &dep_values[1]};
u64 (*volatile call_table[])(u64) = {transform};
volatile u64 *volatile weak_ptr = &optional_value;
volatile u64 *const relro_pointer = &values[0];
u64 fixture_packed(void) {
    u64 v = 0;
    for (unsigned i = 0; i < 4; ++i) v += *owned_ptrs[i];
    for (unsigned i = 0; i < 3; ++i) v += *imported_ptrs[i];
    v += call_table[0](4);
    v += transform(1); /* PLT */
    v += *relro_pointer;
    if (!weak_ptr) v += 1000;
    return v; /* 110 + 27 + 13 + 4 + 11 + 1000 = 1165 */
}
