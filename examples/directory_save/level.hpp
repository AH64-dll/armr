// ARMR-owned Android game: publish a binary chapter record from a held shelf
// directory, regardless of the process CWD or an intervening directory rename.
#include <cerrno>
#include <cstdint>
#include <cstdio>
#include <cstring>
#include <fcntl.h>
#include <sys/stat.h>
#include <sys/syscall.h>
#include <unistd.h>
namespace chapter {
struct FD { int v; explicit FD(int f=-1):v(f){} ~FD(){if(v>=0)close(v);} FD(const FD&)=delete; };
static int op(int d,const char* n,int f,int m=0){
#if ARMR_DIRECTORY_SAVE
return (int)syscall(SYS_openat,d,n,f,m);
#else
return openat(d,n,f,m);
#endif
}
static int mk(int d,const char*n){
#if ARMR_DIRECTORY_SAVE
return (int)syscall(SYS_mkdirat,d,n,0700);
#else
return mkdirat(d,n,0700);
#endif
}
static int move(int a,const char*x,int b,const char*y){
#if ARMR_DIRECTORY_SAVE
return (int)syscall(SYS_renameat,a,x,b,y);
#else
return renameat(a,x,b,y);
#endif
}
static int drop(int d,const char*n,int fl){
#if ARMR_DIRECTORY_SAVE
return (int)syscall(SYS_unlinkat,d,n,fl);
#else
return unlinkat(d,n,fl);
#endif
}
static int meta(int d,const char*n,struct stat* st,int fl){
#if ARMR_DIRECTORY_SAVE
return (int)syscall(SYS_newfstatat,d,n,st,fl);
#else
return fstatat(d,n,st,fl);
#endif
}
static bool fail(const char* at){__android_log_print(ANDROID_LOG_ERROR,"CHAPTER","stage=%s errno=%d",at,errno);return false;}
}
static bool publish_chapter(android_app* app,bool& flipped){
 using namespace chapter;
 FD root(open(app->activity->internalDataPath,O_RDONLY|O_DIRECTORY));
 if(root.v<0 || (mk(root.v,"shelf")<0 && errno!=EEXIST))return fail("shelf-root");
 FD shelf(op(root.v,"shelf",O_RDONLY|O_DIRECTORY));if(shelf.v<0)return fail("shelf-open");
 unsigned char record[]={0x43,0x48,1,0,0x8f,0,0xff,0x21}; unsigned previous=0;
 {
  FD old(op(shelf.v,"chapter.bin",O_RDONLY));
  if(old.v>=0){ssize_t n=read(old.v,record,sizeof(record));if(n!=(ssize_t)sizeof(record)||record[0]!=0x43||record[1]!=0x48||record[2]!=1||record[6]!=0xff)return fail("old-record");previous=record[3];}
  else if(errno!=ENOENT)return fail("old-open");
 }
 if(previous>250 || mk(shelf.v,"draft")!=0)return fail("draft-create");
 FD draft(op(shelf.v,"draft",O_RDONLY|O_DIRECTORY));if(draft.v<0||move(shelf.v,"draft",shelf.v,"active")!=0)return fail("rename-live-folder");
 record[3]=(unsigned char)(previous+1);
 {
  FD output(op(draft.v,"stage.dat",O_RDWR|O_CREAT|O_EXCL,0600));
  if(output.v<0||write(output.v,record,sizeof(record))!=(ssize_t)sizeof(record)||fdatasync(output.v)!=0)return fail("stage-write");
  struct stat a{},b{},c{};if(fstat(output.v,&a)!=0||meta(draft.v,"stage.dat",&b,0)!=0||meta(output.v,"",&c,AT_EMPTY_PATH)!=0||
  a.st_ino!=b.st_ino||b.st_ino!=c.st_ino||a.st_dev!=b.st_dev||b.st_size!=(off_t)sizeof(record))return fail("same-file");
 }
 if(move(draft.v,"stage.dat",shelf.v,"chapter.bin")!=0||drop(shelf.v,"active",AT_REMOVEDIR)!=0)return fail("publish");
 // Windows cannot necessarily flush a read-only directory, and failing the
 // sync there must not be sold as durable success. Linux exercises this path.
 if(fsync(shelf.v)!=0)return fail("directory-sync");
 FD next(op(shelf.v,"chapter.bin",O_RDONLY));unsigned char actual[sizeof(record)]{};
 if(next.v<0||read(next.v,actual,sizeof(actual))!=sizeof(actual)||std::memcmp(record,actual,sizeof(record))!=0)return fail("reload");
 flipped=(record[3]&1)!=0;
 __android_log_print(ANDROID_LOG_INFO,"CHAPTER","previous=%u saved=%u bytes=%zu renamed-held-dir=1 flags=%s",previous,(unsigned)record[3],sizeof(record),ARMR_DIRECTORY_SAVE?"syscall":"libc");return true;
}
