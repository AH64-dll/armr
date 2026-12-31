// First-party positive conformance example for data-only Android NDK parcels.
// No remote service, Google credentials, device identity, or Binder FD is used.
#include <android/binder_parcel.h>
#include <cstring>
#include <stdint.h>
#include "status_result.h"
#if defined(ARMR_REQUIRE_REMOTE_BINDER)
#include <android/binder_ibinder.h>
#endif
static bool parcel_roundtrip() {
#if defined(ARMR_REQUIRE_REMOTE_BINDER)
  // Link, but do not call or manufacture a Binder handle. The current passive
  // backend must refuse an app requiring a real remote-object API.
  auto* volatile required_symbol=&AIBinder_ping;
  if(required_symbol==nullptr)return false;
#endif
  if(!result_headers()) return false;
  AParcel* a=AParcel_create();AParcel* b=AParcel_create();
  if(!a||!b){if(a)AParcel_delete(a);if(b)AParcel_delete(b);return false;}
  struct Owner{AParcel* a;AParcel* b;~Owner(){AParcel_delete(a);AParcel_delete(b);}} both{a,b};
  constexpr int32_t a32=-1234567;constexpr int64_t a64=INT64_C(0x1234567801234567);
  if(AParcel_getDataPosition(a)!=0||AParcel_getDataSize(a)!=0||
     AParcel_writeInt32(a,a32)||AParcel_writeInt64(a,a64)||AParcel_writeBool(a,true)||
     AParcel_writeChar(a,u'ñ')||AParcel_writeByte(a,-7)||AParcel_writeFloat(a,-0.0f)||AParcel_writeDouble(a,3.125))return false;
  const int32_t len=AParcel_getDataSize(a);if(len!=36||AParcel_getDataPosition(a)!=len)return false;
  // User data is app-local, not a Binder transaction or a Google response.
  if(AParcel_appendFrom(a,b,0,len)||AParcel_getDataPosition(b)!=len||AParcel_setDataPosition(b,0))return false;
  int32_t i=0;int64_t l=0;bool flag=false;char16_t letter=0;int8_t byte=0;float f=5.0f;double d=0;uint32_t bits=0;
  if(AParcel_readInt32(b,&i)||AParcel_readInt64(b,&l)||AParcel_readBool(b,&flag)||
     AParcel_readChar(b,&letter)||AParcel_readByte(b,&byte)||AParcel_readFloat(b,&f)||AParcel_readDouble(b,&d))return false;
  std::memcpy(&bits,&f,4);
  if(i!=a32||l!=a64||!flag||letter!=u'ñ'||byte!=-7||bits!=0x80000000||d!=3.125||
     AParcel_readInt32(b,&i)!=STATUS_NOT_ENOUGH_DATA||AParcel_getDataPosition(b)!=len)return false;
  if(AParcel_setDataPosition(b,0)||AParcel_writeInt32(b,23)||AParcel_getDataSize(b)!=len||
     AParcel_setDataPosition(a,0)||AParcel_readInt32(a,&i)||i!=a32||
     AParcel_setDataPosition(b,0)||AParcel_readInt32(b,&i)||i!=23||
     AParcel_setDataPosition(b,-1)!=STATUS_BAD_VALUE||AParcel_getDataPosition(b)!=4)return false;
  __android_log_print(ANDROID_LOG_INFO,"PARCEL","real NDK scalar/copy/EOF/overwrite PASS: bytes=%d signed-int=%d int64-high=%x neg-zero-bits=%08x",len,a32,static_cast<unsigned>(a64>>32),bits);
  return true;
}
