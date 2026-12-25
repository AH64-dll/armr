mod elf_jit;
use armr_gfx::draw::{DrawApi, ObjectIo, IMPORTS as DRAW};
use armr_gfx::gles::{ScalarApi, IMPORTS as GL};
use armr_gfx::guest_egl::{
    ControlApi, DrawRegisters, Error, GuestEgl, GuestIo, Output, QueryApi, IMPORTS as EGL,
};
use armr_gfx::info::{InfoApi, IMPORTS as INFO};
use armr_gfx::pixels::{PixelApi, IMPORTS as PIXELS};
use armr_gfx::proc_slot::{ProcTable, IMPORTS as PROC};
use armr_gfx::session::{SessionApi, Target};
use armr_gfx::strings::IMPORTS as STRINGS;
use armr_gfx::{AngleApi, Blit, Extent, GfxError, PresentPath};
use armr_memory::AddressSpace;
use std::path::Path;
extern "C" {
    fn armr_angle_get_api_v1() -> *const AngleApi;
    fn armr_egl_get_session_api_v1() -> *const SessionApi;
    fn armr_egl_get_query_api_v1() -> *const QueryApi;
    fn armr_egl_get_control_api_v1() -> *const ControlApi;
    fn armr_gl_get_pixel_api_v2() -> *const PixelApi;
    fn armr_gl_get_info_api_v1() -> *const InfoApi;
    fn armr_gl_get_draw_api_v1() -> *const DrawApi;
    fn armr_gl_get_scalar_api_v1() -> *const ScalarApi;
}
struct Io<'a>(&'a mut AddressSpace);
include!("../../guest_string_memory.rs");
impl ObjectIo for Io<'_> {
    fn read(&self, p: u64, b: &mut [u8]) -> bool {
        self.0.read(p, b).is_ok()
    }
    fn writable(&self, p: u64, n: usize) -> bool {
        self.0.check_write(p, n).is_ok()
    }
    fn write(&mut self, p: u64, b: &[u8]) -> bool {
        self.0.write(p, b).is_ok()
    }
}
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
struct Capture(Vec<u8>, Vec<u8>);
impl Blit for Capture {
    fn bottom_up_bgra(&mut self, e: Extent, p: &[u8]) -> Result<(), GfxError> {
        assert_eq!(
            e,
            Extent {
                width: 16,
                height: 16
            }
        );
        self.1 = std::mem::replace(&mut self.0, p.to_vec());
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
        GL.iter()
            .chain(DRAW)
            .chain(INFO)
            .chain(PIXELS)
            .chain(STRINGS)
            .chain(PROC)
            .chain(EGL)
            .copied()
            .collect(),
    );
    let mut procs = ProcTable::default();
    procs.bind(&image.procedure_slots()).unwrap();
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
    unsafe { guest.install_control(&*armr_egl_get_control_api_v1()) }.unwrap();
    let pixels = unsafe { armr_gl_get_pixel_api_v2().as_ref() }.unwrap();
    let info = unsafe { armr_gl_get_info_api_v1().as_ref() }.unwrap();
    let draw = unsafe { armr_gl_get_draw_api_v1().as_ref() }.unwrap();
    let textures = std::env::args().nth(2).as_deref() == Some("texture");
    let uniforms = std::env::args().nth(2).as_deref() == Some("uniforms");
    let indices = std::env::args().nth(2).as_deref() == Some("indices");
    let triangles = indices || std::env::args().nth(2).as_deref() == Some("triangle");
    let instances = std::env::args().nth(2).as_deref() == Some("instanced");
    let vao = std::env::args().nth(2).as_deref() == Some("vao");
    let copy = std::env::args().nth(2).as_deref() == Some("copy");
    let eglcontrol = std::env::args().nth(2).as_deref() == Some("eglcontrol");
    let reflect = std::env::args().nth(2).as_deref() == Some("reflect");
    let state = std::env::args().nth(2).as_deref() == Some("state");
    let mips = std::env::args().nth(2).as_deref() == Some("mips");
    let fbo = std::env::args().nth(2).as_deref() == Some("framebuffer");
    let mut cap = Capture(Vec::new(), Vec::new());
    let mut old = 0;
    for (phase, token) in [(0, win), (1, win), (0, win + 1)] {
        let before = guest.successful_swaps();
        let mut surface_ids = Vec::new();
        let mut denial_checked = false;
        let ok = image.call([phase, token, 0], |name, r, mem| {
            if PIXELS.contains(&name) {
                unsafe { guest.read_pixels(pixels, r.x[..7].try_into().unwrap(), &mut Io(mem)) }
                    .unwrap();
                return 0;
            }
            if name == "eglQueryString" {
                let p = guest
                    .get_egl_string(r.x[0], r.x[1] as u32, &mut Io(mem))
                    .unwrap();
                if p != 0 {
                    assert!(mem.check_write(p, 1).is_err());
                }
                return p;
            }
            if STRINGS.contains(&name) {
                let p = unsafe { guest.get_string(info, r.x[0] as u32, &mut Io(mem)) }.unwrap();
                if p != 0 {
                    assert!(mem.check_write(p, 1).is_err());
                }
                return p;
            }
            if INFO.contains(&name) {
                unsafe {
                    guest.dispatch_info_regs(info, name, r.x[..8].try_into().unwrap(), &mut Io(mem))
                }
                .unwrap();
                return 0;
            }
            if PROC.contains(&name) {
                return procs.lookup(r.x[0], &Io(mem)).unwrap();
            }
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
            if matches!(name, "glTexImage2D" | "glTexSubImage2D") {
                // The nonexistent ninth stack word must stop before the native call.
                assert_eq!(
                    unsafe {
                        guest.dispatch_draw(
                            draw,
                            name,
                            r.x[..8].try_into().unwrap(),
                            0,
                            &mut Io(mem),
                        )
                    },
                    Err(Error::Memory)
                );
            }
            if DRAW.contains(&name) {
                return u64::from(
                    unsafe {
                        guest.dispatch_draw_regs(
                            draw,
                            name,
                            DrawRegisters {
                                gp: r.x[..8].try_into().unwrap(),
                                fp: std::array::from_fn(|i| r.v[i][0] as u32),
                                sp: r.sp,
                            },
                            &mut Io(mem),
                        )
                    }
                    .unwrap(),
                );
            }
            if fbo && name == "eglSwapBuffers" && !denial_checked {
                // The presenter's missing blit destination must still restore
                // the guest FBO, making the subsequent retry safe.
                assert_eq!(
                    guest.dispatch(
                        name,
                        r.x[..5].try_into().unwrap(),
                        &mut Io(mem),
                        PresentPath::ReadbackBlit,
                        None
                    ),
                    Err(Error::Backend(GfxError::Blit))
                );
                assert_eq!(guest.successful_swaps(), before);
                denial_checked = true;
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
            assert_eq!(surface_ids.len(), if eglcontrol { 2 } else { 1 });
            assert_ne!(old, surface_ids[0]);
            old = surface_ids[0];
            assert_eq!(
                guest.successful_swaps(),
                before + if fbo || mips || copy { 2 } else { 1 }
            );
            if vao || instances {
                for y in 0..16 {
                    for x in 0..16 {
                        let color = if x < 8 {
                            if phase == 0 {
                                [0, 0, 255, 255]
                            } else {
                                [255, 0, 0, 255]
                            }
                        } else if phase == 0 {
                            [0, 255, 0, 255]
                        } else {
                            [0, 255, 255, 255]
                        };
                        assert_eq!(&cap.0[(y * 16 + x) * 4..][..4], &color, "VAO pixel {x},{y}");
                    }
                }
            } else if copy {
                assert_eq!(cap.1.len(), 16 * 16 * 4);
                assert_eq!(cap.0.len(), 16 * 16 * 4);
                for y in 0..16 {
                    for x in 0..16 {
                        let before = if x >= 8 {
                            [0, 255, 0, 255]
                        } else if y < 8 {
                            [0, 0, 255, 255]
                        } else if phase == 0 {
                            [255, 0, 0, 255]
                        } else {
                            [0, 255, 255, 255]
                        };
                        let after = if phase == 0 {
                            if x < 8 {
                                [2, 2, 255, 255]
                            } else {
                                [2, 255, 2, 255]
                            }
                        } else if x < 8 {
                            [255, 2, 2, 255]
                        } else {
                            [2, 255, 255, 255]
                        };
                        let at = (y * 16 + x) * 4;
                        assert_eq!(&cap.1[at..at + 4], &before, "copy pixel {x},{y}");
                        assert_eq!(&cap.0[at..at + 4], &after, "ETC1 pixel {x},{y}");
                    }
                }
            } else if eglcontrol || reflect || state {
                let color = if phase == 0 {
                    [0, 0, 255, 255]
                } else {
                    [255, 0, 0, 255]
                };
                assert_eq!(cap.0.len(), 16 * 16 * 4);
                assert!(cap.0.chunks_exact(4).all(|p| p == color));
            } else if mips {
                let color = if phase == 0 {
                    [0, 255, 0, 255]
                } else {
                    [0, 255, 255, 255]
                };
                assert_eq!(cap.1.len(), 16 * 16 * 4);
                assert!(cap.1.chunks_exact(4).all(|p| p == color));
                assert!(cap.0.chunks_exact(4).all(|p| p == [0, 0, 255, 255]));
            } else if fbo {
                assert_eq!(cap.1.len(), 16 * 16 * 4);
                assert!(cap.1.chunks_exact(4).all(|q| q == [255, 0, 0, 255]));
                for y in 0..16 {
                    for x in 0..16 {
                        let color = if x >= 8 && y >= 8 {
                            [255, 255, 255, 255]
                        } else if phase == 0 {
                            [0, 0, 255, 255]
                        } else {
                            [0, 255, 0, 255]
                        };
                        assert_eq!(
                            &cap.0[(y * 16 + x) * 4..][..4],
                            &color,
                            "sampled FBO at {x},{y}"
                        );
                    }
                }
            } else if uniforms {
                for y in 0..16 {
                    for x in 0..16 {
                        let expected = if phase == 0 && x < 8 {
                            [0, 0, 255, 255]
                        } else if phase == 1 && x >= 8 {
                            [255, 255, 0, 255]
                        } else {
                            [0, 0, 0, 255]
                        };
                        assert_eq!(&cap.0[(y * 16 + x) * 4..][..4], &expected, "at {x},{y}");
                    }
                }
            } else if textures {
                for y in 0..16 {
                    for x in 0..16 {
                        let expected = match ((x * 2 + 1) * 3 / 32, y / 8) {
                            (0, 0) => [0, 0, 255, 255],
                            (1, 0) => [0, 255, 0, 255],
                            (2, 0) => [255, 0, 0, 255],
                            (0, 1) => [0, 255, 255, 255],
                            (1, 1) if phase == 0 => [255, 0, 255, 255],
                            (1, 1) => [255, 255, 255, 255],
                            (2, 1) => [255, 255, 0, 255],
                            _ => unreachable!(),
                        };
                        assert_eq!(&cap.0[(y * 16 + x) * 4..][..4], &expected, "at {x},{y}");
                    }
                }
            } else if triangles {
                // Triangle covers lower-left half; avoid shared diagonal raster edge.
                let mut tested = 0;
                for y in 0..16 {
                    for x in 0..16 {
                        if x + y == 15 {
                            continue;
                        }
                        let expected = if x + y < 15 {
                            if phase == 0 {
                                [0, 0, 255, 255]
                            } else {
                                [0, 255, 0, 255]
                            }
                        } else {
                            [0, 0, 0, 255]
                        };
                        assert_eq!(&cap.0[(y * 16 + x) * 4..][..4], &expected, "at {x} {y}");
                        tested += 1;
                    }
                }
                assert_eq!(tested, 240);
            } else {
                verify(&cap.0, phase);
            }
        } else {
            assert_eq!(ok, 0);
            assert_eq!(guest.successful_swaps(), before);
            assert!(surface_ids.is_empty());
        }
    }
    let mut scratch = AddressSpace::new(32, 4);
    let mut io = Io(&mut scratch);
    // Even the one-byte empty extensions string cannot become writable,
    // executable or be replaced by a different mapping with identical bytes.
    use armr_gfx::strings::StringIo;
    let pin = io.insert(4, b"\0").unwrap();
    assert!(io.unchanged(pin, b"\0"));
    io.0.protect(pin.address, armr_memory::Permissions::RX)
        .unwrap();
    assert!(!io.unchanged(pin, b"\0"));
    io.0.unmap(pin.address).unwrap();
    io.0.map(pin.address, 4, armr_memory::Permissions::R, b"\0")
        .unwrap();
    assert!(!io.unchanged(pin, b"\0"));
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
    if instances {
        println!("PASS: AArch64 actual native/core and ANGLE-shaped instanced draws, divisor-aware independent fetch bounds and 512 exact Mesa pixels.");
        return;
    }
    if vao {
        println!("PASS: AArch64 core/OES/EXT guest VAO spellings, real separate VBO/element geometry, retained inactive deleted buffers and virtual names, 512 Mesa pixels.");
        return;
    }
    if copy {
        println!("PASS: AArch64 genuine default/FBO copy and subcopy, self-copy/out-of-range/length controls, real ETC1 blocks decoded by Mesa, 1024 exact pixels in four swaps.");
        return;
    }
    if eglcontrol {
        println!("PASS: AArch64 real EGL config enumeration and 4x native count, explicit MSAA readback/swap refusal without downgrade, scoped strings/waits, release/rebind, explicit 3x2 pbuffer and separately selected 0-sample 512 exact window-backbuffer Mesa pixels. Not MSAA pixel parity.");
        return;
    }
    if reflect {
        println!("PASS: real AArch64 shader reflection, virtual attached IDs, exact matrix/array-element/vector/int uniform queries and canaries; 512 rendered Mesa pixels.");
        return;
    }
    if state {
        println!("PASS: AArch64 real normalized SHORT VBO geometry, scalar/vector attribute colors and driver state, buffer/object, source and precision queries. 512 Mesa pixels; no native pointer disclosure.");
        return;
    }
    if mips {
        println!("PASS: AArch64 actual RGB565 mip sampling and update plus generated red mips, 1024 exact Mesa pixels; alpha/luminance/LA/4444/5551 pixel controls and checked out-of-level bounds.");
        return;
    }
    if fbo {
        println!("PASS: AArch64 offscreen colour attachment rendered and sampled; 1024 exact window pixels across four swaps, incomplete/retired resources, crop bounds, deferred deletion and swap binding restoration verified on Mesa.");
        return;
    }
    if textures {
        println!("PASS: actual ARM64 ES2 texture upload (ninth stack argument), padded RGBA rows, sampler on unit 1, subrectangle update and two textured quad renders matched all 512 Mesa pixels. Invalid update/stale texture refused. Offscreen only.");
        return;
    }
    if uniforms {
        println!("PASS: owned AArch64 ES2 matrix transforms geometry left/right, scalar GP+FP and vector integer/float uniforms color it; 512 exact Mesa pixels, transposed matrix rejected, unused location ignored.");
        return;
    }
    if indices {
        println!("PASS: actual AArch64 guest glDrawElements with checked U8/LE-U16 indices, GPU BufferSubData + mirror, 480 triangle pixels; unbound element buffer, bad vertex index and overrun rejected.");
        return;
    }
    if triangles {
        println!("PASS: real AArch64 ES2 GLSL source + compile/link/status, VBO upload/format/draw, red/green triangle, 480 non-edge Mesa pixel checks; rejected oversized draw, unbound client pointer and retired-context shader. Offscreen only.");
        return;
    }
    println!("PASS: actual AArch64 QA scene open_egl -> guest config/opaque window/context -> paint_egl -> Mesa swap -> teardown, twice (512 pixel comparisons), stale namespace and wrong window controls. Software pbuffer only; not a full APK or NativeActivity callback dispatch.");
}
