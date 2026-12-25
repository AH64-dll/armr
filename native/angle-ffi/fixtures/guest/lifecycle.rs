mod elf_jit;
use armr_gfx::gles::{ScalarApi, IMPORTS as GL};
use armr_gfx::guest_egl::{Error, GuestEgl, GuestIo, Output, QueryApi, IMPORTS as EGL};
use armr_gfx::session::{SessionApi, Target};
use armr_gfx::{AngleApi, Blit, Extent, GfxError, PresentPath};
use armr_memory::AddressSpace;
use std::path::Path;
extern "C" {
    fn armr_angle_get_api_v1() -> *const AngleApi;
    fn armr_egl_get_session_api_v1() -> *const SessionApi;
    fn armr_egl_get_query_api_v1() -> *const QueryApi;
    fn armr_gl_get_scalar_api_v1() -> *const ScalarApi;
}
struct Io<'a>(&'a mut AddressSpace);
impl GuestIo for Io<'_> {
    fn int(&self, a: u64) -> Option<i32> {
        let mut b = [0; 4];
        self.0.read(a, &mut b).ok()?;
        Some(i32::from_le_bytes(b))
    }
    fn outputs(&mut self, writes: &[Output]) -> bool {
        if writes.iter().any(|w| {
            let (a, n) = match w {
                Output::Int(a, _) => (*a, 4),
                Output::Handle(a, _) => (*a, 8),
            };
            self.0.check_write(a, n).is_err()
        }) {
            return false;
        }
        writes.iter().all(|w| match w {
            Output::Int(a, n) => self.0.write(*a, &n.to_le_bytes()).is_ok(),
            Output::Handle(a, h) => self.0.write(*a, &h.to_le_bytes()).is_ok(),
        })
    }
}
struct Capture(Vec<u8>);
impl Blit for Capture {
    fn bottom_up_bgra(&mut self, e: Extent, p: &[u8]) -> Result<(), GfxError> {
        assert_eq!(
            e,
            Extent {
                width: 16,
                height: 16
            }
        );
        self.0 = p.to_vec();
        Ok(())
    }
}
fn verify(p: &[u8], phase: u64) {
    assert_eq!(p.len(), 16 * 16 * 4);
    for y in 0..16 {
        for x in 0..16 {
            let [r, g, b] = if y >= 12 && x < 4 {
                [245, 226, 74]
            } else if y < 4 && x >= 12 {
                [199, 52, 160]
            } else if phase == 0 {
                [22, 84, 151]
            } else {
                [201, 85, 38]
            };
            assert_eq!(
                &p[(y * 16 + x) * 4..][..4],
                &[b, g, r, 255],
                "at {x},{y} bottom-up"
            );
        }
    }
}
fn main() {
    let f = std::env::args().nth(1).unwrap();
    let mut image = elf_jit::Image::load(
        Path::new(&f),
        b"armr_fixture_cycle",
        GL.iter().chain(EGL).copied().collect(),
    );
    let win = 0x470011;
    // SAFETY: all C tables come from the same linked adapter; this dedicated
    // process owns its sole native EGL display and never exposes host pointers.
    let mut guest = unsafe {
        GuestEgl::new(
            &*armr_egl_get_session_api_v1(),
            &*armr_angle_get_api_v1(),
            &*armr_egl_get_query_api_v1(),
            &*armr_gl_get_scalar_api_v1(),
            Target::MesaPbuffer {
                width: 16,
                height: 16,
            },
            win,
        )
    }
    .unwrap();
    let mut cap = Capture(Vec::new());
    let mut old = 0;
    for (phase, token) in [(0, win), (1, win), (0, win + 1)] {
        let before = guest.successful_swaps();
        let mut surface_ids = Vec::new();
        let ok = image.call([phase, token, 0], |name, r, mem| {
            if GL.contains(&name) {
                return u64::from(
                    guest
                        .dispatch_gl(
                            name,
                            r.x[..4].try_into().unwrap(),
                            [r.v[0][0], r.v[1][0], r.v[2][0], r.v[3][0]],
                        )
                        .unwrap(),
                );
            }
            let v = guest
                .dispatch(
                    name,
                    r.x[..5].try_into().unwrap(),
                    &mut Io(mem),
                    PresentPath::ReadbackBlit,
                    Some(&mut cap),
                )
                .unwrap();
            if name == "eglCreateWindowSurface" && v != 0 {
                surface_ids.push(v);
            }
            v
        });
        if token == win {
            assert_eq!(ok, 1);
            assert_eq!(surface_ids.len(), 1);
            assert_ne!(old, surface_ids[0]);
            old = surface_ids[0];
            assert_eq!(guest.successful_swaps(), before + 1);
            verify(&cap.0, phase);
        } else {
            assert_eq!(ok, 0);
            assert_eq!(guest.successful_swaps(), before);
            assert!(surface_ids.is_empty());
        }
    }
    let mut scratch = AddressSpace::new(32, 4);
    let mut io = Io(&mut scratch);
    assert_eq!(
        guest.dispatch(
            "ANativeWindow_lock",
            [win, 0, 0, 0, 0],
            &mut io,
            PresentPath::Direct,
            None
        ),
        Ok((-38i32) as u32 as u64)
    );
    assert_eq!(
        guest.dispatch("unimplemented", [0; 5], &mut io, PresentPath::Direct, None),
        Err(Error::Unsupported)
    );
    println!("PASS: actual AArch64 QA scene open_egl -> guest config/opaque window/context -> paint_egl -> Mesa swap -> teardown, twice (512 pixel comparisons), stale namespace and wrong window controls. Software pbuffer only; not a full APK or NativeActivity callback dispatch.");
}
