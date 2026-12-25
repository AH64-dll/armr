//! Offline CPU-window oracle for the original first-party NativeActivity source only.

use crate::{Driver, Fault, Media};
use armr_android::{
    native::{Delivery, NativeActivity},
    Event, Phase,
};
use armr_cpu::owned::Registers;
use armr_input::{PointerAction, Viewport};
use armr_memory::{AddressSpace, Permissions};
use std::path::Path;
const PIX: u64 = 0x3800_0000;
const WINDOW: u64 = 0x5749_4e01;
const WIDTH: usize = 8;
const HEIGHT: usize = 8;
const STRIDE: usize = 10;
const SURFACE: usize = HEIGHT * STRIDE * 4;
#[derive(Default)]
struct Window {
    configured: bool,
    locked: bool,
    frames: Vec<Vec<u8>>,
}
impl Media for Window {
    fn imports(&self) -> &'static [&'static str] {
        &[
            "ANativeWindow_setBuffersGeometry",
            "ANativeWindow_lock",
            "ANativeWindow_unlockAndPost",
        ]
    }
    fn bind_imports(&mut self, entries: &[(&'static str, u64)]) -> Result<(), Fault> {
        if entries.len() != self.imports().len()
            || entries
                .iter()
                .zip(self.imports())
                .any(|((name, address), expected)| {
                    name != expected || *address == 0 || address % 4 != 0
                })
        {
            return Err(Fault::InvalidMedia);
        }
        Ok(())
    }
    fn install(&mut self, m: &mut AddressSpace) -> Result<(), Fault> {
        m.map(PIX, SURFACE, Permissions::RW, &[])
            .map_err(|_| Fault::Memory)
    }
    fn call(&mut self, name: &str, r: &mut Registers, m: &mut AddressSpace) -> Result<(), Fault> {
        let [w, p, c]: [u64; 3] = r.x[..3].try_into().unwrap();
        if w != WINDOW {
            return Err(Fault::Service("window handle"));
        }
        match name {
            "ANativeWindow_setBuffersGeometry"
                if p as u32 == 0 && c as u32 == 0 && r.x[3] as u32 == 1 =>
            {
                self.configured = true;
            }
            "ANativeWindow_lock" if self.configured && !self.locked && c == 0 => {
                let mut b = [0; 48];
                for (i, v) in [WIDTH as u32, HEIGHT as u32, STRIDE as u32, 1]
                    .into_iter()
                    .enumerate()
                {
                    b[4 * i..4 * i + 4].copy_from_slice(&v.to_le_bytes());
                }
                b[16..24].copy_from_slice(&PIX.to_le_bytes());
                m.write(p, &b).map_err(|_| Fault::Memory)?;
                m.write(PIX, &[0xa5; SURFACE]).map_err(|_| Fault::Memory)?;
                self.locked = true;
            }
            "ANativeWindow_unlockAndPost" if self.locked && self.frames.len() < 16 => {
                let mut b = vec![0; SURFACE];
                m.read(PIX, &mut b).map_err(|_| Fault::Memory)?;
                self.frames.push(b);
                self.locked = false;
            }
            _ => return Err(Fault::Service("window operation")),
        }
        r.x[0] = 0;
        Ok(())
    }
}
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Receipt {
    pub posts: usize,
    pub pixels: usize,
    pub handled: u64,
    pub saved: Vec<u8>,
    pub destroyed: usize,
}
fn expect(ok: bool, e: &'static str) -> Result<(), Fault> {
    if ok {
        Ok(())
    } else {
        Err(Fault::Service(e))
    }
}
fn check_frame(b: Option<&Vec<u8>>, color: [u8; 4]) -> Result<(), Fault> {
    let b = b.ok_or(Fault::Service("missing guest framebuffer"))?;
    expect(b.len() == SURFACE, "surface length")?;
    for y in 0..HEIGHT {
        for x in 0..STRIDE {
            let c = if x >= WIDTH {
                [0xa5; 4]
            } else if x < 2 && y < 2 {
                [245, 226, 74, 255]
            } else if x >= 6 && y >= 6 {
                [199, 52, 160, 255]
            } else {
                color
            };
            let o = 4 * (y * STRIDE + x);
            expect(
                b[o..o + 4] == c,
                "guest frame pixels/orientation or padding",
            )?;
        }
    }
    Ok(())
}
fn drive(h: &mut Driver<Window>, restored: bool, saved: Option<&[u8]>) -> Result<Vec<u8>, Fault> {
    let mut a: NativeActivity = h.create(saved)?;
    expect(
        h.allocations() == 1,
        "unexpected allocation count after create",
    )?;
    let q = h.queue();
    for (e, want) in [
        (Event::Start, Delivery::NotRegistered),
        (Event::WindowCreated(WINDOW), Delivery::Called),
        (Event::InputQueueCreated(q), Delivery::Called),
        (Event::Focus(true), Delivery::NotRegistered),
        (Event::Resume, Delivery::Called),
    ] {
        expect(h.event(&mut a, e)? == want, "unexpected callback delivery")?
    }
    let orange = [201, 85, 38, 255];
    check_frame(
        h.media().frames.last(),
        if restored { orange } else { [22, 84, 151, 255] },
    )?;
    if !restored {
        let count = h.media().frames.len();
        let v = Viewport::new(8, 8).map_err(|_| Fault::Input)?;
        for (action, time) in [(PointerAction::Down, 100), (PointerAction::Up, 120)] {
            h.pointer(&a, action, (4, 4), v, time)?
        }
        expect(
            h.pump(&a)? && !h.pump(&a)? && h.handled() == 2 && h.media().frames.len() == count + 1,
            "gesture/post count",
        )?;
        check_frame(h.media().frames.last(), orange)?;
    }
    // A queued, undelivered tap may not act after focus returns. A stale tap
    // would flip the phase a second time and corrupt the save oracle below.
    let view = Viewport::new(8, 8).map_err(|_| Fault::Input)?;
    for (action, timestamp) in [(PointerAction::Down, 200), (PointerAction::Up, 230)] {
        h.pointer(&a, action, (3, 3), view, timestamp)?;
    }
    h.event(&mut a, Event::Focus(false))?;
    h.event(&mut a, Event::Focus(true))?;
    expect(!h.pump(&a)?, "tap from the previous focus lifetime")?;
    let Delivery::Saved(bytes) = h.event(&mut a, Event::SaveInstanceState)? else {
        return Err(Fault::Service("missing guest save"));
    };
    expect(bytes == b"AQ1!\x01", "guest save mismatch")?;
    expect(
        h.event(&mut a, Event::Pause)? == Delivery::Called,
        "missing pause callback",
    )?;
    let count = h.media().frames.len();
    expect(
        h.event(&mut a, Event::WindowRedraw(WINDOW))? == Delivery::Called
            && h.media().frames.len() == count,
        "paused redraw",
    )?;
    expect(h.pump(&a).is_err(), "input after pause")?;
    for e in [
        Event::InputQueueDestroyed(q),
        Event::WindowDestroyed(WINDOW),
        Event::Stop,
        Event::Destroy,
    ] {
        h.event(&mut a, e)?;
    }
    expect(h.queue() != q, "old guest queue not retired")?;
    expect(
        a.phase() == Phase::Destroyed
            && h.event(&mut a, Event::Resume) == Err(Fault::Ownership)
            && h.allocations() == 0,
        "teardown",
    )?;
    Ok(bytes)
}
/// Explicit developer-only path for a known, locally compiled first-party fixture.
/// Not an application runner or sandbox for an arbitrary ELF.
pub fn run_local_trusted_fixture(elf: &[u8], export: &[u8]) -> Result<Receipt, String> {
    let driver = Driver::load(elf, export, Window::default())
        .map_err(|e| format!("owned CPU NativeActivity load: {e:?}"))?;
    check_driver(driver).map_err(|e| format!("owned CPU NativeActivity: {e:?}"))
}
/// Two-module validation uses caller-owned bytes; never broadens the staged hash allowlist.
pub fn run_local_trusted_catalog(
    root: &str,
    catalog: &std::collections::BTreeMap<&str, &[u8]>,
    export: &[u8],
) -> Result<Receipt, String> {
    let driver = Driver::load_catalog(root, catalog, export, Window::default())
        .map_err(|e| format!("owned CPU NativeActivity catalog: {e:?}"))?;
    check_driver(driver).map_err(|e| format!("owned CPU NativeActivity: {e:?}"))
}
fn check_driver(mut h: Driver<Window>) -> Result<Receipt, Fault> {
    let saved = drive(&mut h, false, None)?;
    let restored = drive(&mut h, true, Some(&saved))?;
    expect(
        restored == saved && h.media().frames.len() == 3,
        "restored output differs",
    )?;
    h.finish_process()?;
    Ok(Receipt {
        posts: h.media().frames.len(),
        pixels: h.media().frames.len() * WIDTH * HEIGHT,
        handled: h.handled(),
        saved,
        destroyed: 2,
    })
}
/// Staged *synthetic* unsigned package only. Refuses unknown ELF hashes, entries,
/// filesystem links, noncomplete receipts or non-native launch metadata before JIT.
pub fn run_staged(root: &Path) -> Result<Receipt, String> {
    let (elf, entry) = super::owned_stage::read(root, super::owned_stage::Variant::Cpu)
        .map_err(|e| e.to_string())?;
    run_local_trusted_fixture(&elf, entry.as_bytes())
}
