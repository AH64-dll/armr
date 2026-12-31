#pragma once
#include <cerrno>
#include <cstddef>
#include <cstdint>
#include <fcntl.h>
#include <poll.h>
#include <sys/epoll.h>
#include <sys/eventfd.h>
#include <sys/timerfd.h>
#include <time.h>
#include <unistd.h>

inline void CheckGuestKernelWait(void (*check)(const char*,bool)) {
    static_assert(sizeof(epoll_event)==16 && offsetof(epoll_event,data)==8,"Android AArch64 epoll ABI");
    const int ep=epoll_create1(EPOLL_CLOEXEC);
    const int event=eventfd(0,EFD_NONBLOCK);
    const int timer=timerfd_create(CLOCK_MONOTONIC,TFD_NONBLOCK|TFD_CLOEXEC);
    if(ep<0||event<0||timer<0) {
        if(ep>=0)close(ep);
        if(event>=0)close(event);
        if(timer>=0)close(timer);
        check("epoll-and-monotonic-timer",false);return;
    }
    constexpr uint64_t id=0x123456789abcdef0ULL,tid=0xfedcba9876543210ULL;
    epoll_event once={.events=EPOLLIN|EPOLLONESHOT,.data={.u64=id}};
    epoll_event periodic={.events=EPOLLIN,.data={.u64=tid}};
    struct { uint64_t before;epoll_event list[2];uint64_t after; }
        output={0x13572468,{},0x24681357};
    output.list[1].events=0x1234;output.list[1].data.u64=0x9988776655443322ULL;
    const bool added=epoll_ctl(ep,EPOLL_CTL_ADD,event,&once)==0&&
       epoll_ctl(ep,EPOLL_CTL_ADD,timer,&periodic)==0&&
       epoll_ctl(ep,EPOLL_CTL_ADD,event,&once)==-1&&errno==EEXIST;
    const bool written=eventfd_write(event,1)==0;
    pollfd p={ep,POLLIN,0};
    const bool readable=poll(&p,1,0)==1&&p.revents==POLLIN;
    const bool first=epoll_wait(ep,output.list,2,0)==1&&output.list[0].events==EPOLLIN&&
       output.list[0].data.u64==id&&output.list[1].events==0x1234&&
       output.list[1].data.u64==0x9988776655443322ULL&&output.before==0x13572468&&output.after==0x24681357;
    epoll_event edge={.events=EPOLLIN|EPOLLET,.data={.u64=id}};
    const bool disabled=epoll_wait(ep,output.list,2,0)==0&&
       epoll_ctl(ep,EPOLL_CTL_MOD,event,&edge)==-1&&errno==EOPNOTSUPP&&
       epoll_wait(ep,output.list,2,0)==0;
    eventfd_t count=0;
    const bool rearmed=epoll_ctl(ep,EPOLL_CTL_MOD,event,&once)==0&&
       epoll_pwait(ep,output.list,2,0,nullptr)==1&&output.list[0].data.u64==id&&
       eventfd_read(event,&count)==0&&count==1;
    check("epoll-real-oneshot-and-payload",added&&written&&readable&&first&&disabled&&rearmed);
    // Use the actual guest monotonic clock and an absolute deadline already
    // 100ms elapsed, so at least 5 periodic expirations must be retained.
    timespec now={};
    bool elapsed=clock_gettime(CLOCK_MONOTONIC,&now)==0;
    if(now.tv_nsec>=100000000)now.tv_nsec-=100000000;
    else {--now.tv_sec;now.tv_nsec+=900000000;}
    const itimerspec spec={{0,20000000},now};
    itimerspec old={},current={};
    elapsed=elapsed&&timerfd_settime(timer,TFD_TIMER_ABSTIME,&spec,&old)==0&&
       old.it_value.tv_sec==0&&old.it_value.tv_nsec==0&&
       epoll_wait(ep,output.list,2,0)==1&&output.list[0].data.u64==tid&&
       read(timer,&count,8)==8&&count>=5&&
       timerfd_gettime(timer,&current)==0&&current.it_interval.tv_sec==0&&
       current.it_interval.tv_nsec==20000000&&current.it_value.tv_sec==0&&
       current.it_value.tv_nsec>0&&current.it_value.tv_nsec<=20000000;
    const itimerspec stopped={};
    const bool disarmed=timerfd_settime(timer,0,&stopped,&old)==0&&
       timerfd_gettime(timer,&current)==0&&current.it_interval.tv_nsec==0&&
       current.it_value.tv_sec==0&&current.it_value.tv_nsec==0&&
       read(timer,&count,8)==-1&&errno==EAGAIN;
    check("epoll-and-monotonic-timer",elapsed&&disarmed);
    // A watch of a retired number cannot silently observe its replacement.
    bool lifecycle=epoll_ctl(ep,EPOLL_CTL_DEL,timer,nullptr)==0&&
       epoll_ctl(ep,EPOLL_CTL_DEL,timer,nullptr)==-1&&errno==ENOENT&&
       close(timer)==0&&close(event)==0;
    const int replacement=eventfd(1,EFD_NONBLOCK);
    if(replacement>=0) {
        if(replacement!=event) lifecycle=lifecycle&&dup2(replacement,event)==event;
        lifecycle=lifecycle&&epoll_wait(ep,output.list,2,0)==0&&
            epoll_ctl(ep,EPOLL_CTL_ADD,event,&once)==0&&
            epoll_wait(ep,output.list,2,0)==1&&output.list[0].data.u64==id;
        if(replacement!=event)lifecycle=lifecycle&&close(event)==0;
        lifecycle=lifecycle&&close(replacement)==0;
    } else lifecycle=false;
    check("epoll-retired-descriptor-generation",lifecycle&&close(ep)==0);
}
