//! Actual first-party NativeActivity -> native input and EGL software pbuffer.
//! Input is a private, freshly staged unsigned fixture APK; only the pinned EGL
//! payload is accepted. No app is installed and no APK signer is attested.
use armr_android::{native::Delivery, Event};
use armr_gfx::{session::Target, Blit, Extent, GfxError, PresentPath};
use armr_input::{PointerAction, Viewport};
use armr_native_activity::{
    owned_stage::{self, Variant},
    Driver,
};
use armr_native_gles::NativeGles;
use std::path::Path;
const SIDE: i32 = 16;
const WINDOW: u64 = 0x57494e01;
struct Capture {
    frames: Vec<Vec<u8>>,
}
impl Blit for Capture {
    fn bottom_up_bgra(&mut self, extent: Extent, bytes: &[u8]) -> Result<(), GfxError> {
        assert_eq!((extent.width, extent.height), (SIDE as u32, SIDE as u32));
        assert_eq!(bytes.len(), SIDE as usize * SIDE as usize * 4);
        assert!(self.frames.len() < 8);
        self.frames.push(bytes.to_vec());
        Ok(())
    }
}
fn compare(pixels: &[u8], center: [u8; 3]) {
    for y in 0..SIDE as usize {
        for x in 0..SIDE as usize {
            let [r, g, b] = if y >= 12 && x < 4 {
                [245, 226, 74]
            } else if y < 4 && x >= 12 {
                [199, 52, 160]
            } else {
                center
            };
            let pix = (16 * y + x) * 4;
            assert_eq!(
                pixels[pix..pix + 4],
                [b, g, r, 255],
                "wrong color at ({x},{y}), bottom up"
            );
        }
    }
}
fn main() {
    let path = std::env::args_os()
        .nth(1)
        .expect("private staged owned EGL APK directory");
    let (elf, entry) = owned_stage::read(Path::new(&path), Variant::Egl)
        .expect("incomplete, unexpected, unverified or unsupported stage");
    let backend = unsafe {
        NativeGles::open(
            Target::MesaPbuffer {
                width: SIDE as u32,
                height: SIDE as u32,
            },
            WINDOW,
            PresentPath::ReadbackBlit,
            Some(Capture { frames: vec![] }),
        )
    }
    .unwrap();
    let mut d = Driver::load(&elf, entry.as_bytes(), backend).unwrap();
    let mut saved: Option<Vec<u8>> = None;
    let mut expected_frames = 0;
    for iteration in 0..2 {
        let mut a = d.create(saved.as_deref()).unwrap();
        let q = d.queue();
        for e in [
            Event::Start,
            Event::WindowCreated(WINDOW),
            Event::InputQueueCreated(q),
            Event::Focus(true),
            Event::Resume,
        ] {
            d.event(&mut a, e).unwrap();
        }
        expected_frames += 1;
        assert_eq!(d.media().swaps(), expected_frames);
        compare(
            d.media().sink().unwrap().frames.last().unwrap(),
            if iteration == 0 {
                [22, 84, 151]
            } else {
                [201, 85, 38]
            },
        );
        if iteration == 0 {
            let viewport = Viewport::new(SIDE, SIDE).unwrap();
            for (act, time) in [(PointerAction::Down, 100), (PointerAction::Up, 200)] {
                d.pointer(&a, act, (8, 4), viewport, time).unwrap();
            }
            assert!(d.pump(&a).unwrap());
            assert_eq!(d.handled(), 2);
            expected_frames += 1;
            assert_eq!(d.media().swaps(), expected_frames);
            compare(
                d.media().sink().unwrap().frames.last().unwrap(),
                [201, 85, 38],
            );
        }
        let Delivery::Saved(s) = d.event(&mut a, Event::SaveInstanceState).unwrap() else {
            panic!("no guest save")
        };
        assert_eq!(&s, b"AQ1!\x01");
        saved = Some(s);
        d.event(&mut a, Event::Pause).unwrap();
        d.event(&mut a, Event::WindowRedraw(WINDOW)).unwrap();
        assert_eq!(d.media().swaps(), expected_frames);
        for e in [
            Event::InputQueueDestroyed(q),
            Event::WindowDestroyed(WINDOW),
            Event::Stop,
            Event::Destroy,
        ] {
            d.event(&mut a, e).unwrap();
        }
        assert!(d.event(&mut a, Event::Resume).is_err());
        assert_eq!(d.allocations(), 0);
    }
    assert_eq!(d.media().swaps(), 3);
    let hooks = d.finish_process().expect("healthy worker process exit");
    assert_eq!(
        (hooks.initializers, hooks.jni_on_unload, hooks.finalizers),
        (0, false, 0)
    );
    assert!(d.finish_process().is_err(), "process already finished");
    println!("ARMR_NATIVE_ACTIVITY_EGL PASS source=allowlisted-staged-unsigned-APK create=2 guest_input=down+up handled=2 software_Mesa_swaps=3 pixel_checks=768 restored=AQ1!:01 paused_frames=0 destroy=2 allocations=0 clean_process_exit=1. Offscreen software render, not installed/signer-verified, no device/visible GPU/game FPS.");
}
