#pragma once
#include <cerrno>
#include <cstdint>
#include <fcntl.h>
#include <poll.h>
#include <sys/eventfd.h>
#include <time.h>
#include <unistd.h>

inline void CheckGuestEventFd(void (*check)(const char*,bool)) {
    const int fd=eventfd(2,EFD_SEMAPHORE|EFD_NONBLOCK|EFD_CLOEXEC);
    if(fd<0) { check("eventfd-owned-counter",false); return; }
    const int alias=dup(fd);
    if(alias<0) {close(fd);check("eventfd-owned-counter",false);return;}
    struct {
        uint64_t before;
        pollfd rows[3];
        uint64_t after;
    } polled={0x123456789abcdef0ULL,{{fd,POLLIN,123},{-1,POLLIN,123},{0x7fffffff,POLLIN,123}},0xfedcba9876543210ULL};
    const bool readiness=poll(polled.rows,3,0)==2&&
       polled.rows[0].revents==POLLIN&&polled.rows[1].revents==0&&
       polled.rows[2].revents==POLLNVAL&&polled.before==0x123456789abcdef0ULL&&
       polled.after==0xfedcba9876543210ULL;
    eventfd_t first=0;
    uint64_t raw[2]={0,0x123456789abcdef0ULL};
    const bool shared=fcntl(fd,F_GETFD)==FD_CLOEXEC&&fcntl(alias,F_GETFD)==0&&
       (fcntl(alias,F_GETFL)&O_NONBLOCK)!=0&&
       eventfd_read(fd,&first)==0&&first==1&&read(alias,raw,sizeof(raw))==8&&
       raw[0]==1&&raw[1]==0x123456789abcdef0ULL;
    struct timespec no_wait={};
    pollfd empty={alias,POLLIN,123};
    const bool drained=ppoll(&empty,1,&no_wait,nullptr)==0&&empty.revents==0&&
       eventfd_read(fd,&first)==-1&&errno==EAGAIN;
    check("eventfd-owned-counter",readiness&&shared&&drained);
    const bool maximum=eventfd_write(alias,UINT64_MAX)==-1&&errno==EINVAL&&
       eventfd_write(alias,UINT64_MAX-1)==0&&
       eventfd_write(fd,1)==-1&&errno==EAGAIN;
    pollfd saturated={fd,static_cast<short>(POLLIN|POLLOUT),0};
    const bool capacity=maximum&&poll(&saturated,1,0)==1&&saturated.revents==POLLIN;
    check("eventfd-semaphore-capacity",capacity);
    const bool closed=close(alias)==0&&close(fd)==0;
    const int combined=eventfd(0,EFD_NONBLOCK);
    bool coalesced=false;
    if(combined>=0) {
        eventfd_t count=0;
        coalesced=eventfd_write(combined,5)==0&&eventfd_write(combined,7)==0&&
           eventfd_read(combined,&count)==0&&count==12&&close(combined)==0;
    }
    check("eventfd-coalesced-retirement",closed&&coalesced);
}
