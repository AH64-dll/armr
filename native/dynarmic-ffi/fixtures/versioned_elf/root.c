extern unsigned long old_value(void);
extern unsigned long contract_value(void);
__asm__(".symver old_value,contract_value@ARMR_1");
unsigned long version_fixture(void){return old_value()*100+contract_value();}
