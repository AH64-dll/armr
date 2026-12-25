//! Only the freshly compiled first-party guest is embedded. No runtime ELF
//! path, APK loader, arbitrary Android app, device or installed OS accepted.
use armr_android::{native::Delivery, Event};
use armr_cpu::owned::Registers;
use armr_gfx::{session::Target, Blit, Extent, GfxError, PresentPath};
use armr_input::{PointerAction, Viewport};
use armr_memory::AddressSpace;
use armr_native_activity::{shared_activity::SharedActivity, Fault, Media};
use armr_native_gles::NativeGles;
use std::collections::BTreeMap;
static ELF: &[u8] = include_bytes!(env!("ARMR_SHARED_MEDIA_ELF"));
const WIN: u64 = 0x57494e01;
#[derive(Default)]
struct Capture(Vec<Vec<u8>>);
impl Blit for Capture {
    fn bottom_up_bgra(&mut self, extent: Extent, bytes: &[u8]) -> Result<(), GfxError> {
        assert_eq!(
            extent,
            Extent {
                width: 16,
                height: 16
            }
        );
        assert_eq!(bytes.len(), 1024);
        if self.0.len() >= 2 {
            return Err(GfxError::Bound);
        }
        self.0.push(bytes.to_vec());
        Ok(())
    }
}
struct CheckedMedia {
    graphics: NativeGles<Capture>,
    calls: usize,
}
impl Media for CheckedMedia {
    fn imports(&self) -> &'static [&'static str] {
        self.graphics.imports()
    }
    fn install(&mut self, mem: &mut AddressSpace) -> Result<(), Fault> {
        self.graphics.install(mem)
    }
    fn bind_imports(&mut self, entries: &[(&'static str, u64)]) -> Result<(), Fault> {
        self.graphics.bind_imports(entries)
    }
    fn call(
        &mut self,
        name: &str,
        regs: &mut Registers,
        mem: &mut AddressSpace,
    ) -> Result<(), Fault> {
        self.calls = self
            .calls
            .checked_add(1)
            .ok_or(Fault::Service("call count overflow"))?;
        self.graphics.call(name, regs, mem)
    }
}
fn backend() -> CheckedMedia {
    let graphics = unsafe {
        NativeGles::open(
            Target::MesaPbuffer {
                width: 16,
                height: 16,
            },
            WIN,
            PresentPath::ReadbackBlit,
            Some(Capture::default()),
        )
    }
    .unwrap();
    CheckedMedia { graphics, calls: 0 }
}
fn grant(d: &mut SharedActivity<CheckedMedia>) -> Result<(), String> {
    d.bind_asset(b"marker.bin", b"ARMR-ASSET!!".to_vec())?;
    let input = std::fs::File::open(env!("ARMR_SHARED_MEDIA_FILE")).map_err(|e| e.to_string())?;
    d.bind_read_file(b"/app/fixture.txt", input)
}
fn check_frames(frames: &[Vec<u8>]) {
    assert_eq!(frames.len(), 2);
    for (i, frame) in frames.iter().enumerate() {
        for y in 0..16 {
            for x in 0..16 {
                let expect = if i == 0 {
                    if x < 8 {
                        [255, 0, 0, 255]
                    } else {
                        [0, 255, 255, 255]
                    }
                } else if x < 8 {
                    [0, 0, 255, 255]
                } else {
                    [0, 255, 0, 255]
                };
                assert_eq!(
                    &frame[(y * 16 + x) * 4..][..4],
                    &expect,
                    "phase {i} at {x},{y}"
                );
            }
        }
    }
}
fn main() -> Result<(), String> {
    assert_eq!(std::env::args_os().count(), 1, "owned source-only canary");
    let catalog = BTreeMap::from([("libarmrfixture.so", ELF)]);
    {
        let mut d = SharedActivity::load_with_media("libarmrfixture.so", &catalog, backend())?;
        grant(&mut d)?;
        let mut a = d.create(None)?;
        d.event(&mut a, Event::Start)?;
        d.event(&mut a, Event::Resume)?;
        let joined = d.observed()?;
        assert_eq!(
            (
                joined.workers_admitted,
                joined.worker_attaches,
                joined.guest_detaches,
                joined.worker_finishes,
                joined.active
            ),
            (1, 1, 1, 1, 1)
        );
        assert_eq!(d.media().graphics.swaps(), 0);
        assert_eq!(d.media().calls, 0);
        let q = d.queue();
        for e in [
            Event::WindowCreated(WIN),
            Event::InputQueueCreated(q),
            Event::Focus(true),
        ] {
            d.event(&mut a, e)?;
        }
        assert_eq!(d.media().graphics.swaps(), 1);
        let v = Viewport::new(16, 16).unwrap();
        d.pointer(&a, PointerAction::Down, (4, 4), v, 10)?;
        d.pointer(&a, PointerAction::Up, (4, 4), v, 20)?;
        assert!(d.pump(&a)?);
        assert_eq!(d.handled(), 2);
        assert_eq!(d.media().graphics.swaps(), 2);
        check_frames(&d.media().graphics.sink().unwrap().0);
        assert_eq!(
            d.event(&mut a, Event::SaveInstanceState)?,
            Delivery::Saved(vec![b'S', b'G', 1, 0, 2])
        );
        for e in [
            Event::Focus(false),
            Event::Pause,
            Event::InputQueueDestroyed(q),
            Event::WindowDestroyed(WIN),
            Event::Stop,
            Event::Destroy,
        ] {
            d.event(&mut a, e)?;
        }
        let ended = d.finish()?;
        assert_eq!(
            (
                ended.active,
                ended.references,
                ended.worker_attaches,
                ended.guest_detaches
            ),
            (0, 0, 1, 1)
        );
        check_frames(&d.media().graphics.sink().unwrap().0);
        assert!(d.media().calls > 0);
    }
    {
        let mut d = SharedActivity::load_with_media("libarmrfixture.so", &catalog, backend())?;
        let mut a = d.create(Some(&[0xfd]))?;
        let start = d.event(&mut a, Event::Start);
        let resume = if start.is_ok() {
            d.event(&mut a, Event::Resume)
        } else {
            start
        };
        assert_eq!(d.media().graphics.swaps(), 0);
        // Exact admitted/attached/finished/implicitly detached path, not an
        // unrelated failure before JNI attach. The owner's error must
        // already have quiesced every worker and released all JNI roots,
        // with zero calls reaching even the graphics adapter.
        assert!(resume.is_err(), "worker media route was not refused");
        let observed = d.observed()?;
        assert_eq!(
            (
                observed.workers_admitted,
                observed.worker_attaches,
                observed.guest_detaches,
                observed.worker_finishes,
                observed.implicit_detaches,
                observed.active,
                observed.references,
            ),
            (1, 1, 0, 1, 1, 0, 0)
        );
        assert_eq!(d.media().calls, 0, "worker reached media backend");
        assert_eq!(d.media().graphics.swaps(), 0);
    }
    println!("ARMR_SHARED_OWNED_MEDIA PASS actual attached JNI worker asset/file/pow/join -> owner instanced GLES512 -> input down/up phase change -> saved state -> destroy/unload; worker media denied with zero swaps. Offscreen software Mesa only, not installed APK/hardware.");
    Ok(())
}
