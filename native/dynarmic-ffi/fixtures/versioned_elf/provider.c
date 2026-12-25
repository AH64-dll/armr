/* Original two-version ABI provider. Default and historical values differ. */
unsigned long version_1(void){return 11;}
unsigned long version_2(void){return 31;}
__asm__(".symver version_1,contract_value@ARMR_1");
__asm__(".symver version_2,contract_value@@ARMR_2");
