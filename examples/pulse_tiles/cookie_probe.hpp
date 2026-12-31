// Self-authored Android guest: treats a tiny memory buffer as a stdio FILE.
// No host paths, network, or substitute picture is involved.
#include <cstdio>
#include <cerrno>
#include <cstring>
#include <algorithm>
#include <ctime>
#include <cstdint>
#include <android/log.h>
struct TestCookie {
    char buffer[16]{};
    int at=0,end=0,close_count=0,reads=0,writes=0,seeks=0;
    FILE* own=nullptr;bool nested_rejected=false,write_reentry_rejected=false,malformed=false;
};
static int cookie_read(void* raw,char* to,int size){
    auto& c=*static_cast<TestCookie*>(raw);++c.reads;
    if(c.malformed)return size+1;
    if(!c.nested_rejected && c.own){errno=0;const auto r=fileno(c.own);
        c.nested_rejected=r==-1 && errno==EDEADLK;}
    const int n=std::min({2,size,c.end-c.at});std::memcpy(to,c.buffer+c.at,n);c.at+=n;return n;
}
static int cookie_write(void* raw,const char* from,int size){
    auto& c=*static_cast<TestCookie*>(raw);++c.writes;
    if(!c.write_reentry_rejected && c.own){errno=0;const auto r=fileno(c.own);
        c.write_reentry_rejected=r==-1 && errno==EDEADLK;}
    const int n=std::min({2,size,16-c.at});std::memcpy(c.buffer+c.at,from,n);c.at+=n;c.end=std::max(c.end,c.at);return n;
}
static fpos_t cookie_seek(void* raw,fpos_t offset,int whence){
    auto& c=*static_cast<TestCookie*>(raw);++c.seeks;const int base=whence==SEEK_SET?0:whence==SEEK_CUR?c.at:c.end;
    if(offset<-base||offset>16-base)return -1;c.at=base+static_cast<int>(offset);return c.at;
}
static int cookie_close(void* raw){++static_cast<TestCookie*>(raw)->close_count;return 0;}
// One fread must keep short guest callbacks in order. Validate every byte;
// measure only that Android fread (not APK startup, display, or game FPS).
struct ChunkReader { int position=0, calls=0, direct=0; unsigned char* destination=nullptr; };
static int chunk_read(void* raw,char* dest,int n) {
    auto& r=*static_cast<ChunkReader*>(raw);
    if (r.position==4096) return 0;
    ++r.calls;
    if(reinterpret_cast<unsigned char*>(dest)==r.destination+r.position) ++r.direct;
    const int take=std::min({n,32,4096-r.position});
    for(int i=0;i<take;++i) dest[i]=static_cast<char>(((r.position+i)*37+11)&255);
    r.position+=take; return take;
}
static bool measured_cookie_read() {
    ChunkReader reader;
    FILE* f=funopen(&reader,&chunk_read,nullptr,nullptr,nullptr);
    if(!f)return false;
    unsigned char data[4096]; reader.destination=data;
    timespec begin{},end{};
    bool clock_ok=clock_gettime(CLOCK_MONOTONIC,&begin)==0;
    const auto got=fread(data,1,sizeof(data),f);
    clock_ok=clock_ok && clock_gettime(CLOCK_MONOTONIC,&end)==0;
    bool ok=got==sizeof(data) && reader.position==4096 && reader.calls==128;
    uint32_t hash=2166136261u;
    for(size_t i=0;i<got;++i){ok=ok&&data[i]==((i*37+11)&255);hash=(hash^data[i])*16777619u;}
    const long long micros=(end.tv_sec-begin.tv_sec)*1000000LL+(end.tv_nsec-begin.tv_nsec)/1000;
    ok=ok && fclose(f)==0 && clock_ok;
    __android_log_print(ANDROID_LOG_INFO,"CHUNKREAD","bytes=%d calls=%d hash=%u micros=%lld ok=%d direct=%d",(int)got,reader.calls,hash,micros,ok,reader.direct);
    return ok;
}
static bool run_cookie_probe(){
    TestCookie c;FILE* f=funopen(&c,&cookie_read,&cookie_write,&cookie_seek,&cookie_close);if(!f)return false;c.own=f;
    const bool sent=std::fwrite("abcd",1,4,f)==4&&std::ftell(f)==4&&std::fseek(f,0,SEEK_SET)==0;
    char data[5]{};const bool received=std::fread(data,1,4,f)==4&&!std::memcmp(data,"abcd",4);
    const bool end=std::fgetc(f)==EOF&&std::feof(f)&&!std::ferror(f);
    errno=0;const bool no_fd=fileno(f)==-1&&errno==EBADF;
    const bool closed=std::fclose(f)==0&&c.close_count==1;
    TestCookie bad;bad.malformed=true;FILE* b=funopen(&bad,&cookie_read,nullptr,nullptr,&cookie_close);if(!b)return false;
    char guard='z';const bool rejected=std::fread(&guard,1,1,b)==0&&std::ferror(b)&&guard=='z'&&std::fclose(b)==0&&bad.close_count==1;
    __android_log_print(ANDROID_LOG_INFO,"COOKIE","write=%d seek=%d read=%d end=%d nofd=%d nested=%d write_guard=%d close=%d malformed=%d",sent,c.seeks,received,end,no_fd,c.nested_rejected,c.write_reentry_rejected,closed,rejected);
    return measured_cookie_read()&&sent&&received&&end&&no_fd&&c.nested_rejected&&c.write_reentry_rejected&&closed&&rejected;
}
