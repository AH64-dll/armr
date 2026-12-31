// Independent smoke for the optional owned-CPU ABI. All guest bytes below are ours.
// The 4th instruction reads the original CNTVCT instruction as ordinary data.
#include "../../native/dynarmic-ffi/include/armr_owned.h"
#include <cstdint>
#include <cstdio>
#include <cstring>
#include <array>
#include <algorithm>
namespace {
std::array<uint32_t,5> code={0xd53be000,0xd53be041,0xd53be022,0xb9400083,0xd4000001};
uint32_t read(void*,uint32_t,uint64_t a,uint8_t* out,uint32_t n){
 if(a<0x1000 || a-0x1000>sizeof code || n>sizeof code-(a-0x1000))return 2;
 std::memcpy(out,reinterpret_cast<const uint8_t*>(code.data())+a-0x1000,n);return 0;
}
uint32_t write(void*,uint64_t,const uint8_t*,uint32_t){return 2;}
uint32_t cas(void*,uint64_t,const uint8_t*,const uint8_t*,uint32_t){return 2;}
uint32_t cancelled(void*){return 0;}
uint64_t counter(void*){return 123456789;}
}
int main(){
 armr_callbacks_v1 cb{1,sizeof cb,&code,read,write,cas,cancelled,counter};
 armr_owned_cpu* cpu=armr_owned_create_v1(&cb);if(!cpu)return 1;
 armr_regs_v1 regs{};regs.pc=0x1000;regs.sp=0x10000;regs.x[4]=0x1004;armr_exit_v1 ex{};
 auto status=armr_owned_run_v1(cpu,&regs,100,1,&ex);
 armr_owned_destroy_v1(cpu);
 std::printf("status=%u reason=%u hz=%llu virtual=%llu physical=%llu instruction_data=0x%08llx\n",status,ex.reason,(unsigned long long)regs.x[0],(unsigned long long)regs.x[1],(unsigned long long)regs.x[2],(unsigned long long)regs.x[3]);
 return !(status==0 && ex.reason==ARMR_EXIT_SVC && regs.x[0]==1000000000 && regs.x[1]==123456789 && regs.x[2]==123456789 && regs.x[3]==code[1]);
}
