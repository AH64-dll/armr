use super::*;
struct Ram(Mutex<Vec<u8>>);
impl Memory for Ram {
    fn read(&self, p: u64, b: &mut [u8]) -> bool {
        let m = lock(&self.0);
        let Some(v) = m.get(p as usize..).and_then(|r| r.get(..b.len())) else {
            return false;
        };
        b.copy_from_slice(v);
        true
    }
    fn write(&self, p: u64, b: &[u8]) -> bool {
        let mut m = lock(&self.0);
        let Some(v) = m.get_mut(p as usize..).and_then(|r| r.get_mut(..b.len())) else {
            return false;
        };
        v.copy_from_slice(b);
        true
    }
}
fn val(m: &Ram, p: usize) -> u64 {
    u64::from_le_bytes(lock(&m.0)[p..p + 8].try_into().unwrap())
}
fn setup() -> (Session, Arc<Engine>, Ram, u64) {
    let e = Arc::new(Engine::manual(48_000, 2));
    let d = e.clone();
    let s = Session::new(move || Ok(d.clone()));
    let m = Ram(Mutex::new(vec![0; 512]));
    s.call(Op::Create, [8, 0, 0, 0], &m).unwrap();
    let b = val(&m, 8);
    (s, e, m, b)
}
fn open(s: &Session, m: &Ram, b: u64) -> u64 {
    s.call(Op::Open, [b, 16, 0, 0], m).unwrap();
    val(m, 16)
}
#[test]
fn stereo_output_controls_emit_guest_pcm_and_do_not_fake_progress() {
    let (s, e, m, b) = setup();
    for (op, v) in [(Op::Format, 1), (Op::SampleRate, 24_000), (Op::Channels, 2)] {
        s.call(op, [b, v, 0, 0], &m).unwrap();
    }
    let h = open(&s, &m, b);
    s.call(Op::Delete, [b, 0, 0, 0], &m).unwrap();
    let pcm = [8192i16, -8192, 16384, -16384]
        .into_iter()
        .flat_map(i16::to_le_bytes)
        .collect::<Vec<_>>();
    m.write(64, &pcm);
    assert_eq!(s.call(Op::Write, [h, 64, 2, 0], &m), Ok(2));
    assert_eq!(e.pump(1), [0., 0.]);
    assert_eq!(s.call(Op::Written, [h, 0, 0, 0], &m), Ok(2));
    assert_eq!(s.call(Op::ReadFrames, [h, 0, 0, 0], &m), Ok(0));
    s.call(Op::Start, [h, 0, 0, 0], &m).unwrap();
    assert_eq!(e.pump(1), [0.25, -0.25]);
    s.call(Op::Pause, [h, 0, 0, 0], &m).unwrap();
    assert_eq!(e.pump(1), [0., 0.]);
    s.call(Op::Start, [h, 0, 0, 0], &m).unwrap();
    s.call(Op::Stop, [h, 0, 0, 0], &m).unwrap();
    assert_eq!(s.call(Op::State, [h, 0, 0, 0], &m), Ok(i64::from(STOPPING)));
    assert_eq!(e.pump(3), [0.375, -0.375, 0.5, -0.5, 0.5, -0.5]);
    assert_eq!(s.call(Op::State, [h, 0, 0, 0], &m), Ok(i64::from(STOPPED)));
    assert_eq!(s.call(Op::ReadFrames, [h, 0, 0, 0], &m), Ok(2));
    assert_eq!(s.call(Op::Close, [h, 0, 0, 0], &m), Ok(0));
    assert_eq!(s.call(Op::Start, [h, 0, 0, 0], &m), Err(INVALID_HANDLE));
}
#[test]
fn packed_i24_and_i32_read_exact_guest_frames_and_keep_the_signed_low_bit() {
    for (format, width, scale) in [(3, 3usize, 8_388_608.0), (4, 4, 2_147_483_648.0)] {
        let (s, e, m, b) = setup();
        s.call(Op::Format, [b, format, 0, 0], &m).unwrap();
        let h = open(&s, &m, b);
        assert_eq!(s.call(Op::GetFormat, [h, 0, 0, 0], &m), Ok(format as i64));
        // An exactly bounded stereo frame: consuming a padded fourth byte
        // for a packed sample would read past the end of guest memory.
        let pcm: Vec<_> = [-1i32, 1]
            .into_iter()
            .flat_map(|n| n.to_le_bytes().into_iter().take(width))
            .collect();
        let addr = 512 - pcm.len() as u64;
        assert!(m.write(addr, &pcm));
        assert_eq!(s.call(Op::Write, [h, addr, 1, 0], &m), Ok(1));
        s.call(Op::Start, [h, 0, 0, 0], &m).unwrap();
        assert_eq!(e.pump(1), [-1.0 / scale, 1.0 / scale]);
    }
}
#[test]
fn unsupported_capture_callbacks_offload_and_bad_memory_fail_without_opening() {
    let (s, _e, m, b) = setup();
    for (op, v, err, reset) in [
        (Op::Direction, 1, UNIMPLEMENTED, 0),
        (Op::DataCallback, 42, UNIMPLEMENTED, 0),
        (Op::ErrorCallback, 42, UNIMPLEMENTED, 0),
        (Op::Sharing, 9, ILLEGAL, 1),
        (Op::Performance, 13, UNAVAILABLE, 10),
        (Op::Device, 5, UNAVAILABLE, 0),
        (Op::Format, 99, INVALID_FORMAT, 0),
        (Op::SampleRate, 2, INVALID_RATE, 0),
        (Op::Capacity, u32::MAX as u64, OUT_OF_RANGE, 0),
    ] {
        s.call(op, [b, v, 0, 0], &m).unwrap();
        m.write(16, &u64::MAX.to_le_bytes());
        assert_eq!(s.call(Op::Open, [b, 16, 0, 0], &m), Err(err));
        assert_eq!(val(&m, 16), 0);
        s.call(op, [b, reset, 0, 0], &m).unwrap();
    }
    assert_eq!(s.call(Op::Open, [b, 0, 0, 0], &m), Err(NULL));
    assert_eq!(s.call(Op::Create, [5000, 0, 0, 0], &m), Err(ILLEGAL));
    let h = open(&s, &m, b);
    assert_eq!(s.call(Op::GetFormat, [h, 0, 0, 0], &m), Ok(2));
    assert_eq!(s.call(Op::Write, [h, u64::MAX - 1, 2, 0], &m), Err(ILLEGAL));
    assert_eq!(s.call(Op::Write, [h, 7000, 2, 0], &m), Err(ILLEGAL));
    assert_eq!(s.call(Op::Read, [h, 64, 1, 0], &m), Err(UNIMPLEMENTED));
    assert_eq!(
        s.call(Op::Timestamp, [h, 0, 32, 48], &m),
        Err(UNIMPLEMENTED)
    );
}
#[test]
fn bounded_backpressure_flush_disconnect_and_session_teardown() {
    let (s, e, m, b) = setup();
    let h = open(&s, &m, b);
    let c = |op, a| s.call(op, a, &m);
    assert_eq!(c(Op::SetSize, [h, 2, 0, 0]), Ok(2));
    assert_eq!(c(Op::Write, [h, 64, 8, 0]), Ok(2));
    assert_eq!(c(Op::Write, [h, 64, 3, 1_000_000]), Ok(0));
    assert_eq!(c(Op::Wait, [h, OPEN as u64, 40, 0]), Err(TIMEOUT));
    assert_eq!(c(Op::Flush, [h, 0, 0, 0]), Ok(0));
    assert_eq!(c(Op::Written, [h, 0, 0, 0]), Ok(2));
    assert_eq!(c(Op::ReadFrames, [h, 0, 0, 0]), Ok(0));
    assert_eq!(c(Op::Write, [h, 64, 2, 0]), Ok(2));
    e.shared().mark_device_lost();
    assert_eq!(c(Op::State, [h, 0, 0, 0]), Ok(i64::from(LOST)));
    assert_eq!(c(Op::Write, [h, 64, 2, 0]), Err(DISCONNECTED));
    s.cancel();
    assert_eq!(c(Op::Start, [h, 0, 0, 0]), Err(INVALID_HANDLE));
    assert_eq!(c(Op::Create, [8, 0, 0, 0]), Err(INVALID_HANDLE));
}

