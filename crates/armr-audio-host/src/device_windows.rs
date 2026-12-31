use super::{open_stream, trace_open, DeviceThread};
use crate::engine::{DeviceInfo, Shared};
use cpal::traits::{DeviceTrait, HostTrait};
use std::{
    collections::BTreeMap,
    panic::{catch_unwind, AssertUnwindSafe},
    sync::{
        mpsc::{self, Receiver, Sender, SyncSender},
        Arc, OnceLock,
    },
    thread,
    time::Duration,
};

const REPLY_TIMEOUT: Duration = Duration::from_secs(10);
const CLOSE_TIMEOUT: Duration = Duration::from_secs(2);

type Make = fn(DeviceInfo) -> Arc<Shared>;

enum Request {
    Open {
        make: Make,
        reply: SyncSender<Result<(u64, Arc<Shared>), String>>,
    },
    Rate {
        reply: SyncSender<Option<u32>>,
    },
    Close {
        id: u64,
        ack: Option<SyncSender<()>>,
    },
}

// CPAL 0.15.3 retains its WASAPI endpoint enumerator for the process. The
// Windows host retains this DLL, so keep the owning COM thread alive as well.
// Streams still close when their last source/engine is dropped.
static OWNER: OnceLock<Result<Sender<Request>, String>> = OnceLock::new();

fn sender() -> Result<Sender<Request>, String> {
    let slot = OWNER.get_or_init(|| {
        let (tx, rx) = mpsc::channel();
        thread::Builder::new()
            .name("armr-audio-owner".into())
            .spawn(move || owner_loop(rx))
            .map(|_| tx)
            .map_err(|e| format!("cannot start audio owner thread: {e}"))
    });
    match slot {
        Ok(tx) => Ok(tx.clone()),
        Err(e) => Err(e.clone()),
    }
}

fn close_stream(streams: &mut BTreeMap<u64, cpal::Stream>, id: u64) {
    if let Some(stream) = streams.remove(&id) {
        let _ = catch_unwind(AssertUnwindSafe(move || drop(stream)));
    }
}

fn owner_loop(rx: Receiver<Request>) {
    let mut streams = BTreeMap::<u64, cpal::Stream>::new();
    let mut next_id = 1_u64;
    while let Ok(request) = rx.recv() {
        match request {
            Request::Open { make, reply } => {
                let result =
                    catch_unwind(AssertUnwindSafe(|| open_stream(make))).unwrap_or_else(|_| {
                        Err("audio device owner panicked while opening output".to_string())
                    });
                match result {
                    Ok((stream, shared)) => {
                        trace_open("source-opened");
                        let id = next_id;
                        match next_id.checked_add(1) {
                            Some(next) => {
                                next_id = next;
                                streams.insert(id, stream);
                                if reply.send(Ok((id, shared))).is_err() {
                                    // The requester timed out or left before admission.
                                    close_stream(&mut streams, id);
                                }
                            }
                            None => {
                                let _ = reply.send(Err(
                                    "audio stream identifier space exhausted".to_string()
                                ));
                            }
                        }
                    }
                    Err(error) => {
                        trace_open("open-stream-failed");
                        let _ = reply.send(Err(error));
                    }
                }
            }
            Request::Rate { reply } => {
                let rate = catch_unwind(AssertUnwindSafe(|| {
                    let host = cpal::default_host();
                    let device = host.default_output_device()?;
                    device
                        .default_output_config()
                        .ok()
                        .map(|config| config.sample_rate().0)
                }))
                .unwrap_or(None);
                let _ = reply.send(rate);
            }
            Request::Close { id, ack } => {
                close_stream(&mut streams, id);
                if let Some(ack) = ack {
                    let _ = ack.send(());
                }
            }
        }
    }
}

fn open(make: Make) -> Result<(u64, Arc<Shared>), String> {
    let owner = sender()?;
    // Rendezvous: admission transfers only when the caller actually receives it.
    // If the waiter times out during open, the owner immediately closes the stream.
    let (reply, response) = mpsc::sync_channel(0);
    owner
        .send(Request::Open { make, reply })
        .map_err(|_| "audio owner thread is unavailable".to_string())?;
    match response.recv_timeout(REPLY_TIMEOUT) {
        Ok(result) => result,
        Err(mpsc::RecvTimeoutError::Timeout) => {
            Err("audio device did not start within 10 seconds".to_string())
        }
        Err(mpsc::RecvTimeoutError::Disconnected) => {
            Err("audio owner thread is unavailable".to_string())
        }
    }
}

pub(super) fn preferred_output_rate() -> Option<u32> {
    let owner = sender().ok()?;
    let (reply, response) = mpsc::sync_channel(1);
    owner.send(Request::Rate { reply }).ok()?;
    response.recv_timeout(REPLY_TIMEOUT).ok().flatten()
}

fn close(id: u64) {
    let Ok(owner) = sender() else {
        return;
    };
    let (ack, closed) = mpsc::sync_channel(1);
    if owner.send(Request::Close { id, ack: Some(ack) }).is_ok() {
        // Best effort: do not deadlock teardown on a busy or broken backend.
        let _ = closed.recv_timeout(CLOSE_TIMEOUT);
    }
}

impl DeviceThread {
    pub fn start(make: Make) -> Result<Self, String> {
        trace_open("device-thread-start");
        let (id, shared) = open(make)?;
        Ok(Self {
            shared,
            id: Some(id),
        })
    }

    pub fn shared(&self) -> &Arc<Shared> {
        &self.shared
    }
}

impl Drop for DeviceThread {
    fn drop(&mut self) {
        if let Some(id) = self.id.take() {
            close(id);
        }
    }
}
