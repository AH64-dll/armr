#ifndef ARMR_FIXTURE_PATTERN_H
#define ARMR_FIXTURE_PATTERN_H
#include <stddef.h>
#include <stdint.h>
/* Exact bytes specified as RGBA, independent of host endianness; preserve row padding.
 * Render two corner markers so a swap or upside-down surface cannot look successful. */
static inline int armr_fixture_draw(uint8_t *pixels, int width, int height, int stride, unsigned phase) {
    if (!pixels || width < 2 || height < 2 || width > 16384 || height > 16384 || stride < width ||
        (size_t)stride > SIZE_MAX / 4u / (size_t)height) return 0;
    for (int y=0; y<height; ++y) {
        uint8_t *row=pixels+4u*(size_t)stride*(size_t)y;
        for (int x=0; x<width; ++x) {
            uint8_t r=phase ? 201 : 22, g=phase ? 85 : 84, b=phase ? 38 : 151;
            if (x < (width+3)/4 && y < (height+3)/4) {r=245;g=226;b=74;}
            else if (x >= width-(width+3)/4 && y >= height-(height+3)/4) {r=199;g=52;b=160;}
            row[4*x]=r; row[4*x+1]=g; row[4*x+2]=b; row[4*x+3]=255;
        }
    }
    return 1;
}
#endif