#[test]
fn float_output_survives_another_stream_closing_and_waits_cancel() {
    use std::sync::mpsc;
    let (s, e, m, b) = setup();
    let first = open(&s, &m, b);
    let second = open(&s, &m, b);
    assert_ne!(first, second);
    s.call(Op::Close, [first, 0, 0, 0], &m).unwrap();
    let pcm = [0.125f32, -0.375]
        .into_iter()
        .flat_map(f32::to_le_bytes)
        .collect::<Vec<_>>();
    m.write(64, &pcm);
    s.call(Op::Write, [second, 64, 1, 0], &m).unwrap();
    s.call(Op::Start, [second, 0, 0, 0], &m).unwrap();
    assert_eq!(e.pump(1), [0.125, -0.375]);
    s.call(Op::Pause, [second, 0, 0, 0], &m).unwrap();
    s.call(Op::SetSize, [second, 1, 0, 0], &m).unwrap();
    s.call(Op::Write, [second, 64, 1, 0], &m).unwrap();
    // Synchronize a 30 s state wait at its first guest output, not with sleeps.
    struct Signal<'a>(&'a Ram, mpsc::SyncSender<()>);
    impl Memory for Signal<'_> {
        fn read(&self, p: u64, data: &mut [u8]) -> bool {
            self.0.read(p, data)
        }
        fn write(&self, p: u64, data: &[u8]) -> bool {
            let result = self.0.write(p, data);
            let _ = self.1.try_send(());
            result
        }
    }
    std::thread::scope(|threads| {
        let (ready, rcv) = mpsc::sync_channel(1);
        let waiting = threads.spawn(|| {
            let mem = Signal(&m, ready);
            s.call(Op::Wait, [second, PAUSED as u64, 32, 30_000_000_000], &mem)
        });
        let writing = threads.spawn(|| s.call(Op::Write, [second, 64, 1, 30_000_000_000], &m));
        rcv.recv_timeout(Duration::from_secs(2)).unwrap();
        s.cancel();
        assert!(matches!(
            waiting.join().unwrap(),
            Ok(0) | Err(INVALID_HANDLE)
        ));
        assert_eq!(writing.join().unwrap(), Err(INVALID_HANDLE));
    });
    assert_eq!(e.pump(1), [0., 0.]);
}

