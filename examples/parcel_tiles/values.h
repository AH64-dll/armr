// Use the stock NDK's own C++ AIDL allocator callbacks, not host stand-ins.
#include <android/binder_parcel_utils.h>
#include <array>
#include <optional>
#include <vector>
#include <string>
namespace records {
struct Cursor {AParcel *p;int32_t n=-2,position=-1;int32_t out[3]{};};
static bool own(void* ctx,int32_t n,int32_t** out){
 auto* c=static_cast<Cursor*>(ctx);c->n=n;c->position=AParcel_getDataPosition(c->p);
 if(n!=3)return false;*out=c->out;return true;
}
static bool reject_string(void*,int32_t,char**){return false;}
static bool reject_bytes(void*,int32_t,int8_t**){return false;}
static bool unpack(bool* lit){
 AParcel* p=AParcel_create();if(!p||!lit)return false;
 struct Owner{AParcel* p;~Owner(){AParcel_delete(p);}} owner{p};
 const std::string label=std::string("مدار 🌙")+std::string("\0north",6);
 const std::vector<uint8_t> memo{0,215,15,255,0};const std::vector<int32_t> palette{30,-42,917};
 const std::vector<int64_t> path{INT64_C(0x102030405060708),-815};const std::vector<float> gain{-0.0f,2.5f};
 const std::vector<uint32_t> tint{0xee89bac5U};const std::vector<uint64_t> depth{0xffff000000000023ULL};
 const std::vector<double> phase{0.125,-153.5};std::optional<std::string> absent;std::optional<std::vector<int32_t>> optional;
 if(ndk::AParcel_writeString(p,label)||ndk::AParcel_writeVector(p,memo)||ndk::AParcel_writeVector(p,palette)||
    ndk::AParcel_writeVector(p,path)||ndk::AParcel_writeVector(p,gain)||ndk::AParcel_writeVector(p,tint)||
    ndk::AParcel_writeVector(p,depth)||ndk::AParcel_writeVector(p,phase)||ndk::AParcel_writeVector(p,std::vector<bool>{true,false,true,false,true})||ndk::AParcel_writeVector(p,std::vector<char16_t>{0x0628,0xd83c,0xdf19})||ndk::AParcel_writeString(p,absent)||
    ndk::AParcel_writeString(p,std::string())||ndk::AParcel_writeVector(p,optional)||ndk::AParcel_writeVector(p,std::vector<int32_t>())||
    AParcel_setDataPosition(p,0))return false;
 std::string name;std::vector<uint8_t> b;std::vector<int32_t> i;std::vector<int64_t> l;std::vector<float> f;
 std::vector<uint32_t> u;std::vector<uint64_t> q;std::vector<double> d;
 if(ndk::AParcel_readString(p,&name)||name!=label||ndk::AParcel_readVector(p,&b)||b!=memo)return false;
 const int pos=AParcel_getDataPosition(p);Cursor cur{p};
 if(AParcel_readInt32Array(p,&cur,own)||cur.n!=3||cur.position!=pos+4||std::memcmp(cur.out,palette.data(),12)||
    AParcel_setDataPosition(p,pos)||ndk::AParcel_readVector(p,&i)||i!=palette||ndk::AParcel_readVector(p,&l)||l!=path||
    ndk::AParcel_readVector(p,&f)||f.size()!=2||std::memcmp(f.data(),gain.data(),8)||
    ndk::AParcel_readVector(p,&u)||u!=tint||ndk::AParcel_readVector(p,&q)||q!=depth||ndk::AParcel_readVector(p,&d)||d!=phase)return false;
 std::vector<bool> flags;std::vector<char16_t> marks;
 if(ndk::AParcel_readVector(p,&flags)||flags!=std::vector<bool>({true,false,true,false,true})||ndk::AParcel_readVector(p,&marks)||marks!=std::vector<char16_t>({0x0628,0xd83c,0xdf19}))return false;
 const int nullable=AParcel_getDataPosition(p);
 absent="prior";optional=std::vector<int32_t>{555};
 if(ndk::AParcel_readString(p,&absent)||absent||ndk::AParcel_readString(p,&absent)||!absent||!absent->empty()||
    ndk::AParcel_readVector(p,&optional)||optional||ndk::AParcel_readVector(p,&optional)||!optional||!optional->empty()||
    AParcel_getDataPosition(p)!=AParcel_getDataSize(p))return false;
 if(AParcel_setDataPosition(p,nullable)||AParcel_readString(p,nullptr,reject_string)!=STATUS_UNEXPECTED_NULL||
    AParcel_setDataPosition(p,0)||AParcel_readString(p,nullptr,reject_string)!=STATUS_NO_MEMORY||
    AParcel_readByteArray(p,nullptr,reject_bytes)!=STATUS_NO_MEMORY)return false;
 *lit=i[2]==917;
 __android_log_print(ANDROID_LOG_INFO,"PARCEL","reopened Arabic/emoji+embedded NUL and 9 typed vectors; null distinct from empty; allocator reentered at pos=%d; palette=%d",cur.position,i[2]);
 return true;
}
}
