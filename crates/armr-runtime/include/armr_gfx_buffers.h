#ifndef ARMR_GFX_BUFFERS_H
#define ARMR_GFX_BUFFERS_H
#include <stddef.h>
#include <stdint.h>
#ifdef __cplusplus
extern "C" {
#endif
enum {
    ARMR_BUF_GEN=0,ARMR_BUF_DELETE=1,ARMR_BUF_IS=2,ARMR_BUF_BIND=3,
    ARMR_BUF_DATA=4,ARMR_BUF_SUB_DATA=5,ARMR_BUF_STORAGE=6,ARMR_BUF_COPY=7,
    ARMR_BUF_BIND_BASE=8,ARMR_BUF_BIND_RANGE=9
};
#define ARMR_BUF_BAD_MEMORY UINT32_MAX
typedef struct ArmrGlBuffers ArmrGlBuffers;
typedef struct ArmrBoundBuffer {uint32_t name,mapped;uint64_t capacity;} ArmrBoundBuffer;
typedef uint32_t (*ArmrBufferDriver)(void*,uint32_t,const uint64_t*,void*,uint64_t*);
typedef int32_t (*ArmrBufferRead)(void*,uint64_t,void*,size_t);
typedef int32_t (*ArmrBufferWrite)(void*,uint64_t,const void*,size_t);
typedef uint32_t (*ArmrBufferCurrent)(void*,uint32_t,ArmrBoundBuffer*);
typedef void (*ArmrBufferRetire)(void*,uint32_t);
ArmrGlBuffers* armr_gl_buffers_new_v1(void);
void armr_gl_buffers_drop_v1(ArmrGlBuffers*);
void armr_gl_buffers_forget_v1(ArmrGlBuffers*);
int32_t armr_gl_buffer_has_v1(const ArmrGlBuffers*,uint32_t);
const char* armr_gl_buffer_name_v1(uint32_t);
uint32_t armr_gl_buffer_dispatch_v1(ArmrGlBuffers*,uint32_t,const uint64_t*,uint64_t*,void*,
    ArmrBufferDriver,ArmrBufferRead,ArmrBufferWrite,ArmrBufferCurrent,ArmrBufferRetire);
#ifdef __cplusplus
}
#endif
#endif