#[test]
fn default_callback_frames_report_the_actual_scheduled_quantum() {
    for requested in [0, 8] {
        let (s, _e, m, b) = setup();
        s.managed.store(true, Ordering::Release);
        s.call(Op::DataCallback, [b, 0x1000, 0, 0], &m).unwrap();
        if requested != 0 {
            s.call(Op::CallbackFrames, [b, requested, 0, 0], &m)
                .unwrap();
        }
        let h = open(&s, &m, b);
        let frames = s.call(Op::GetCallbackFrames, [h, 0, 0, 0], &m).unwrap();
        assert_eq!(frames, if requested == 0 { 240 } else { 8 });
        s.call(Op::Start, [h, 0, 0, 0], &m).unwrap();
        let work = s.next_work(0).unwrap();
        assert_eq!(i64::from(work.frames), frames);
        s.finish_work(work, 1, &vec![0; work.bytes as usize]);
        s.call(Op::Pause, [h, 0, 0, 0], &m).unwrap();
        s.call(Op::Close, [h, 0, 0, 0], &m).unwrap();
    }
}
#[test]
fn callback_work_obeys_guest_stop_and_no_write_then_pause_restarts() {
    let (s, e, m, b) = setup();
    s.managed.store(true, Ordering::Release);
    for (op, v) in [(Op::Channels, 2), (Op::Format, 1), (Op::CallbackFrames, 8)] {
        s.call(op, [b, v, 0, 0], &m).unwrap();
    }
    s.call(Op::DataCallback, [b, 0x1000, 0x8181, 0], &m)
        .unwrap();
    let h = open(&s, &m, b);
    assert_eq!(s.call(Op::Write, [h, 64, 1, 0], &m), Err(INVALID_STATE));
    s.call(Op::Start, [h, 0, 0, 0], &m).unwrap();
    let w = s.next_work(0).unwrap();
    assert_eq!(
        (w.stream, w.function, w.user, w.frames, w.bytes),
        (h, 0x1000, 0x8181, 8, 32)
    );
    let block = [0i16, 8192]
        .repeat(8)
        .into_iter()
        .flat_map(i16::to_le_bytes)
        .collect::<Vec<_>>();
    s.finish_work(w, 1, &block);
    assert_eq!(s.call(Op::State, [h, 0, 0, 0], &m), Ok(4));
    assert_eq!(e.pump(8), [0., 0.25].repeat(8));
    s.call(Op::Pause, [h, 0, 0, 0], &m).unwrap();
    s.call(Op::Start, [h, 0, 0, 0], &m).unwrap();
    let w = s.next_work(h).unwrap();
    s.call(Op::Stop, [h, 0, 0, 0], &m).unwrap();
    s.finish_work(w, 0, &block);
    assert_eq!(s.call(Op::Written, [h, 0, 0, 0], &m), Ok(8));
    assert_eq!(e.pump(8), [0., 0.].repeat(8));
}
#[test]
fn outside_close_waits_for_inflight_guest_and_discards_returned_data() {
    let (s, e, m, b) = setup();
    s.managed.store(true, Ordering::Release);
    let s = Arc::new(s);
    let m = Arc::new(m);
    s.call(Op::DataCallback, [b, 0x400, 0, 0], &*m).unwrap();
    s.call(Op::CallbackFrames, [b, 8, 0, 0], &*m).unwrap();
    let h = open(&s, &m, b);
    s.call(Op::Start, [h, 0, 0, 0], &*m).unwrap();
    let w = s.next_work(0).unwrap();
    let sc = s.clone();
    let mem = m.clone();
    let (done, wait) = std::sync::mpsc::channel();
    let handle = std::thread::spawn(move || {
        done.send(sc.call(Op::Close, [h, 0, 0, 0], &*mem)).unwrap();
    });
    let until = Instant::now() + Duration::from_secs(2);
    while s.call(Op::State, [h, 0, 0, 0], &*m) != Ok(i64::from(CLOSED)) {
        assert!(Instant::now() < until);
        std::thread::yield_now();
    }
    assert!(wait.try_recv().is_err());
    s.finish_work(w, 0, &vec![12; w.bytes as usize]);
    assert_eq!(wait.recv_timeout(Duration::from_secs(2)).unwrap(), Ok(0));
    handle.join().unwrap();
    assert_eq!(s.call(Op::Start, [h, 0, 0, 0], &*m), Err(INVALID_HANDLE));
    assert_eq!(e.pump(8), [0., 0.].repeat(8));
}
