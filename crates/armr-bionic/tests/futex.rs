use armr_bionic::{futex::Futexes, Errno};
use std::{
    sync::{mpsc, Arc},
    thread,
    time::Duration,
};
#[test]
fn compare_before_sleep_and_validate_address() {
    let f = Futexes::default();
    assert_eq!(f.wait(4, 1, None, |_| Ok(2)), Err(Errno::AGAIN));
    assert_eq!(
        f.wait(4, 1, Some(Duration::ZERO), |_| Ok(1)),
        Err(Errno(110))
    );
    assert_eq!(f.wake(8, 8, |_| Ok(1)), Ok(0));
    assert_eq!(f.wait(2, 1, None, |_| unreachable!()), Err(Errno::INVAL));
    assert_eq!(f.wake(4, 1, |_| Err(Errno::FAULT)), Err(Errno::FAULT));
}
#[test]
fn two_waiters_one_wake_then_stop() {
    let f = Arc::new(Futexes::default());
    let (send, recv) = mpsc::channel();
    let (done, events) = mpsc::channel();
    let mut joins = Vec::new();
    for _ in 0..2 {
        let f = f.clone();
        let send = send.clone();
        let done = done.clone();
        joins.push(thread::spawn(move || {
            let r = f.wait(0x1000, 88, Some(Duration::from_secs(3)), |_| {
                send.send(()).unwrap();
                Ok(88)
            });
            done.send(r).unwrap();
        }));
    }
    // The notification happens while the waiter holds the registration lock,
    // so wake cannot race between its comparison and queue publication.
    for _ in 0..2 {
        recv.recv_timeout(Duration::from_secs(2)).unwrap();
    }
    assert_eq!(f.wake(0x1000, 0, |_| Ok(0)), Ok(0));
    assert_eq!(f.wake(0x1000, 1, |_| Ok(0)), Ok(1));
    assert_eq!(events.recv_timeout(Duration::from_secs(2)).unwrap(), Ok(()));
    f.stop();
    assert_eq!(
        events.recv_timeout(Duration::from_secs(2)).unwrap(),
        Err(Errno::INTR)
    );
    for j in joins {
        j.join().unwrap();
    }
    assert_eq!(f.wait(0x1000, 88, None, |_| Ok(88)), Err(Errno::INTR));
}
#[test]
fn old_allocation_waiter_is_not_woken_by_reused_virtual_address() {
    let f = Arc::new(Futexes::default());
    let (start, ready) = mpsc::channel();
    let worker = {
        let f = f.clone();
        thread::spawn(move || {
            f.wait_identified(4, 0, Some(Duration::from_secs(2)), |_| {
                start.send(()).unwrap();
                Ok((0, 1))
            })
        })
    };
    ready.recv_timeout(Duration::from_secs(1)).unwrap();
    assert_eq!(f.wake_identified(4, 1, |_| Ok((1, 2))), Ok(0));
    assert_eq!(f.pending(4), 1);
    f.stop();
    assert_eq!(worker.join().unwrap(), Err(Errno::INTR));
}
