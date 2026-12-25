use armr_bionic::{Errno, Services};
use armr_memory::{AddressSpace, Permissions};
use armr_platform::{Clock, ClockSource, SystemClocks};
use std::{
    sync::{mpsc, Arc, Mutex},
    thread,
    time::Duration,
};

const TP: u64 = 0x1000;
const OBJ: u64 = 0x2000;
fn args(a: u64, b: u64, c: u64) -> [u64; 6] {
    [a, b, c, 0, 0, 0]
}
fn setup() -> (
    Arc<Services<SystemClocks>>,
    Arc<Mutex<AddressSpace>>,
    u32,
    u32,
) {
    let s = Arc::new(Services::new(SystemClocks));
    let mut m = AddressSpace::new(1024, 4);
    m.map(TP, 128, Permissions::RW, &[]).unwrap();
    m.map(OBJ, 256, Permissions::RW, &[]).unwrap();
    let m = Arc::new(Mutex::new(m));
    let a = s.attach_thread_at(TP, &m).unwrap();
    let b = s.attach_thread_at(TP + 64, &m).unwrap();
    (s, m, a, b)
}
#[test]
fn recursive_mutex_and_condition_timeout_reacquires_and_no_phantom_signal() {
    let (s, m, a, b) = setup();
    let c = |t, n, x| s.invoke(t, n, x, &m).unwrap();
    let attr = OBJ + 64;
    let mutex = OBJ;
    let cond = OBJ + 16;
    let timeout = OBJ + 128;
    assert_eq!(c(a, "pthread_mutexattr_init", args(attr, 0, 0)), 0);
    assert_eq!(c(a, "pthread_mutexattr_settype", args(attr, 1, 0)), 0);
    assert_eq!(c(a, "pthread_mutex_init", args(mutex, attr, 0)), 0);
    assert_eq!(c(a, "pthread_mutex_lock", args(mutex, 0, 0)), 0);
    assert_eq!(c(a, "pthread_mutex_lock", args(mutex, 0, 0)), 0);
    assert_eq!(c(b, "pthread_mutex_trylock", args(mutex, 0, 0)), 16);
    assert_eq!(c(b, "pthread_mutex_unlock", args(mutex, 0, 0)), 1);
    assert_eq!(c(a, "pthread_mutex_destroy", args(mutex, 0, 0)), 16);
    assert_eq!(c(a, "pthread_mutex_unlock", args(mutex, 0, 0)), 0);
    assert_eq!(c(b, "pthread_mutex_trylock", args(mutex, 0, 0)), 16);
    assert_eq!(c(a, "pthread_cond_init", args(cond, 0, 0)), 0);
    assert_eq!(c(b, "pthread_cond_signal", args(cond, 0, 0)), 0);
    // Already-expired absolute deadline; no waiter existed when signal arrived.
    m.lock().unwrap().write(timeout, &[0; 16]).unwrap();
    assert_eq!(
        c(a, "pthread_cond_timedwait", args(cond, mutex, timeout)),
        110
    );
    assert_eq!(c(b, "pthread_mutex_trylock", args(mutex, 0, 0)), 16);
    assert_eq!(c(a, "pthread_mutex_unlock", args(mutex, 0, 0)), 0);
    assert_eq!(c(a, "pthread_mutex_destroy", args(mutex, 0, 0)), 0);
    assert_eq!(c(a, "pthread_mutex_lock", args(mutex, 0, 0)), 22);
    assert_eq!(c(a, "pthread_cond_destroy", args(cond, 0, 0)), 0);
}
#[test]
fn condition_wait_releases_mutex_enqueues_before_signal_then_reacquires() {
    let (s, m, a, b) = setup();
    let mu = OBJ;
    let cond = OBJ + 16;
    let timeout = OBJ + 128;
    let now = SystemClocks.now(Clock::Realtime).unwrap();
    let mut ts = [0; 16];
    ts[..8].copy_from_slice(&(now.seconds + 3).to_le_bytes());
    m.lock().unwrap().write(timeout, &ts).unwrap();
    let c = |t, n, x| s.invoke(t, n, x, &m).unwrap();
    assert_eq!(c(a, "pthread_mutex_init", args(mu, 0, 0)), 0);
    assert_eq!(c(a, "pthread_cond_init", args(cond, 0, 0)), 0);
    let (send, recv) = mpsc::channel();
    let worker = {
        let s = s.clone();
        let m = m.clone();
        thread::spawn(move || {
            assert_eq!(s.invoke(a, "pthread_mutex_lock", args(mu, 0, 0), &m), Ok(0));
            send.send(()).unwrap();
            let rc = s
                .invoke(a, "pthread_cond_timedwait", args(cond, mu, timeout), &m)
                .unwrap();
            assert_eq!(rc, 0);
            assert_eq!(
                s.invoke(a, "pthread_mutex_unlock", args(mu, 0, 0), &m),
                Ok(0)
            );
        })
    };
    recv.recv_timeout(Duration::from_secs(1)).unwrap();
    // Lock waits for atomic release by condition waiter, so the notification
    // cannot be lost even if it arrives immediately after the guest release.
    assert_eq!(c(b, "pthread_mutex_lock", args(mu, 0, 0)), 0);
    assert_eq!(c(b, "pthread_cond_destroy", args(cond, 0, 0)), 16);
    assert_eq!(c(b, "pthread_cond_signal", args(cond, 0, 0)), 0);
    assert_eq!(c(b, "pthread_mutex_unlock", args(mu, 0, 0)), 0);
    worker.join().unwrap();
    assert_eq!(c(a, "pthread_cond_destroy", args(cond, 0, 0)), 0);
}
#[test]
fn semaphores_real_wait_post_timeout_and_overflow_preserve_errno_convention() {
    let (s, m, a, b) = setup();
    let sem = OBJ;
    let timeout = OBJ + 128;
    let call = |t, n, x| s.invoke(t, n, x, &m).unwrap();
    assert_eq!(call(a, "sem_post", args(sem, 0, 0)), u64::MAX);
    assert_eq!(call(a, "sem_init", args(sem, 0, 0)), 0);
    assert_eq!(call(a, "sem_trywait", args(sem, 0, 0)), u64::MAX);
    let errno = |at| {
        let mut b = [0; 4];
        m.lock().unwrap().read(at, &mut b).unwrap();
        i32::from_le_bytes(b)
    };
    assert_eq!(errno(TP), Errno::AGAIN.0);
    assert_eq!(call(a, "sem_timedwait", args(sem, timeout, 0)), u64::MAX);
    assert_eq!(errno(TP), 110);
    let (send, recv) = mpsc::channel();
    let t = {
        let s = s.clone();
        let m = m.clone();
        thread::spawn(move || {
            send.send(()).unwrap();
            s.invoke(a, "sem_wait", args(sem, 0, 0), &m).unwrap()
        })
    };
    recv.recv_timeout(Duration::from_secs(1)).unwrap();
    assert_eq!(call(b, "sem_post", args(sem, 0, 0)), 0);
    assert_eq!(t.join().unwrap(), 0);
    assert_eq!(call(a, "sem_destroy", args(sem, 0, 0)), 0);
    assert_eq!(call(a, "sem_init", args(sem, 0, i32::MAX as u64)), 0);
    assert_eq!(call(b, "sem_post", args(sem, 0, 0)), u64::MAX);
    assert_eq!(errno(TP + 64), 75);
}

