#include <android/native_activity.h>
#include <android/native_window.h>
#include <android/log.h>
#include <stdint.h>
#include <time.h>

static int all_pass;
static uint64_t freq(void) {
    uint64_t x; __asm__ volatile("mrs %0, cntfrq_el0" : "=r"(x)); return x;
}
static uint64_t counter(void) {
    uint64_t x;
#ifdef USE_VIRTUAL
    __asm__ volatile("isb; mrs %0, cntvct_el0" : "=r"(x) :: "memory");
#else
    __asm__ volatile("isb; mrs %0, cntpct_el0" : "=r"(x) :: "memory");
#endif
    return x;
}
static uint64_t mono(void) {
    struct timespec ts={0}; if(clock_gettime(CLOCK_MONOTONIC,&ts)) return 0;
    return (uint64_t)ts.tv_sec*1000000000ULL+(uint64_t)ts.tv_nsec;
}
static void shown(ANativeActivity *a, ANativeWindow *w) {
    (void)a; ANativeWindow_Buffer b;
    if(ANativeWindow_setBuffersGeometry(w,16,12,WINDOW_FORMAT_RGBA_8888) || ANativeWindow_lock(w,&b,0)) return;
    for(int y=0;y<b.height;y++) for(int x=0;x<b.width;x++)
        ((uint32_t*)b.bits)[y*b.stride+x]=all_pass?0xFF4C9E32u:0xFF3840CEu;
    ANativeWindow_unlockAndPost(w);
}
__attribute__((visibility("default"))) void ANativeActivity_onCreate(ANativeActivity *a,void *saved,size_t sz) {
    (void)saved;(void)sz; all_pass=1; a->callbacks->onNativeWindowCreated=shown; a->callbacks->onNativeWindowRedrawNeeded=shown;
    for(unsigned i=0;i<3;i++) {
        const struct timespec delay={0,(long)(40U+i*20U)*1000000L};
        uint64_t hz=freq(), m0=mono(), t0=counter();
        int rc=nanosleep(&delay,0); uint64_t t1=counter(),m1=mono();
        uint64_t dt=t1-t0, dm=m1-m0;
        uint64_t elapsed=(hz && dt<10000000000ULL)?(uint64_t)((double)dt*(1000000000.0/(double)hz)):0;
        int good=!rc && m1>m0 && t1>t0 && elapsed>dm*94/100 && elapsed<dm*106/100;
        all_pass&=good;
        __android_log_print(4,"CounterClock","trial=%u hz=%llu ticks=%llu android_ns=%llu elapsed_ns=%llu pass=%u",
           i,(unsigned long long)hz,(unsigned long long)dt,(unsigned long long)dm,(unsigned long long)elapsed,good);
    }
}
