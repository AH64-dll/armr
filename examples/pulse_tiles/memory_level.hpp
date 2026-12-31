// First-party NDK guest. An in-memory level record chooses the initial palette;
// its local save record is edited and appended using Android libc FILE APIs.
#include <cerrno>
#include <cstdio>
#include <cstring>
static bool load_memory_level(bool& swap) {
    unsigned char level[]={'P','T','1','\n',0,0x51,ARMR_MEMORY_LEVEL,0xab};
    FILE* in=fmemopen(level,sizeof(level),"rb"); if(!in)return false;
    char label[8]{}; unsigned char data[7]={0,0,0,0,0xee,0xee,0xee};
    bool readok=fgets(label,sizeof(label),in) && !strcmp(label,"PT1\n") &&
      ftell(in)==4 && fread(data,1,sizeof(data),in)==4 && feof(in) &&
      data[0]==0 && data[1]==0x51 && data[2]<=1 && data[3]==0xab && data[4]==0xee;
    errno=0;bool fd=fileno(in)==-1&&errno==EBADF;
    bool seek=fseek(in,-2,SEEK_END)==0&&!feof(in)&&fgetc(in)==data[2]&&
        fseek(in,11,SEEK_SET)!=0&&ftell(in)==7;
    if(fclose(in)!=0 || !readok || !fd || !seek)return false;
    char save[12];memset(save,'#',sizeof(save));
    FILE* out=fmemopen(save,10,"w+");if(!out)return false;
    const char stage[3]={'s',static_cast<char>('0'+data[2]),'!'};
    unsigned char round[3]{};
    bool create=save[0]==0 && fwrite(stage,1,3,out)==3 && fflush(out)==0 &&
        save[3]==0 && fseek(out,0,SEEK_SET)==0 && fread(round,1,3,out)==3 &&
        !memcmp(round,stage,3) && fclose(out)==0;
    FILE* ap=fmemopen(save,10,"a+");if(!ap)return false;
    bool append=ftell(ap)==3 && fseek(ap,0,SEEK_SET)==0 &&
        fputc('+',ap)=='+' && fflush(ap)==0 && fclose(ap)==0 &&
        !memcmp(save,stage,3)&&save[3]=='+'&&save[4]==0&&save[10]=='#';
    // Zero extents must not touch their sentinel. A write-only buffer keeps
    // space for its terminator. A separately allocated update stream can seek
    // and read its own bytes without granting a host FD.
    char canary='Z';FILE* zero=fmemopen(&canary,0,"w+");
    bool bounds=zero&&fputc('x',zero)==EOF&&fclose(zero)==0&&canary=='Z';
    char small[5]={'?','?','?','?','Z'}; FILE* shortf=fmemopen(small,4,"w");
    bounds=bounds&&shortf&&fwrite("ABCDE",1,5,shortf)==3&&ferror(shortf)&&
        fclose(shortf)==0&&!memcmp(small,"ABC\0Z",5);
    char exact[5]={'?','?','?','?','Z'}; FILE* full=fmemopen(exact,4,"w+");
    bounds=bounds&&full&&fwrite("XYZ",1,4,full)==4&&fclose(full)==0&&!memcmp(exact,"XYZ\0Z",5);
    char edit[6]={'a','b','c','d',0,'Q'}; FILE* mid=fmemopen(edit,5,"r+");
    bounds=bounds&&mid&&fseek(mid,1,SEEK_SET)==0&&fputc('Z',mid)=='Z'&&fclose(mid)==0&&!memcmp(edit,"aZcd\0Q",6);
    FILE* owned=fmemopen(nullptr,16,"w+");char back[3]{};
    bool own=owned&&fwrite(stage,1,3,owned)==3&&fseek(owned,0,SEEK_SET)==0&&
        fread(back,1,3,owned)==3&& !memcmp(stage,back,3)&&fclose(owned)==0;
    swap=data[2]!=0;
    __android_log_print(ANDROID_LOG_INFO,"MEMLEVEL","palette=%d binary=%d no_fd=%d seek=%d save=%d append=%d bounds=%d owned=%d",
        swap,readok,fd,seek,create,append,bounds,own);
    return create&&append&&bounds&&own;
}
