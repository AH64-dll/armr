#include "pattern.h"
#include <stdio.h>
#include <string.h>
int main(void) {
    uint8_t pixels[3*5*4]; const uint8_t yellow[]={245,226,74,255},purple[]={199,52,160,255};
    for (unsigned phase=0;phase<2;++phase){
        memset(pixels,0x6b,sizeof pixels);
        if (!armr_fixture_draw(pixels,4,3,5,phase) || memcmp(pixels,yellow,4) ||
            memcmp(pixels+4*(2*5+3),purple,4)) return 1;
        const uint8_t expected[4]={phase?201:22,phase?85:84,phase?38:151,255};
        if(memcmp(pixels+4*(5+2),expected,4)) return 1;
        for (size_t y=0;y<3;++y) for(size_t j=0;j<4;++j) if(pixels[4*(y*5+4)+j]!=0x6b) return 1;
    }
    if(armr_fixture_draw(pixels,4,3,2,0)) return 1;
    puts("PASS synthetic CPU RGBA oracle: both phases, orientation, padding, invalid stride");
}
