// Project-owned NDK fixture: status protocol without a remote service.
#pragma once
#include <android/binder_status.h>
#include <android/binder_parcel.h>
#include <cstring>
struct ScopedResult {
    AStatus* value;
    ~ScopedResult(){AStatus_delete(value);}
    bool is(bool ok,int ex,int detail,int transport,const char* message) const{
        return value && AStatus_isOk(value)==ok && AStatus_getExceptionCode(value)==ex &&
            AStatus_getServiceSpecificError(value)==detail && AStatus_getStatus(value)==transport &&
            AStatus_getMessage(value) && !std::strcmp(AStatus_getMessage(value),message);
    }
};
static bool result_headers(){
    ScopedResult ok{AStatus_newOk()}, invalid{AStatus_fromExceptionCode(EX_ILLEGAL_ARGUMENT)},
       policy{AStatus_fromExceptionCodeWithMessage(EX_SECURITY,"denied")}, zero{AStatus_fromServiceSpecificError(0)},
       dead{AStatus_fromStatus(STATUS_DEAD_OBJECT)}, strange{AStatus_fromStatus(913)},
       unknown{AStatus_fromExceptionCode(913)};
    char original[]="ح🎮";ScopedResult service{AStatus_fromServiceSpecificErrorWithMessage(-401,original)};original[0]='Z';
    if(!ok.is(true,0,0,0,"")||!invalid.is(false,-3,0,0,"")||!policy.is(false,-1,0,0,"denied")||
       !zero.is(false,EX_SERVICE_SPECIFIC,0,0,"")||!dead.is(false,EX_TRANSACTION_FAILED,0,STATUS_DEAD_OBJECT,"")||
       !strange.is(false,EX_TRANSACTION_FAILED,0,STATUS_UNKNOWN_ERROR,"")||
       !unknown.is(false,EX_TRANSACTION_FAILED,0,STATUS_FAILED_TRANSACTION,"")||
       !service.is(false,EX_SERVICE_SPECIFIC,-401,0,"ح🎮")) return false;
    struct ParcelOwner { AParcel* p;~ParcelOwner(){AParcel_delete(p);} } wire{AParcel_create()};
    if(!wire.p) return false;
    if(AParcel_writeStatusHeader(wire.p,dead.value)!=STATUS_DEAD_OBJECT||AParcel_getDataSize(wire.p)!=0||
       AParcel_writeStatusHeader(wire.p,ok.value)||AParcel_writeStatusHeader(wire.p,service.value)||
       AParcel_writeInt32(wire.p,0x7245)||AParcel_getDataSize(wire.p)!=32||AParcel_setDataPosition(wire.p,0))return false;
    // Independent scalar/UTF16LE word oracle, not merely codec writer->reader symmetry.
    const int32_t words[]={EX_NONE,EX_SERVICE_SPECIFIC,3,static_cast<int32_t>(0xd83c062dU),0x0000dfae,0,-401,0x7245};
    for(int32_t want:words){int32_t got=0;if(AParcel_readInt32(wire.p,&got)||got!=want)return false;}
    if(AParcel_setDataPosition(wire.p,0))return false;
    ScopedResult first{nullptr}, second{nullptr};
    if(AParcel_readStatusHeader(wire.p,&first.value)||AParcel_readStatusHeader(wire.p,&second.value)||
       !first.is(true,EX_NONE,0,0,"")||!second.is(false,EX_SERVICE_SPECIFIC,-401,0,"ح🎮"))return false;
    int32_t end=0; if(AParcel_readInt32(wire.p,&end)||end!=0x7245)return false;
    AStatus* untouched=ok.value;
    if(AParcel_readStatusHeader(wire.p,&untouched)==STATUS_OK||untouched!=ok.value)return false;
    __android_log_print(ANDROID_LOG_INFO,"PARCEL","NDK AIDL status PASS: 8 results; Unicode service failure -401; exact 8 wire words; dead transport wrote no bytes; failed read kept caller output");
    return true;
}
