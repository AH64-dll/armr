#pragma once
#include <android/imagedecoder.h>
#include <android/bitmap.h>
#include <android/asset_manager.h>
#include <dlfcn.h>
#include <GLES2/gl2.h>
#include <array>
#include <cstdint>
#include <cstring>
#include <unistd.h>

namespace armr_testgame {
inline void CheckNdkPngAsset(AAssetManager* manager,void(*check)(const char*,bool)){
    auto* a=manager?AAssetManager_open(manager,"catalog/sub/owned-grid.png",AASSET_MODE_RANDOM):nullptr;
    check("ndk-image-opens-real-apk-asset",a!=nullptr);if(!a)return;
    auto create=reinterpret_cast<int(*)(AAsset*,AImageDecoder**)>(dlsym(RTLD_DEFAULT,"AImageDecoder_createFromAAsset"));
    auto decode=reinterpret_cast<int(*)(AImageDecoder*,void*,size_t,size_t)>(dlsym(RTLD_DEFAULT,"AImageDecoder_decodeImage"));
    auto del=reinterpret_cast<void(*)(AImageDecoder*)>(dlsym(RTLD_DEFAULT,"AImageDecoder_delete"));
    AImageDecoder* img=nullptr;std::array<unsigned char,16> pix{};
    const bool ok=create&&decode&&del&&create(a,&img)==0&&img&&decode(img,pix.data(),8,16)==0;
    const unsigned char expected[]={100,50,25,128,0,0,0,0,10,180,70,255,10,20,40,64};
    check("ndk-image-asset-real-decoded-pixels",ok&&!std::memcmp(pix.data(),expected,16));
    if(img&&del)del(img);
    // A baseline colour and a progressive greyscale JPEG, both our own.
    // Values below were obtained separately with libjpeg, not this runtime.
    auto jpeg=[&](const char* path,bool gray) {
        auto* asset=AAssetManager_open(manager,path,AASSET_MODE_RANDOM);
        AImageDecoder* image=nullptr;
        const bool opened=asset&&create&&create(asset,&image)==0&&image;
        auto get_h=reinterpret_cast<const AImageDecoderHeaderInfo*(*)(AImageDecoder*)>(dlsym(RTLD_DEFAULT,"AImageDecoder_getHeaderInfo"));
        auto get_mime=reinterpret_cast<const char*(*)(const AImageDecoderHeaderInfo*)>(dlsym(RTLD_DEFAULT,"AImageDecoderHeaderInfo_getMimeType"));
        const auto* h=opened&&get_h?get_h(image):nullptr;
        const auto* type=h&&get_mime?get_mime(h):nullptr;
        const int width=16,height=gray?8:16, pitch=width*4+4;
        std::array<unsigned char,16*68> rgba{};rgba.fill(0xa5);
        bool good=type&&!std::strcmp(type,"image/jpeg")&&decode&&decode(image,rgba.data(),pitch,pitch*height-4)==0;
        const int sectors[][3]={{194,74,37},{20,178,91},{51,103,189},{221,209,73}};
        for(int y=0;good&&y<height;y++)for(int x=0;x<width;x++) {
            auto* v=&rgba[y*pitch+x*4];int q=(y>=8?2:0)+(x>=8?1:0);
            for(int i=0;i<3;i++){int expected=gray?(x>=8?192:27):sectors[q][i];if(int(v[i])<expected-2||int(v[i])>expected+2)good=false;}
            if(v[3]!=255||rgba[y*pitch+64]!=0xa5||rgba[y*pitch+67]!=0xa5)good=false;
        }
        if(image&&del)del(image);if(asset)AAsset_close(asset);
        return good;
    };
    check("ndk-photo-coded-jpeg-colour-and-padding",jpeg("catalog/sub/postcard.jpg",false));
    check("ndk-photo-progressive-jpeg-luminance",jpeg("catalog/sub/nocturne.jpg",true));
    auto* rotated=AAssetManager_open(manager,"catalog/sub/rotated-postcard.jpg",AASSET_MODE_RANDOM);
    AImageDecoder* turned=nullptr;
    check("ndk-photo-no-wrong-exif-orientation",rotated&&create&&create(rotated,&turned)==-9&&!turned);
    if(turned&&del)del(turned);if(rotated)AAsset_close(rotated);
    // Application continues owning the asset after deleting its decoder.
    unsigned char signature[4]={};
    bool still_owned=AAsset_seek(a,0,SEEK_SET)==0 && AAsset_read(a,signature,4)==4 && !std::memcmp(signature,"\x89PNG",4);
    check("ndk-image-caller-retains-asset",still_owned);AAsset_close(a);
    auto make_fd=reinterpret_cast<int(*)(int,AImageDecoder**)>(dlsym(RTLD_DEFAULT,"AImageDecoder_createFromFd"));
    AAsset* packed=AAssetManager_open(manager,"catalog/sub/fd-image.bin",AASSET_MODE_RANDOM);
    off64_t begin=0,length=0;int fd=packed?AAsset_openFileDescriptor64(packed,&begin,&length):-1;
    if(packed)AAsset_close(packed);
    AImageDecoder* part=nullptr;const bool offset=fd>=0 && length>7 && lseek(fd,begin+7,SEEK_SET)==begin+7;
    const int copy=fd<0?-1:dup(fd);
    const bool opened=make_fd && offset && copy>=0 && make_fd(copy,&part)==0 && part;
    check("ndk-image-mounted-fd-at-current-offset",opened);
    std::array<unsigned char,16> actual{};
    check("ndk-image-fd-decoded-matching-rgba",opened && decode(part,actual.data(),8,16)==0 && !std::memcmp(actual.data(),expected,16));
    if(part)del(part);
    unsigned char magic[4]{};const bool independent=opened && lseek(copy,0,SEEK_CUR)==begin+7 && read(fd,magic,4)==4 && !std::memcmp(magic,"\x89PNG",4) && lseek(copy,0,SEEK_CUR)==begin+11;
    check("ndk-image-fd-source-still-owned-at-same-offset",independent);
    if(copy>=0)close(copy);
    if(fd>=0)close(fd);
    int pipefd[2]={-1,-1};AImageDecoder* invalid=nullptr;
    const bool pipe_ok=pipe(pipefd)==0;
    check("ndk-image-refuses-nonseekable-closed-fd",make_fd && pipe_ok && make_fd(pipefd[0],&invalid)==-5 && make_fd(-1,&invalid)==-5 && !invalid);
    if(pipe_ok){close(pipefd[0]);close(pipefd[1]);}

}
inline void CheckNdkPng(void(*check)(const char*,bool)){
    // Project-authored 2x2 RGBA PNG. Four exact colors; no downloaded art.
    static constexpr unsigned char encoded[]={0x89,0x50,0x4e,0x47,0xd,0xa,0x1a,0xa,0x0,0x0,0x0,0xd,0x49,0x48,0x44,0x52,0x0,0x0,0x0,0x2,0x0,0x0,0x0,0x2,0x8,0x6,0x0,0x0,0x0,0x72,0xb6,0xd,0x24,0x0,0x0,0x0,0x1a,0x49,0x44,0x41,0x54,0x78,0x9c,0x63,0x38,0x91,0x62,0xd4,0xc0,0x10,0xf0,0x9f,0x81,0x81,0x6b,0x8b,0xdb,0x7f,0x8d,0x80,0x5,0xe,0x0,0x3b,0x28,0x6,0x89,0x9,0xd0,0x2f,0x5f,0x0,0x0,0x0,0x0,0x49,0x45,0x4e,0x44,0xae,0x42,0x60,0x82};
    void* lib=dlopen("libjnigraphics.so",RTLD_NOW);
    auto sym=[lib](const char* n){return lib?dlsym(lib,n):nullptr;};
    auto create=reinterpret_cast<int(*)(const void*,size_t,AImageDecoder**)>(sym("AImageDecoder_createFromBuffer"));
    auto del=reinterpret_cast<void(*)(AImageDecoder*)>(sym("AImageDecoder_delete"));
    auto header=reinterpret_cast<const AImageDecoderHeaderInfo*(*)(AImageDecoder*)>(sym("AImageDecoder_getHeaderInfo"));
    using H=int32_t(*)(const AImageDecoderHeaderInfo*);
    auto width=reinterpret_cast<H>(sym("AImageDecoderHeaderInfo_getWidth")),height=reinterpret_cast<H>(sym("AImageDecoderHeaderInfo_getHeight"));
    auto format=reinterpret_cast<H>(sym("AImageDecoderHeaderInfo_getAndroidBitmapFormat")),alpha=reinterpret_cast<H>(sym("AImageDecoderHeaderInfo_getAlphaFlags"));
    auto mime=reinterpret_cast<const char*(*)(const AImageDecoderHeaderInfo*)>(sym("AImageDecoderHeaderInfo_getMimeType"));
    auto stride=reinterpret_cast<size_t(*)(AImageDecoder*)>(sym("AImageDecoder_getMinimumStride"));
    auto setFormat=reinterpret_cast<int(*)(AImageDecoder*,int32_t)>(sym("AImageDecoder_setAndroidBitmapFormat"));
    auto unpremul=reinterpret_cast<int(*)(AImageDecoder*,bool)>(sym("AImageDecoder_setUnpremultipliedRequired"));
    auto decode=reinterpret_cast<int(*)(AImageDecoder*,void*,size_t,size_t)>(sym("AImageDecoder_decodeImage"));
    bool available=lib&&create&&del&&header&&width&&height&&format&&alpha&&mime&&stride&&setFormat&&unpremul&&decode;
    check("ndk-image-scoped-api",available);if(!available){if(lib)dlclose(lib);return;}
    AImageDecoder* img=nullptr;int rc=create(encoded,sizeof(encoded),&img);
    check("ndk-image-decoder-created",rc==0&&img);if(!img){dlclose(lib);return;}
    const auto* meta=header(img);const auto* type=mime(meta);
    check("ndk-image-real-header",meta && type && std::strcmp(type,"image/png")==0 &&
          width(meta)==2 && height(meta)==2 && format(meta)==ANDROID_BITMAP_FORMAT_RGBA_8888 && alpha(meta)==ANDROID_BITMAP_FLAGS_ALPHA_PREMUL && stride(img)==8);
    std::array<unsigned char,24> rgba{};rgba.fill(0xa5);
    bool valid=decode(img,rgba.data(),12,20)==0;
    const unsigned char p0[]={100,50,25,128,0,0,0,0};
    const unsigned char p1[]={10,180,70,255,10,20,40,64};
    check("ndk-image-premul-padded-rows",valid&&!std::memcmp(rgba.data(),p0,8)&&!std::memcmp(rgba.data()+12,p1,8)&&rgba[8]==0xa5&&rgba[11]==0xa5&&rgba[20]==0xa5&&rgba[23]==0xa5);
    const auto previous=rgba;
    check("ndk-image-small-stride-or-length",decode(img,rgba.data(),4,20)==-5&&decode(img,rgba.data(),10,24)==-5&&decode(img,rgba.data(),12,19)==-5&&rgba==previous);
    using Crop = int(*)(AImageDecoder*,ARect);
    auto crop=reinterpret_cast<Crop>(sym("AImageDecoder_setCrop"));
    std::array<unsigned char,16> region;region.fill(0xa5);
    auto kept=[&](){return region[4]==0xa5 && region[7]==0xa5 && region[12]==0xa5 && region[15]==0xa5;};
    const bool right=crop && crop(img,{1,0,2,2})==0 && stride(img)==4 && decode(img,region.data(),8,12)==0 &&
        !std::memcmp(region.data(),p0+4,4)&&!std::memcmp(region.data()+8,p1+4,4)&&kept();
    check("ndk-image-crop-right-column",right);
    const bool rejected=crop && crop(img,{-1,0,1,1})==-5 && crop(img,{0,0,3,2})==-5 && crop(img,{1,1,1,1})==-5 &&
       stride(img)==4 && width(meta)==2 && height(meta)==2;
    check("ndk-image-crop-error-preserves-geometry",rejected);
    const std::array<unsigned char,4> bottom={40,80,160,64};region.fill(0xa5);
    const bool subset=crop && crop(img,{1,1,2,2})==0 && unpremul(img,true)==0 &&
       decode(img,region.data(),4,4)==0 && !std::memcmp(region.data(),bottom.data(),4) && kept();
    check("ndk-image-crop-one-straight-pixel",subset);
    check("ndk-image-crop-reset",crop && crop(img,{0,0,0,0})==0 && stride(img)==8 && width(meta)==2);
    std::array<unsigned char,16> straight{};const unsigned char expected[]={200,100,50,128,0,80,255,0,10,180,70,255,40,80,160,64};
    check("ndk-image-straight-repeat",setFormat(img,ANDROID_BITMAP_FORMAT_RGB_565)==-3&&setFormat(img,ANDROID_BITMAP_FORMAT_RGBA_8888)==0&&unpremul(img,true)==0&&decode(img,straight.data(),8,16)==0&&!std::memcmp(straight.data(),expected,16));
    GLint oldfb=0,oldt=0;glGetIntegerv(GL_FRAMEBUFFER_BINDING,&oldfb);glGetIntegerv(GL_TEXTURE_BINDING_2D,&oldt);
    GLuint fb=0,t=0;glGenTextures(1,&t);glBindTexture(GL_TEXTURE_2D,t);
    glTexParameteri(GL_TEXTURE_2D,GL_TEXTURE_MIN_FILTER,GL_NEAREST);glTexParameteri(GL_TEXTURE_2D,GL_TEXTURE_MAG_FILTER,GL_NEAREST);
    glTexImage2D(GL_TEXTURE_2D,0,GL_RGBA,2,2,0,GL_RGBA,GL_UNSIGNED_BYTE,straight.data());
    glGenFramebuffers(1,&fb);glBindFramebuffer(GL_FRAMEBUFFER,fb);glFramebufferTexture2D(GL_FRAMEBUFFER,GL_COLOR_ATTACHMENT0,GL_TEXTURE_2D,t,0);
    std::array<unsigned char,16> read{};const bool complete=glCheckFramebufferStatus(GL_FRAMEBUFFER)==GL_FRAMEBUFFER_COMPLETE;
    glReadPixels(0,0,2,2,GL_RGBA,GL_UNSIGNED_BYTE,read.data());
    check("ndk-image-real-gles-pixels",complete&&glGetError()==GL_NO_ERROR&&!std::memcmp(read.data(),expected,16));
    if(subset) {
        glTexImage2D(GL_TEXTURE_2D,0,GL_RGBA,1,1,0,GL_RGBA,GL_UNSIGNED_BYTE,region.data());
        std::array<unsigned char,4> pixel{};glReadPixels(0,0,1,1,GL_RGBA,GL_UNSIGNED_BYTE,pixel.data());
        check("ndk-image-crop-sampled-by-gles",glGetError()==GL_NO_ERROR && pixel==bottom);
    } else check("ndk-image-crop-sampled-by-gles",false);
    glBindFramebuffer(GL_FRAMEBUFFER,oldfb);glBindTexture(GL_TEXTURE_2D,oldt);glDeleteFramebuffers(1,&fb);glDeleteTextures(1,&t);
    AImageDecoder* output=nullptr;static const uint8_t notpng[]={0x47,0x49,0x46,0x38,0x39,0x61,0,0};
    check("ndk-image-typed-refusal",create(notpng,sizeof(notpng),&output)==-9 && !output && create(encoded,4,&output)==-1 && !output && create(nullptr,0,&output)==-5 && !output);
    AImageDecoder* failed=img;
    check("ndk-image-failed-buffer-clears-output-handle",create(notpng,sizeof(notpng),&failed)==-9 && !failed);
    del(img);dlclose(lib);
}
}
