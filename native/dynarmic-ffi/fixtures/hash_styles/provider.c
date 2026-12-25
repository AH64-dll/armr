/* Original fixture. Same public symbol, two actual ELF versions. */
typedef __UINT64_TYPE__ u64;
volatile u64 dep_values[] = {5, 9, 13};
u64 transform_one(u64 v) { return v + 100; }
u64 transform_two(u64 v) { return v + 200; }
__asm__(".symver transform_one,transform@ARMR_1");
__asm__(".symver transform_two,transform@@ARMR_2");
