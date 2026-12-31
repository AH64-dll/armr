#ifndef ARMR_GFX_COMPRESSED_H
#define ARMR_GFX_COMPRESSED_H
#include <stdint.h>
#include <stddef.h>
#ifdef __cplusplus
extern "C" {
#endif
typedef struct ArmrCompressedCall {
    uint32_t target;
    int32_t level;
    uint32_t format;
    int32_t width,height,depth,x,y,z,border,image_size;
} ArmrCompressedCall;
typedef uint32_t (*ArmrCompressedDriver)(void*,uint32_t,const ArmrCompressedCall*,const uint8_t*,uint64_t,uint32_t);
typedef int32_t (*ArmrCompressedRead)(void*,uint64_t,void*,size_t);
const char* armr_compressed_name_v1(uint32_t);
uint32_t armr_compressed_upload_v1(uint32_t,const uint64_t (*)[11],uint32_t,uint64_t,void*,
    ArmrCompressedDriver,ArmrCompressedRead);
#ifdef __cplusplus
}
static_assert(sizeof(ArmrCompressedCall)==44);
#endif
#endif