#[test]
fn real_rwlock_allows_shared_reads_excludes_writer_and_checks_owner() {
    let (s, m, a, b) = setup();
    let lock = OBJ;
    let c = |t, n, x| s.invoke(t, n, x, &m).unwrap();
    assert_eq!(c(a, "pthread_rwlock_init", args(lock, 0, 0)), 0);
    assert_eq!(c(a, "pthread_rwlock_rdlock", args(lock, 0, 0)), 0);
    assert_eq!(c(b, "pthread_rwlock_tryrdlock", args(lock, 0, 0)), 0);
    assert_eq!(c(a, "pthread_rwlock_rdlock", args(lock, 0, 0)), 0);
    assert_eq!(c(a, "pthread_rwlock_wrlock", args(lock, 0, 0)), 35);
    assert_eq!(c(a, "pthread_rwlock_destroy", args(lock, 0, 0)), 16);
    assert_eq!(c(a, "pthread_rwlock_unlock", args(lock, 0, 0)), 0);
    assert_eq!(c(b, "pthread_rwlock_unlock", args(lock, 0, 0)), 0);
    let (ready, started) = mpsc::channel();
    let worker = {
        let s = s.clone();
        let m = m.clone();
        thread::spawn(move || {
            ready.send(()).unwrap();
            assert_eq!(
                s.invoke(b, "pthread_rwlock_wrlock", args(lock, 0, 0), &m),
                Ok(0)
            );
            assert_eq!(
                s.invoke(b, "pthread_rwlock_rdlock", args(lock, 0, 0), &m),
                Ok(35)
            );
            assert_eq!(
                s.invoke(b, "pthread_rwlock_unlock", args(lock, 0, 0), &m),
                Ok(0)
            );
        })
    };
    started.recv_timeout(Duration::from_secs(1)).unwrap();
    assert_eq!(c(a, "pthread_rwlock_unlock", args(lock, 0, 0)), 0);
    worker.join().unwrap();
    assert_eq!(c(a, "pthread_rwlock_trywrlock", args(lock, 0, 0)), 0);
    assert_eq!(c(b, "pthread_rwlock_tryrdlock", args(lock, 0, 0)), 16);
    assert_eq!(c(b, "pthread_rwlock_unlock", args(lock, 0, 0)), 1);
    assert_eq!(c(a, "pthread_rwlock_unlock", args(lock, 0, 0)), 0);
    assert_eq!(c(a, "pthread_rwlock_destroy", args(lock, 0, 0)), 0);
    assert_eq!(c(a, "pthread_rwlock_tryrdlock", args(lock, 0, 0)), 22);
}
#[test]
fn static_recursive_and_errorcheck_initializers_are_honored() {
    // LP64 bionic keeps the type in bits 14-15 of the first word:
    // PTHREAD_RECURSIVE_MUTEX_INITIALIZER_NP and its ERRORCHECK sibling.
    let (s, m, a, b) = setup();
    let c = |t, n, x| s.invoke(t, n, x, &m).unwrap();
    let (recursive, errorcheck, unknown) = (OBJ, OBJ + 40, OBJ + 80);
    for (at, word) in [(recursive, 1u32 << 14), (errorcheck, 2 << 14), (unknown, 7)] {
        m.lock().unwrap().write(at, &word.to_le_bytes()).unwrap();
    }
    assert_eq!(c(a, "pthread_mutex_lock", args(recursive, 0, 0)), 0);
    assert_eq!(c(a, "pthread_mutex_lock", args(recursive, 0, 0)), 0);
    assert_eq!(c(a, "pthread_mutex_unlock", args(recursive, 0, 0)), 0);
    assert_eq!(c(b, "pthread_mutex_trylock", args(recursive, 0, 0)), 16);
    assert_eq!(c(a, "pthread_mutex_unlock", args(recursive, 0, 0)), 0);
    assert_eq!(c(b, "pthread_mutex_trylock", args(recursive, 0, 0)), 0);
    assert_eq!(c(a, "pthread_mutex_lock", args(errorcheck, 0, 0)), 0);
    assert_eq!(c(a, "pthread_mutex_lock", args(errorcheck, 0, 0)), 35);
    assert_eq!(c(a, "pthread_mutex_lock", args(unknown, 0, 0)), 22);
}
#[test]
fn init_replaces_an_idle_object_left_in_reused_memory() {
    // Bionic's *_init overwrites whatever is there; guests reuse memory (and
    // object pools) without calling *_destroy first.
    let (s, m, a, b) = setup();
    let c = |t, n, x| s.invoke(t, n, x, &m).unwrap();
    let attr = OBJ + 64;
    assert_eq!(c(a, "pthread_mutex_init", args(OBJ, 0, 0)), 0);
    assert_eq!(c(a, "pthread_mutexattr_init", args(attr, 0, 0)), 0);
    assert_eq!(c(a, "pthread_mutexattr_init", args(attr, 0, 0)), 0);
    assert_eq!(c(a, "pthread_mutexattr_settype", args(attr, 1, 0)), 0);
    assert_eq!(c(a, "pthread_mutex_init", args(OBJ, attr, 0)), 0);
    // The new recursive type took effect.
    assert_eq!(c(a, "pthread_mutex_lock", args(OBJ, 0, 0)), 0);
    assert_eq!(c(a, "pthread_mutex_lock", args(OBJ, 0, 0)), 0);
    // A held object is not idle; state other threads rely on is not dropped.
    assert_eq!(c(b, "pthread_mutex_init", args(OBJ, 0, 0)), 16);
    assert_eq!(c(a, "pthread_mutex_unlock", args(OBJ, 0, 0)), 0);
    assert_eq!(c(a, "pthread_mutex_unlock", args(OBJ, 0, 0)), 0);
    // Same address, different kinds of object in turn.
    for name in ["pthread_cond_init", "pthread_rwlock_init", "sem_init"] {
        assert_eq!(c(a, name, args(OBJ, 0, 1)), 0, "{name}");
        assert_eq!(c(a, name, args(OBJ, 0, 1)), 0, "{name} again");
    }
    assert_eq!(c(b, "sem_trywait", args(OBJ, 0, 0)), 0);
}
