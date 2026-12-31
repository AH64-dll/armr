// First-party API-33 data-only use. The bytes are user data, not a Binder object.
#include <cstdio>
#include <cerrno>
static bool wire_record(const char* files){
  if(!files)return false;
  char path[512];const int path_n=std::snprintf(path,sizeof path,"%s/parcel-record.bin",files);
  if(path_n<=0||static_cast<size_t>(path_n)>=sizeof path)return false;
  AParcel* p=AParcel_create();AParcel* old=AParcel_create();if(!p||!old){if(p)AParcel_delete(p);if(old)AParcel_delete(old);return false;}
  struct Owner{AParcel* p;AParcel* old;~Owner(){AParcel_delete(p);AParcel_delete(old);}} both{p,old};
  // Android writes a count of UTF16 code units, LE units, a terminator,
  // and 4-byte padding. This golden value does not call any ARMR encoder.
  const uint8_t expected[]={5,0,0,0,0x45,0x06,0x48,0x06,0x2c,0x06,0x3c,0xd8,0x0a,0xdf,0,0,
    6,0,0,0,0,0xdf,0xff,0x35,0,0x9a,0,0,255,255,255,255,
    0,0,0,0,0,0,0,0,255,255,255,255,0,0,0,0};
  const char* text="موج🌊";const int8_t bytes[]={0,-33,-1,53,0,-102};constexpr size_t n=sizeof expected;
  uint8_t record[n+4]{};int32_t previous=0;
  if(FILE* f=std::fopen(path,"rb")){const size_t got=std::fread(record,1,sizeof record,f);const int more=std::fgetc(f);std::fclose(f);
    if(got!=sizeof record||more!=EOF||std::memcmp(record,expected,n)!=0||
       AParcel_unmarshal(old,record,sizeof record)||AParcel_getDataPosition(old)!=static_cast<int>(sizeof record)||
       AParcel_setDataPosition(old,n)||AParcel_readInt32(old,&previous)||previous<1||previous>=1000000)return false;
    // Restore through Android's actual AIDL helpers after a process restart,
    // not by treating our golden wire bytes as application fields.
    std::string savedName;std::vector<uint8_t> savedBytes;
    std::optional<std::string> firstName="prior",secondName=std::nullopt;
    std::optional<std::vector<uint8_t>> firstBytes=std::vector<uint8_t>{8},secondBytes;
    if(AParcel_setDataPosition(old,0)||ndk::AParcel_readString(old,&savedName)||savedName!=text||
       ndk::AParcel_readVector(old,&savedBytes)||savedBytes!=std::vector<uint8_t>({0,223,255,53,0,154})||
       ndk::AParcel_readString(old,&firstName)||firstName||ndk::AParcel_readString(old,&secondName)||!secondName||!secondName->empty()||
       ndk::AParcel_readVector(old,&firstBytes)||firstBytes||ndk::AParcel_readVector(old,&secondBytes)||!secondBytes||!secondBytes->empty()||
       AParcel_getDataPosition(old)!=n)return false;
    __android_log_print(ANDROID_LOG_INFO,"WIRE","restored persisted AIDL fields from previous process: name=%s bytes=%u level=%d",savedName.c_str(),static_cast<unsigned>(savedBytes.size()),previous);
  }else if(errno!=ENOENT)return false;
  if(AParcel_writeString(p,text,static_cast<int>(std::strlen(text)))||AParcel_writeByteArray(p,bytes,6)||
     AParcel_writeString(p,nullptr,-1)||AParcel_writeString(p,"",0)||AParcel_writeByteArray(p,nullptr,-1)||AParcel_writeByteArray(p,nullptr,0)||
     AParcel_writeInt32(p,previous+1)||AParcel_getDataSize(p)!=static_cast<int>(sizeof record))return false;
  uint8_t part[12]{};
  if(AParcel_marshal(p,record,0,sizeof record)||std::memcmp(record,expected,n)!=0||
     AParcel_marshal(p,part,4,sizeof part)||std::memcmp(part,expected+4,sizeof part)!=0||
     AParcel_getDataPosition(p)!=static_cast<int>(sizeof record))return false;
  char stage[530];const int m=std::snprintf(stage,sizeof stage,"%s.write",path);if(m<=0||static_cast<size_t>(m)>=sizeof stage)return false;
  FILE* f=std::fopen(stage,"wb");if(!f)return false;
  const bool wrote=std::fwrite(record,1,sizeof record,f)==sizeof record;const bool closed=std::fclose(f)==0;
  if(!wrote||!closed||std::rename(stage,path)!=0)return false;
  __android_log_print(ANDROID_LOG_INFO,"WIRE","saved Unicode parcel previous=%d current=%d bytes=%u exact_UTF16_and_padding=1",previous,previous+1,static_cast<unsigned>(sizeof record));
  return true;
}
