#pragma once
#include <stdint.h>
#ifdef __cplusplus
extern "C" {
#endif
/* Native context must be current. The callback is synchronous; v points to
 * exactly four Rust-owned u32 words, valid only during that call. */
enum {
    ARMR_RASTER_BLENDCOLOR = 0,
    ARMR_RASTER_BLENDEQUATION = 1,
    ARMR_RASTER_BLENDEQUATIONSEPARATE = 2,
    ARMR_RASTER_BLENDFUNC = 3,
    ARMR_RASTER_BLENDFUNCSEPARATE = 4,
    ARMR_RASTER_CLEARCOLOR = 5,
    ARMR_RASTER_CLEARDEPTHF = 6,
    ARMR_RASTER_CLEARSTENCIL = 7,
    ARMR_RASTER_COLORMASK = 8,
    ARMR_RASTER_CULLFACE = 9,
    ARMR_RASTER_DEPTHFUNC = 10,
    ARMR_RASTER_DEPTHMASK = 11,
    ARMR_RASTER_DEPTHRANGEF = 12,
    ARMR_RASTER_FRONTFACE = 13,
    ARMR_RASTER_STENCILFUNC = 14,
    ARMR_RASTER_STENCILFUNCSEPARATE = 15,
    ARMR_RASTER_STENCILMASK = 16,
    ARMR_RASTER_STENCILMASKSEPARATE = 17,
    ARMR_RASTER_STENCILOP = 18,
    ARMR_RASTER_STENCILOPSEPARATE = 19,
    ARMR_RASTER_CLEAR = 20,
    ARMR_RASTER_LINEWIDTH = 21,
    ARMR_RASTER_POLYGONOFFSET = 22,
    ARMR_RASTER_SAMPLECOVERAGE = 23,
    ARMR_RASTER_SCISSOR = 24,
    ARMR_RASTER_VIEWPORT = 25,
};
uint32_t armr_raster_count_v1(void);
const char* armr_raster_name_v1(uint32_t op);
uint32_t armr_raster_apply_v1(uint32_t op,const uint64_t x[4],const uint32_t s[4],
                              uint32_t (*issue)(uint32_t,const uint32_t*));
#ifdef __cplusplus
}
#endif
