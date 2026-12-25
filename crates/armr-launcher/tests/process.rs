use armr_launcher::{Limits, Reason, Stop, Worker};
use std::{process::Command, thread, time::Duration};

const MODE: &str = "ARMR_OWNED_TEST_CHILD";
fn limits(ms: u64) -> Limits {
    Limits {
        timeout: Duration::from_millis(ms),
        poll: Duration::from_millis(5),
    }
}
fn worker(mode: &str) -> Command {
    let mut command = Command::new(std::env::current_exe().unwrap());
    command
        .args(["--exact", "child_entry", "--nocapture"])
        .env(MODE, mode);
    command
}
#[test]
fn child_entry() {
    match std::env::var(MODE).as_deref() {
        Ok("success") => std::process::exit(0),
        Ok("failure") => std::process::exit(42),
        Ok("wait") => thread::sleep(Duration::from_secs(10)),
        _ => {}
    }
}
#[test]
fn actual_child_success_and_failure_are_distinct() {
    for (mode, code) in [("success", 0), ("failure", 42)] {
        let outcome = Worker::start(worker(mode), limits(2000), Stop::default())
            .unwrap()
            .finish()
            .unwrap();
        assert_eq!(outcome.reason, Reason::Exited);
        assert_eq!(outcome.status.code(), Some(code));
    }
}
#[test]
fn deadline_terminates_live_worker() {
    let outcome = Worker::start(worker("wait"), limits(70), Stop::default())
        .unwrap()
        .finish()
        .unwrap();
    assert_eq!(outcome.reason, Reason::Deadline);
    assert!(!outcome.status.success());
}
#[test]
fn external_stop_terminates_owned_worker() {
    let stop = Stop::default();
    let controller = Worker::start(worker("wait"), limits(3000), stop.clone()).unwrap();
    let requester = thread::spawn(move || {
        thread::sleep(Duration::from_millis(20));
        stop.request();
    });
    let outcome = controller.finish().unwrap();
    requester.join().unwrap();
    assert_eq!(outcome.reason, Reason::StopRequested);
    assert!(!outcome.status.success());
}
#[test]
fn prestart_stop_and_bad_limits_refuse() {
    let stop = Stop::default();
    stop.request();
    assert!(Worker::start(worker("success"), limits(100), stop).is_err());
    assert!(Worker::start(worker("success"), limits(0), Stop::default()).is_err());
}

#[test]
fn exit_observed_after_stop_is_not_success_receipt() {
    let stop = Stop::default();
    let controller = Worker::start(worker("success"), limits(1000), stop.clone()).unwrap();
    thread::sleep(Duration::from_millis(100));
    stop.request();
    let outcome = controller.finish().unwrap();
    assert_eq!(outcome.reason, Reason::StopRequested);
}
