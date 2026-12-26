#pragma once
#include "rust_modules.h"
#include <cstdint>
#include <string>

namespace isomr {
class BionicSync {
public:
    explicit BionicSync(GuestAddressSpace* space);
    ~BionicSync();
    BionicSync(const BionicSync&) = delete;
    BionicSync& operator=(const BionicSync&) = delete;
    const ArmrSync* get() const { return state_; }
    int MutexInit(std::uint64_t address, std::uint64_t attributes);
    int MutexDestroy(std::uint64_t address);
    int MutexLock(std::uint64_t address);
    int MutexTryLock(std::uint64_t address);
    int MutexUnlock(std::uint64_t address);

    int ReadWriteLockInit(std::uint64_t address, std::uint64_t attributes);
    int ReadWriteLockDestroy(std::uint64_t address);
    int ReadWriteLockRead(std::uint64_t address);
    int ReadWriteLockTryRead(std::uint64_t address);
    int ReadWriteLockWrite(std::uint64_t address);
    int ReadWriteLockTryWrite(std::uint64_t address);
    int ReadWriteLockUnlock(std::uint64_t address);

    int ConditionInit(std::uint64_t address, std::uint64_t attributes);
    int ConditionDestroy(std::uint64_t address);
    int ConditionWait(std::uint64_t condition_address,
                      std::uint64_t mutex_address);
    int ConditionTimedWait(std::uint64_t condition_address,
                           std::uint64_t mutex_address,
                           std::uint64_t absolute_time_address);
    int ConditionSignal(std::uint64_t address);
    int ConditionBroadcast(std::uint64_t address);
    std::size_t WakeAllConditionWaitersForLifecycleShutdown();
    std::size_t BeginProcessExit() { return armr_sync_query(state_, 7); }
    std::string DescribeLocks() const;

    int FutexWaitPrivate(std::uint64_t address, std::uint32_t expected,
                         std::uint64_t relative_timeout_address);
    int FutexWakePrivate(std::uint64_t address, std::uint32_t maximum,
                         std::uint32_t* woken);
    bool Shutdown(std::string* error);

    std::size_t mutex_count() const;
    std::size_t mutex_attribute_count() const;
    std::size_t condition_attribute_count() const;
    std::size_t condition_count() const;
    std::size_t read_write_lock_count() const;
    std::size_t futex_waiter_count() const;
    std::string DescribeFutexWaiters() const;
private:
    RustHost host_;
    ArmrSync* state_;
    int Call(const char* op, std::uint64_t a, std::uint64_t b = 0,
             std::uint64_t c = 0, std::uint32_t* count = nullptr);
    std::string Describe(bool futex) const;
};
}  // namespace isomr
