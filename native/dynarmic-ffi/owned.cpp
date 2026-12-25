// Checked same-process A64 CPU, no domain logic; all guest bytes live in Rust.
#include "include/armr_owned.h"
#include <algorithm>
#include <array>
#include <cstdint>
#include <cstring>
#include <memory>
#include <optional>
#include "dynarmic/interface/A64/a64.h"
#include "dynarmic/interface/A64/config.h"
#include "dynarmic/interface/exclusive_monitor.h"
namespace A64=Dynarmic::A64;
static_assert(sizeof(armr_callbacks_v1)==56 && sizeof(armr_regs_v1)==800 && sizeof(armr_exit_v1)==24);

struct armr_owned_cpu final : A64::UserCallbacks {
    armr_callbacks_v1 cb;
    uint64_t tp=0, remaining=0, used=0;
    armr_exit_v1 exit{};
    bool poisoned=false;
    Dynarmic::ExclusiveMonitor monitor{1};
    std::unique_ptr<A64::Jit> jit;
    explicit armr_owned_cpu(const armr_callbacks_v1& in):cb(in){
        A64::UserConfig cfg{};cfg.callbacks=this;cfg.processor_id=0;cfg.global_monitor=&monitor;
        cfg.tpidr_el0=&tp;cfg.cntfrq_el0=1000000000;cfg.check_halt_on_memory_access=true;
        cfg.enable_cycle_counting=true; // No unchecked page table or fastmem.
        jit=std::make_unique<A64::Jit>(cfg);
    }
    void halt(uint32_t reason,uint32_t detail=0,uint64_t where=0){
        if (exit.reason==0) {exit.reason=reason;exit.detail=detail;exit.address=where;}
        jit->HaltExecution(reason==ARMR_EXIT_FAULT?Dynarmic::HaltReason::MemoryAbort:Dynarmic::HaltReason::UserDefined1);
    }
    std::optional<uint32_t> MemoryReadCode(uint64_t at) override {
        uint32_t word=0;
        if(cb.read(cb.user,1,at,reinterpret_cast<uint8_t*>(&word),sizeof(word))) return {};
        return word;
    }
    template<class T>T read(uint64_t at){
        T v{};if(exit.reason)return v;
        if(cb.read(cb.user,0,at,reinterpret_cast<uint8_t*>(&v),sizeof(v)))halt(ARMR_EXIT_FAULT,0,at);
        return v;
    }
    template<class T>void write(uint64_t at,T v){
        if(!exit.reason && cb.write(cb.user,at,reinterpret_cast<const uint8_t*>(&v),sizeof(v)))halt(ARMR_EXIT_FAULT,1,at);
    }
    template<class T>bool cas(uint64_t at,T v,T old){
        if(exit.reason)return false;
        const auto status=cb.cas(cb.user,at,reinterpret_cast<const uint8_t*>(&old),reinterpret_cast<const uint8_t*>(&v),sizeof(v));
        if(status>1)halt(ARMR_EXIT_FAULT,2,at);
        return status==0;
    }
#define ARMR_MEM(N,T) T MemoryRead##N(uint64_t a)override{return read<T>(a);} \
    void MemoryWrite##N(uint64_t a,T v)override{write(a,v);} \
    bool MemoryWriteExclusive##N(uint64_t a,T v,T old)override{return cas(a,v,old);}
    ARMR_MEM(8,uint8_t)
    ARMR_MEM(16,uint16_t)
    ARMR_MEM(32,uint32_t)
    ARMR_MEM(64,uint64_t)
    ARMR_MEM(128,A64::Vector)
#undef ARMR_MEM
    void InterpreterFallback(uint64_t pc,size_t) override {halt(ARMR_EXIT_UNSUPPORTED,0,pc);}
    void CallSVC(uint32_t imm) override {halt(ARMR_EXIT_SVC,imm,jit->GetPC());}
    void ExceptionRaised(uint64_t pc,A64::Exception ex) override {
        if(ex==A64::Exception::NoExecuteFault)halt(ARMR_EXIT_FAULT,3,pc);
        else halt(ARMR_EXIT_EXCEPTION,static_cast<uint32_t>(ex),pc);
    }
    void AddTicks(uint64_t n) override {
        used=n>UINT64_MAX-used?UINT64_MAX:used+n;
        remaining-=std::min(remaining,n);
    }
    uint64_t GetTicksRemaining() override {
        if(cb.cancelled(cb.user)) {halt(ARMR_EXIT_CANCELLED);return 0;}
        return remaining;
    }
    uint64_t GetCNTPCT() override {return cb.counter_ns(cb.user);}
};
extern "C" armr_owned_cpu* armr_owned_create_v1(const armr_callbacks_v1* cb){
    if(!cb||cb->version!=1||cb->size<sizeof(*cb)||!cb->user||!cb->read||!cb->write||!cb->cas||!cb->cancelled||!cb->counter_ns)return nullptr;
    try{return new armr_owned_cpu(*cb);}catch(...){return nullptr;}
}
extern "C" uint32_t armr_owned_run_v1(armr_owned_cpu* c,armr_regs_v1* r,uint64_t budget,uint32_t invalidate,armr_exit_v1* out){
    if(!out)return 1;
    *out={};
    if(!c||!r||!budget||budget>65536||invalidate>1||r->reserved||(r->pc&3U)||c->poisoned)return 1;
    try{
        c->exit={};c->remaining=budget;c->used=0;c->tp=r->thread_pointer;
        if(c->cb.cancelled(c->cb.user)){out->reason=ARMR_EXIT_CANCELLED;return 0;}
        auto& j=*c->jit;
        if(invalidate){j.ClearCache();j.ClearExclusiveState();}
        j.ClearHalt(Dynarmic::HaltReason::UserDefined1|Dynarmic::HaltReason::MemoryAbort);
        for(size_t i=0;i<31;++i)j.SetRegister(i,r->x[i]);
        for(size_t i=0;i<32;++i)j.SetVector(i,{r->v[i][0],r->v[i][1]});
        j.SetSP(r->sp);j.SetPC(r->pc);j.SetPstate(r->pstate);j.SetFpcr(r->fpcr);j.SetFpsr(r->fpsr);
        const auto reason=j.Run();
        for(size_t i=0;i<31;++i)r->x[i]=j.GetRegister(i);
        for(size_t i=0;i<32;++i){const auto v=j.GetVector(i);r->v[i][0]=v[0];r->v[i][1]=v[1];}
        r->sp=j.GetSP();r->pc=j.GetPC();r->pstate=j.GetPstate();r->fpcr=j.GetFpcr();r->fpsr=j.GetFpsr();r->thread_pointer=c->tp;
        if(!c->exit.reason){
            if(c->remaining==0)c->exit.reason=ARMR_EXIT_BUDGET;
            else {c->exit.reason=ARMR_EXIT_UNSUPPORTED;c->exit.detail=static_cast<uint32_t>(reason);}
        }
        *out=c->exit;out->ticks=c->used;return 0;
    }catch(...){c->poisoned=true;return 2;}
}
extern "C" void armr_owned_destroy_v1(armr_owned_cpu* c){delete c;}
