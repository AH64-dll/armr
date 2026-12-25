use armr_platform::{Clock, ClockSource, Stamp, StopGate, SystemClocks, Wait};
use std::{
    sync::{Arc, Barrier},
    thread,
    time::Duration,
};

#[test]
fn posix_clocks_have_separate_domains() {
    let now = SystemClocks.now(Clock::Realtime).unwrap();
    assert!(now.seconds >= 1_600_000_000);
    let mono = SystemClocks.now(Clock::Monotonic).unwrap();
    assert!(SystemClocks.now(Clock::Monotonic).unwrap() >= mono);
    for clock in [
        Clock::Realtime,
        Clock::Monotonic,
        Clock::ProcessCpu,
        Clock::ThreadCpu,
        Clock::Boottime,
    ] {
        let t = SystemClocks.now(clock).unwrap();
        assert!(t.nanoseconds < 1_000_000_000);
        assert!(SystemClocks.resolution(clock).unwrap() > Stamp::new(0, 0).unwrap());
    }
    assert!(Clock::try_from(-1).is_err());
    assert!(Clock::try_from(10).is_err());
}

#[test]
fn stop_cancels_current_and_future_waits() {
    let stop = Arc::new(StopGate::default());
    assert_eq!(stop.wait(Duration::ZERO).unwrap(), Wait::Elapsed);
    let ready = Arc::new(Barrier::new(2));
    let handle = thread::spawn({
        let stop = stop.clone();
        let ready = ready.clone();
        move || {
            ready.wait();
            stop.wait(Duration::from_secs(8)).unwrap()
        }
    });
    ready.wait();
    stop.stop();
    assert!(matches!(handle.join().unwrap(),Wait::Interrupted(d) if !d.is_zero()));
    assert!(matches!(
        stop.wait(Duration::from_secs(9)).unwrap(),
        Wait::Interrupted(_)
    ));
}

#[cfg(windows)]
#[test]
fn native_windows_interrupt_clock_domains_use_real_sdk_exports() {
    // Read monotonic first; boottime includes sleep/hibernation, unbiased
    // monotonic excludes it. No sleep is forced on the host for this check.
    let mono = SystemClocks.now(Clock::Monotonic).unwrap();
    let boot = SystemClocks.now(Clock::Boottime).unwrap();
    assert!(boot >= mono);
    assert!(SystemClocks.now(Clock::Boottime).unwrap() >= boot);
    assert!(SystemClocks.now(Clock::Monotonic).unwrap() >= mono);
}
