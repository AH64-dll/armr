/* Original guest call across exact named ELF versions and weak data. */
typedef __UINT64_TYPE__ u64;
extern u64 transform(u64);
extern u64 transform_old(u64);
__asm__(".symver transform_old,transform@ARMR_1");
extern volatile u64 dep_values[];
extern volatile u64 weak_value __attribute__((weak));
static volatile u64 local = 19;
volatile u64 *volatile ptr_to_local = &local;
volatile u64 *volatile ptr_to_provider = &dep_values[2];
volatile u64 *volatile weak_ptr = &weak_value;
u64 fixture_hash(void) {
    return transform(7) + transform_old(3) + *ptr_to_provider + *ptr_to_local
        + (weak_ptr ? 0 : 500); /* 207 + 103 + 13 + 19 + 500 = 842 */
}
/* Distinct exported names give GNU hash multiple occupied bucket groups. */
u64 fixture_gamma(void) {return 3;}
u64 fixture_delta(void) {return 4;}
u64 fixture_whale(void) {return 5;}
u64 fixture_leaf(void) {return 6;}
u64 fixture_bird(void) {return 7;}
u64 fixture_echo(void) {return 8;}
u64 fixture_slate(void) {return 9;}
u64 fixture_sky(void) {return 10;}
