#ifndef ARMR_GFX_TEXTURE_H
#define ARMR_GFX_TEXTURE_H
#include <stddef.h>
#include <stdint.h>
#ifdef __cplusplus
extern "C" {
#endif
enum {
    ARMR_TEXTURE_GEN=0,ARMR_TEXTURE_DELETE=1,ARMR_TEXTURE_BIND=2,ARMR_TEXTURE_IS=3,
    ARMR_TEXTURE_I=4,ARMR_TEXTURE_F=5,ARMR_TEXTURE_IV=6,ARMR_TEXTURE_FV=7,
    ARMR_TEXTURE_GET_IV=8,ARMR_TEXTURE_GET_FV=9,ARMR_TEXTURE_IIV=10,ARMR_TEXTURE_IUIV=11,
    ARMR_TEXTURE_GET_IIV=12,ARMR_TEXTURE_GET_IUIV=13
};
#define ARMR_TEXTURE_BAD_MEMORY UINT32_MAX
typedef struct ArmrTextures ArmrTextures;
typedef uint32_t (*ArmrTextureDriver)(void*,uint32_t,const uint32_t*,void*);
typedef int32_t (*ArmrTextureRead)(void*,uint64_t,void*,size_t);
typedef int32_t (*ArmrTextureWrite)(void*,uint64_t,const void*,size_t);
ArmrTextures* armr_textures_new_v1(void);
void armr_textures_drop_v1(ArmrTextures*);
int32_t armr_texture_has_v1(const ArmrTextures*,uint32_t);
size_t armr_texture_count_v1(const ArmrTextures*);
size_t armr_texture_copy_v1(const ArmrTextures*,uint32_t*,size_t);
void armr_texture_forget_v1(ArmrTextures*);
const char* armr_texture_name_v1(uint32_t);
uint32_t armr_texture_dispatch_v1(ArmrTextures*,uint32_t,const uint64_t*,uint64_t,uint64_t*,void*,
    ArmrTextureDriver,ArmrTextureRead,ArmrTextureWrite);
#ifdef __cplusplus
}
#endif
#endif
