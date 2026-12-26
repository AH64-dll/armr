#include <array>

#include "bionic_sync.h"
#include "guest_address_space.h"
namespace isomr {
using U = std::uint64_t;
BionicSync::BionicSync(GuestAddressSpace* space)
    : host_(space ? space->heap() : nullptr, space, nullptr, nullptr),
      state_(armr_sync_create()) {
    if (!state_) throw std::bad_alloc();
}
BionicSync::~BionicSync() { armr_sync_destroy(state_); }
int BionicSync::Call(const char* op, U a, U b, U c, uint32_t* count) {
    return armr_sync_call(state_, host_.get(), op, a, b, c, count);
}
int BionicSync::FutexWaitPrivate(U a, uint32_t b, U c) {
    return Call("wait", a, b, c);
}
int BionicSync::FutexWakePrivate(U a, uint32_t b, uint32_t* n) {
    if (!n) return 22;
    *n = 0;
    return Call("wake", a, b, 0, n);
}
bool BionicSync::Shutdown(std::string* error) {
    if (!futex_waiter_count()) return true;
    if (error) *error = "futex waiters remain";
    return false;
}
std::string BionicSync::Describe(bool futex) const {
    std::array<char, 4096> out{};
    armr_sync_text(state_, host_.get(), futex, out.data(), out.size());
    return out.data();
}
std::string BionicSync::DescribeLocks() const { return Describe(false); }
std::string BionicSync::DescribeFutexWaiters() const { return Describe(true); }
size_t BionicSync::WakeAllConditionWaitersForLifecycleShutdown() {
    return armr_sync_query(state_, 6);
}
size_t BionicSync::mutex_count() const { return armr_sync_query(state_, 0); }
size_t BionicSync::read_write_lock_count() const {
    return armr_sync_query(state_, 1);
}
size_t BionicSync::mutex_attribute_count() const {
    return armr_sync_query(state_, 2);
}
size_t BionicSync::condition_attribute_count() const {
    return armr_sync_query(state_, 3);
}
size_t BionicSync::condition_count() const {
    return armr_sync_query(state_, 4);
}
size_t BionicSync::futex_waiter_count() const {
    return armr_sync_query(state_, 5);
}
int BionicSync::MutexInit(U a, U b) { return Call("pthread_mutex_init", a, b); }
int BionicSync::MutexDestroy(U a) { return Call("pthread_mutex_destroy", a); }
int BionicSync::MutexLock(U a) { return Call("pthread_mutex_lock", a); }
int BionicSync::MutexTryLock(U a) { return Call("pthread_mutex_trylock", a); }
int BionicSync::MutexUnlock(U a) { return Call("pthread_mutex_unlock", a); }
int BionicSync::ReadWriteLockInit(U a, U b) {
    return Call("pthread_rwlock_init", a, b);
}
int BionicSync::ReadWriteLockDestroy(U a) {
    return Call("pthread_rwlock_destroy", a);
}
int BionicSync::ReadWriteLockRead(U a) {
    return Call("pthread_rwlock_rdlock", a);
}
int BionicSync::ReadWriteLockTryRead(U a) {
    return Call("pthread_rwlock_tryrdlock", a);
}
int BionicSync::ReadWriteLockWrite(U a) {
    return Call("pthread_rwlock_wrlock", a);
}
int BionicSync::ReadWriteLockTryWrite(U a) {
    return Call("pthread_rwlock_trywrlock", a);
}
int BionicSync::ReadWriteLockUnlock(U a) {
    return Call("pthread_rwlock_unlock", a);
}
int BionicSync::ConditionInit(U a, U b) {
    return Call("pthread_cond_init", a, b);
}
int BionicSync::ConditionDestroy(U a) {
    return Call("pthread_cond_destroy", a);
}
int BionicSync::ConditionWait(U a, U b) {
    return Call("pthread_cond_wait", a, b);
}
int BionicSync::ConditionTimedWait(U a, U b, U c) {
    return Call("pthread_cond_timedwait", a, b, c);
}
int BionicSync::ConditionSignal(U a) { return Call("pthread_cond_signal", a); }
int BionicSync::ConditionBroadcast(U a) {
    return Call("pthread_cond_broadcast", a);
}
}  // namespace isomr
