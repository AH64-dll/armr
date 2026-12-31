#ifndef ARMR_GFX_DRAW_BUFFER_H
#define ARMR_GFX_DRAW_BUFFER_H
#include <stddef.h>
#include <stdint.h>
#ifdef __cplusplus
extern "C" {
#endif
enum {
    ARMR_DRAW_COLOR_MASK=0, ARMR_DRAW_ENABLE=1, ARMR_DRAW_DISABLE=2, ARMR_DRAW_IS_ENABLED=3,
    ARMR_DRAW_EQUATION=4, ARMR_DRAW_EQUATION_SEPARATE=5, ARMR_DRAW_FUNC=6, ARMR_DRAW_FUNC_SEPARATE=7,
    ARMR_DRAW_CLEAR_F=8, ARMR_DRAW_CLEAR_I=9, ARMR_DRAW_CLEAR_UI=10, ARMR_DRAW_CLEAR_FI=11,
    ARMR_DRAW_BUFFERS=12, ARMR_DRAW_READ_BUFFER=13
};
#define ARMR_DRAW_BAD_MEMORY UINT32_MAX
typedef int32_t (*ArmrDrawRead)(void*,uint64_t,void*,size_t);
typedef uint32_t (*ArmrDrawDriver)(uint32_t,const uint32_t*,const uint32_t*,uint32_t*);
const char* armr_draw_buffer_name_v1(uint32_t);
uint32_t armr_draw_buffer_minor_v1(uint32_t);
uint32_t armr_draw_buffer_dispatch_v1(uint32_t,const uint64_t*,uint64_t,uint32_t,
    uint64_t*,void*,ArmrDrawRead,ArmrDrawDriver);
#ifdef __cplusplus
}
#endif
#endif
