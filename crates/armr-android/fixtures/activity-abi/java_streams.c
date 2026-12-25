/* MIT: source-owned NativeActivity Java byte stream diagnostic. */
#include <android/native_activity.h>
#include <stdint.h>
#include <stdlib.h>
typedef const void *const *Table;
#define FN(type,obj,n) ((type)((*(const Table *)(obj))[n]))
typedef void*(*Find)(void*,const char*);
typedef void*(*ID)(void*,void*,const char*,const char*);
typedef void*(*Obj)(void*,void*,void*,...);
typedef void*(*ObjV)(void*,void*,void*,__builtin_va_list);
typedef void*(*ObjA)(void*,void*,void*,const uint64_t*);
typedef int(*Int)(void*,void*,void*,...);
typedef int(*IntV)(void*,void*,void*,__builtin_va_list);
typedef int(*IntA)(void*,void*,void*,const uint64_t*);
typedef int64_t(*Long)(void*,void*,void*,...);
typedef int64_t(*LongV)(void*,void*,void*,__builtin_va_list);
typedef int64_t(*LongA)(void*,void*,void*,const uint64_t*);
typedef void(*Void)(void*,void*,void*,...);
typedef void(*VoidV)(void*,void*,void*,__builtin_va_list);
typedef void(*VoidA)(void*,void*,void*,const uint64_t*);
typedef void*(*Ref)(void*,void*);
typedef void*(*String)(void*,const char*);
typedef void*(*NewString)(void*,const unsigned short*,int);
typedef void*(*Pending)(void*);
typedef void(*Clear)(void*);
typedef unsigned char(*Both)(void*,void*,void*);
typedef void*(*NewArray)(void*,int);
typedef void(*Region)(void*,void*,int,int,void*);
typedef void(*Del)(void*,void*);
typedef struct AAsset AAsset;
extern AAssetManager* AAssetManager_fromJava(void*,void*);
extern AAsset *AAssetManager_open(AAssetManager*,const char*,int);
extern int AAsset_read(AAsset*,void*,size_t);
extern void AAsset_close(AAsset*);
static void* prior;
static uint8_t receipt[3];
static const uint8_t marker[]="ARMR-OWNED\0\x10\xff\n";
static const uint8_t scene[]="Original criterion: blue, orange, yellow, purple. اختبار\n";
static void* ov(void*e,void*o,void*m,...){
    __builtin_va_list a;__builtin_va_start(a,m);void*r=FN(ObjV,e,35)(e,o,m,a);__builtin_va_end(a);return r;
}
static int iv(void*e,void*o,void*m,...){
    __builtin_va_list a;__builtin_va_start(a,m);int r=FN(IntV,e,50)(e,o,m,a);__builtin_va_end(a);return r;
}
static int64_t lv(void*e,void*o,void*m,...){
    __builtin_va_list a;__builtin_va_start(a,m);int64_t r=FN(LongV,e,53)(e,o,m,a);__builtin_va_end(a);return r;
}
static void vv(void*e,void*o,void*m,...){
    __builtin_va_list a;__builtin_va_start(a,m);FN(VoidV,e,62)(e,o,m,a);__builtin_va_end(a);
}
static int err(void*e,const char*name){
    void*x=FN(Pending,e,15)(e);FN(Clear,e,17)(e);
    void*c=FN(Find,e,6)(e,name);int ok=x&&c&&FN(Both,e,32)(e,x,c);
    /* Implicit native-local frame owns both temporary references. */
    return ok;
}
static void* save(ANativeActivity*a,size_t*n){
    (void)a;uint8_t*b=malloc(3);*n=b?3:0;if(b)for(int i=0;i<3;i++)b[i]=receipt[i];return b;
}
__attribute__((visibility("default"))) void ANativeActivity_onCreate(ANativeActivity*a,void*state,size_t len){
    void*e=(void*)a->env;
    void*ctx=FN(Find,e,6)(e,"android/content/Context");
    void*g=FN(ID,e,33)(e,ctx,"getAssets","()Landroid/content/res/AssetManager;");
    void*m=FN(Obj,e,34)(e,a->clazz,g);
    void*ac=FN(Find,e,6)(e,"android/content/res/AssetManager");
    void*sc=FN(Find,e,6)(e,"java/io/InputStream");
    void*open=FN(ID,e,33)(e,ac,"open","(Ljava/lang/String;)Ljava/io/InputStream;");
    void*avail=FN(ID,e,33)(e,sc,"available","()I");
    void*read=FN(ID,e,33)(e,sc,"read","()I");
    void*whole=FN(ID,e,33)(e,sc,"read","([B)I");
    void*region=FN(ID,e,33)(e,sc,"read","([BII)I");
    void*skip=FN(ID,e,33)(e,sc,"skip","(J)J");
    void*close=FN(ID,e,33)(e,sc,"close","()V");
    if(!m||!open||!avail||!read||!whole||!region||!skip||!close)return;
    void*mn=FN(String,e,167)(e,"marker.bin"),*sn=FN(String,e,167)(e,"notes/scene.txt");
    void*first=FN(Obj,e,34)(e,m,open,mn),*second=ov(e,m,open,mn);
    uint64_t j[3]={(uint64_t)sn,0,0};
    void*third=FN(ObjA,e,36)(e,m,open,j);
    if(!first||!second||!third||!FN(Both,e,32)(e,third,sc))return;
    uint8_t mode=len==1&&state?*(uint8_t*)state:0;
    if(mode==1){prior=FN(Ref,e,21)(e,first);goto good;}
    if(mode==2){(void)FN(Int,e,49)(e,prior,read);return;}
    if(mode==3){(void)FN(Int,e,49)(e,m,read);return;}
    if(mode==4){(void)FN(Obj,e,34)(e,first,read);return;}
    if(mode==5){(void)FN(ObjA,e,36)(e,m,open,(uint64_t*)1);return;}
    if(FN(Int,e,49)(e,first,avail)!=14||iv(e,second,avail)!=14||FN(IntA,e,51)(e,third,avail,0)!=63)return;
    void*alias=FN(Ref,e,21)(e,first);
    if(!alias||!FN(Both,e,24)(e,alias,first))return;
    if(FN(Int,e,49)(e,first,read)!=marker[0]||iv(e,alias,read)!=marker[1]||FN(IntA,e,51)(e,first,read,0)!=marker[2])return;
    if(FN(Int,e,49)(e,second,avail)!=14)return;
    if(FN(ID,e,33)(e,sc,"mark","(I)V")||!err(e,"java/lang/NoSuchMethodError"))return;
    void*bad=FN(String,e,167)(e,"missing.txt");
    if(FN(Obj,e,34)(e,m,open,bad)||!err(e,"java/io/FileNotFoundException"))return;
    bad=FN(String,e,167)(e,"../marker.bin");
    if(ov(e,m,open,bad)||!err(e,"java/io/IOException"))return;
    bad=FN(String,e,167)(e,"/app/assets/marker.bin");
    j[0]=(uint64_t)bad;if(FN(ObjA,e,36)(e,m,open,j)||!err(e,"java/io/FileNotFoundException"))return;
    static const unsigned short invalid[]={0xd800};
    bad=FN(NewString,e,163)(e,invalid,1);
    if(FN(Obj,e,34)(e,m,open,bad)||!err(e,"java/io/FileNotFoundException"))return;
    static const unsigned short nulpath[]={'m','a','r','k','e','r','.','b','i','n',0,'x'};
    bad=FN(NewString,e,163)(e,nulpath,12);
    if(FN(Obj,e,34)(e,m,open,bad)||!err(e,"java/io/FileNotFoundException"))return;
    if(FN(Obj,e,34)(e,m,open,(void*)0)||!err(e,"java/lang/NullPointerException"))return;
    void*b=FN(NewArray,e,176)(e,16);uint8_t buf[16];for(int i=0;i<16;i++)buf[i]=0xa5;
    FN(Region,e,208)(e,b,0,16,buf);
    if(FN(Int,e,49)(e,first,region,b,15,2)||!err(e,"java/lang/IndexOutOfBoundsException"))return;
    if(FN(Int,e,49)(e,first,whole,(void*)0)||!err(e,"java/lang/NullPointerException"))return;
    if(FN(Int,e,49)(e,first,avail)!=11)return;
    FN(Region,e,200)(e,b,0,16,buf);for(int i=0;i<16;i++)if(buf[i]!=0xa5)return;
    if(iv(e,first,region,b,2,4)!=4)return;
    j[0]=(uint64_t)b;j[1]=6;j[2]=7;if(FN(IntA,e,51)(e,first,region,j)!=7)return;
    FN(Region,e,200)(e,b,0,16,buf);
    for(int i=0;i<16;i++)if(buf[i]!=(i>=2&&i<13?marker[i+1]:0xa5))return;
    if(FN(Int,e,49)(e,first,read)!=-1||FN(Int,e,49)(e,first,region,b,16,0)!=0||FN(Int,e,49)(e,first,whole,b)!=-1)return;
    if(FN(Int,e,49)(e,second,whole,b)!=14)return;
    FN(Region,e,200)(e,b,0,16,buf);for(int i=0;i<14;i++)if(buf[i]!=marker[i])return;
    if(FN(Long,e,52)(e,third,skip,(int64_t)-2)!=0||lv(e,third,skip,(int64_t)1)!=1)return;
    j[0]=60;if(FN(LongA,e,54)(e,third,skip,j)!=60)return;
    if(FN(Int,e,49)(e,third,read)!=scene[61]||FN(Int,e,49)(e,third,read)!=scene[62]||FN(Long,e,52)(e,third,skip,(int64_t)100)!=0)return;
    third=ov(e,m,open,sn);void*all=FN(NewArray,e,176)(e,63);uint8_t actual[63];
    if(FN(Int,e,49)(e,third,whole,all)!=63)return;
    FN(Region,e,200)(e,all,0,63,actual);for(int i=0;i<63;i++)if(actual[i]!=scene[i])return;
    AAssetManager*n=AAssetManager_fromJava(e,m);AAsset*f=AAssetManager_open(n,"marker.bin",2);
    if(!f||AAsset_read(f,buf,14)!=14)return;
    for(int i=0;i<14;i++)if(buf[i]!=marker[i])return;AAsset_close(f);
    FN(Void,e,61)(e,alias,close);vv(e,first,close);FN(VoidA,e,63)(e,second,close,0);
    if(FN(Int,e,49)(e,first,read)||!err(e,"java/io/IOException"))return;
    if(FN(Int,e,49)(e,second,avail)||!err(e,"java/io/IOException"))return;
    FN(Del,e,22)(e,alias);
good:
    receipt[0]=14;receipt[1]=63;receipt[2]=0xa5;a->callbacks->onSaveInstanceState=save;
}
