#pragma once
#include <cerrno>
#include <cstdint>
#include <fcntl.h>
#include <poll.h>
#include <sys/epoll.h>
#include <sys/eventfd.h>
#include <sys/syscall.h>
#include <time.h>
#include <unistd.h>

// Exercise the ordinary AArch64 Linux ABI on the original owned game.
// The guest compiler emits a real svc, not a call to a host test handler.
inline long GuestKernelCall(long number,long a=0,long b=0,long c=0,long d=0,long e=0,long f=0) {
    register long x8 asm("x8")=number;
    register long x0 asm("x0")=a;
    register long x1 asm("x1")=b;
    register long x2 asm("x2")=c;
    register long x3 asm("x3")=d;
    register long x4 asm("x4")=e;
    register long x5 asm("x5")=f;
    asm volatile("svc #0" : "+r"(x0) : "r"(x1),"r"(x2),"r"(x3),"r"(x4),"r"(x5),"r"(x8) : "memory","cc");
    return x0;
}
inline void CheckGuestSyscall(void (*check)(const char*,bool)) {
    errno=77;
    bool conventions=GuestKernelCall(SYS_close,-1)==-EBADF&&errno==77&&
       syscall(SYS_close,-1)==-1&&errno==EBADF;
    struct timespec clock={-99,-99};
    errno=77;
    conventions=conventions&&GuestKernelCall(SYS_clock_gettime,-1,reinterpret_cast<long>(&clock))==-EINVAL&&
       errno==77&&clock.tv_sec==-99&&clock.tv_nsec==-99&&
       syscall(SYS_clock_gettime,-1,&clock)==-1&&errno==EINVAL;
    errno=77;
    conventions=conventions&&GuestKernelCall(SYS_clock_gettime,CLOCK_MONOTONIC,reinterpret_cast<long>(&clock))==0&&
       clock.tv_sec>=0&&clock.tv_nsec>=0&&clock.tv_nsec<1000000000&&errno==77&&
       GuestKernelCall(SYS_gettid)==gettid();
    check("syscall-libc-vs-raw-errno",conventions);

    const int event=static_cast<int>(GuestKernelCall(SYS_eventfd2,0,EFD_NONBLOCK|EFD_CLOEXEC));
    const int ep=static_cast<int>(syscall(SYS_epoll_create1,EPOLL_CLOEXEC));
    if(event<0||ep<0) {
        if(event>=0)close(event);
        if(ep>=0)close(ep);
        check("syscall-raw-descriptor-readiness",false);
    } else {
        uint64_t count=0;
        errno=77;
        const bool errors=GuestKernelCall(SYS_read,event,reinterpret_cast<long>(&count),8)==-EAGAIN&&
          errno==77&&syscall(SYS_read,event,&count,sizeof(count))==-1&&errno==EAGAIN;
        const uint64_t value=7;
        errno=77;
        constexpr uint64_t key=0xaaccddeeff112233ULL;
        epoll_event watch={.events=EPOLLIN,.data={.u64=key}};
        epoll_event received={};
        bool actual=GuestKernelCall(SYS_write,event,reinterpret_cast<long>(&value),8)==8&&errno==77&&
           GuestKernelCall(SYS_fcntl,event,F_GETFD)==FD_CLOEXEC&&
           GuestKernelCall(SYS_epoll_ctl,ep,EPOLL_CTL_ADD,event,reinterpret_cast<long>(&watch))==0&&
           GuestKernelCall(SYS_epoll_pwait,ep,reinterpret_cast<long>(&received),1,0,0,0)==1&&
           received.events==EPOLLIN&&received.data.u64==key;
        pollfd p={event,POLLIN,0};
        const timespec named={0,150000000};
        timespec raw=named;
        actual=actual&&ppoll(&p,1,&named,nullptr)==1&&named.tv_nsec==150000000&&
           GuestKernelCall(SYS_ppoll,reinterpret_cast<long>(&p),1,reinterpret_cast<long>(&raw),0,0)==1&&
           p.revents==POLLIN&&raw.tv_sec==0&&raw.tv_nsec>=0&&raw.tv_nsec<150000000&&
           eventfd_read(event,&count)==0&&count==value;
        const bool closed=GuestKernelCall(SYS_close,ep)==0&&syscall(SYS_close,event)==0;
        check("syscall-raw-descriptor-readiness",errors&&actual&&closed);
    }

    struct {uint64_t before;int fd[2];uint64_t after;} pipe={0x1357,{-1,-1},0x2468};
    const bool created=GuestKernelCall(SYS_pipe2,reinterpret_cast<long>(pipe.fd),O_CLOEXEC)==0&&
        pipe.fd[0]>=0&&pipe.fd[1]>=0&&pipe.before==0x1357&&pipe.after==0x2468;
    bool connected=false, retired=false;
    if(created) {
        const int alias=static_cast<int>(syscall(SYS_fcntl,pipe.fd[0],F_DUPFD_CLOEXEC,100));
        const char marker='R';char observed=0;
        connected=alias>=100&&fcntl(alias,F_GETFD)==FD_CLOEXEC&&
           GuestKernelCall(SYS_fcntl,pipe.fd[0],F_GETFD)==FD_CLOEXEC&&
           syscall(SYS_write,pipe.fd[1],&marker,1)==1;
        pollfd ready={alias,POLLIN,0};
        connected=connected&&poll(&ready,1,0)==1&&ready.revents==POLLIN&&
            GuestKernelCall(SYS_read,alias,reinterpret_cast<long>(&observed),1)==1&&observed=='R';
        if(alias>=0)close(alias);
        retired=close(pipe.fd[0])==0&&close(pipe.fd[1])==0;
    }
    int refused[2]={-99,-99};
    errno=77;
    const bool unsupported=GuestKernelCall(SYS_pipe2,reinterpret_cast<long>(refused),O_NONBLOCK)==-EOPNOTSUPP&&
        errno==77&&refused[0]==-99&&refused[1]==-99;
    check("syscall-pipe2-owned-flags",created&&connected&&retired&&unsupported);
}
