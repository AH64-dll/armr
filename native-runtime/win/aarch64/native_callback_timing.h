#pragma once
#include <algorithm>
#include <cstdint>
#include <limits>

namespace isomr::activity_host {
inline constexpr std::int64_t ElapsedMilliseconds(std::uint64_t start_ms,std::uint64_t now_ms) noexcept {
    if(now_ms<start_ms)return 0;
    const auto elapsed=now_ms-start_ms;
    constexpr auto max_ms=static_cast<std::uint64_t>((std::numeric_limits<std::int64_t>::max)());
    return static_cast<std::int64_t>((elapsed<max_ms?elapsed:max_ms));
}
inline constexpr std::uint64_t kCallbackDeadlineMs=30000;
inline constexpr std::uint64_t kCancellationTimeoutMs=3000;
inline constexpr bool DeadlineReached(std::uint64_t start,std::uint64_t now,std::uint64_t limit) noexcept {
    return now<start || now-start>=limit;
}
inline constexpr std::uint64_t RemainingMilliseconds(std::uint64_t start,std::uint64_t now,std::uint64_t limit) noexcept {
    return DeadlineReached(start,now,limit)?0:limit-(now-start);
}
// Do not depend on a timed condition-variable wait to relinquish the
// callback state mutex. Wine's standard-library wait may repeatedly reacquire
// that mutex while the owner is already trying to complete the generation.
// The actual host sleep is outside the lock; the 10 ms poll never extends the
// shared monotonic deadline. Inject the sleep for the host smoke check.
template<class Lock,class Sleep>
inline void PauseCallbackMonitor(Lock& lock,std::uint64_t remaining_ms,Sleep sleep) {
    const auto delay=static_cast<std::uint32_t>(remaining_ms<10?remaining_ms:10);
    lock.unlock();
    sleep(delay);
    lock.lock();
}
} // namespace isomr::activity_host
