//! Integration fixture only: authentic AArch64 instructions, static named import
//! cells and real EGL/GLES pixels. A pre-bound owned session, not an APK host.
use armr_cpu::owned::{Exit, OwnedCpu, Registers};
use armr_elf::LoadPlan;
use armr_gfx::gles::{ScalarApi, ScalarGles, IMPORTS};
use armr_gfx::session::{Session, SessionApi, Target};
use armr_gfx::{AngleApi, Blit, Extent, GfxError, PresentPath, Presenter};
use armr_memory::Permissions;
use std::{fs, path::Path};
extern "C" {
    fn armr_angle_get_api_v1() -> *const AngleApi;
    fn armr_egl_get_session_api_v1() -> *const SessionApi;
    fn armr_gl_get_scalar_api_v1() -> *const ScalarApi;
}
// All addresses below are guest-space IDs, never a pointer to host memory.
const BASE: u64 = 0x1000_0000;
const CELLS: u64 = 0x2000_0000;
const STOP: u64 = 0x3000_0000;
const STACK: u64 = 0x4000_0000;
const DISPLAY: u64 = 41;
const SURFACE: u64 = 42;
struct TargetPixels(Vec<u8>);
impl Blit for TargetPixels {
    fn bottom_up_bgra(&mut self, _: Extent, bytes: &[u8]) -> Result<(), GfxError> {
        self.0 = bytes.to_vec();
        Ok(())
    }
}
fn svc(n: u32) -> u32 {
    0xd4000001 | (n << 5)
}
fn main() {
    let bin = std::env::args()
        .nth(1)
        .expect("private owned fixture ELF path");
    let code = fs::read(Path::new(&bin)).unwrap();
    let plan = LoadPlan::parse(&code, BASE).expect("parse owned ARM64 ELF");
    let dynamic = plan.dynamic().expect("read dynamic metadata");
    let entry = dynamic
        .export(b"armr_fixture_draw")
        .expect("find actual guest function");
    let names: Vec<_> = IMPORTS.iter().copied().chain(["eglSwapBuffers"]).collect();
    let relocated = dynamic
        .relocate(|name| {
            names
                .iter()
                .position(|s| s.as_bytes() == name)
                .map(|i| CELLS + i as u64 * 8)
        })
        .expect("link guest PLT/GOT");
    let mut mem = relocated.address_space(4 * 1024 * 1024, 64).unwrap();
    let cells: Vec<_> = (0..names.len())
        .flat_map(|i| {
            [svc(i as u32 + 1), 0xd65f03c0]
                .into_iter()
                .flat_map(u32::to_le_bytes)
        })
        .collect();
    mem.map(CELLS, cells.len(), Permissions::RX, &cells)
        .unwrap();
    mem.map(STOP, 4, Permissions::RX, &svc(0).to_le_bytes())
        .unwrap();
    mem.map(STACK, 65536, Permissions::RW, &[]).unwrap();
    let mut cpu = OwnedCpu::new(mem).expect("pinned Dynarmic initialization");
    // SAFETY: linked adapter is resident during this synthetic process, owning its own EGL display.
    unsafe {
        let a = &*armr_angle_get_api_v1();
        let mut ctx = Session::open(
            &*armr_egl_get_session_api_v1(),
            a,
            Target::MesaPbuffer {
                width: 3,
                height: 2,
            },
        )
        .unwrap();
        let mut gfx =
            ScalarGles::new(&*armr_gl_get_scalar_api_v1(), ctx.current().unwrap()).unwrap();
        let mut presenter = Presenter::default();
        let mut pixels = TargetPixels(Vec::new());
        // Same ELF and GPU context both times: only guest argument w0 changes.
        // Third run supplies invalid virtual surface and must not increment successful swaps.
        for (phase, surface, expect_swap) in
            [(0, SURFACE, true), (1, SURFACE, true), (0, 900, false)]
        {
            let before = presenter.successful_swaps();
            let mut swaps = 0;
            let mut calls = 0;
            let mut r = Registers::at(entry, STACK + 65536);
            r.x[0] = phase;
            r.x[1] = DISPLAY;
            r.x[2] = surface;
            r.x[30] = STOP;
            let mut returned = false;
            for _ in 0..128 {
                match cpu.run(&mut r, 4096).unwrap().exit {
                    Exit::Budget => continue,
                    Exit::Svc(0) => {
                        assert_eq!(r.pc, STOP + 4);
                        returned = true;
                        break;
                    }
                    Exit::Svc(imm) => {
                        let idx = usize::try_from(imm.checked_sub(1).unwrap()).unwrap();
                        let name = *names.get(idx).expect("unregistered guest trap");
                        let address = CELLS + 8 * idx as u64;
                        assert_eq!(r.pc, address + 4, "must be registered PLT cell");
                        assert_eq!(cpu.memory().instruction(address).unwrap(), svc(imm));
                        assert_eq!(cpu.memory().instruction(address + 4).unwrap(), 0xd65f03c0);
                        if name == "eglSwapBuffers" {
                            if (r.x[0], r.x[1]) != (DISPLAY, SURFACE) {
                                r.x[0] = 0;
                                continue;
                            }
                            let report = presenter
                                .present(
                                    &mut gfx,
                                    PresentPath::ReadbackBlit,
                                    Some(&mut pixels),
                                    true,
                                    true,
                                )
                                .unwrap()
                                .unwrap();
                            assert_eq!(
                                (report.pixels, report.lit, report.nonzero_alpha),
                                (6, 6, 6)
                            );
                            r.x[0] = 1;
                            swaps += 1;
                        } else {
                            let x = r.x[..4].try_into().unwrap();
                            let v = [r.v[0][0], r.v[1][0], r.v[2][0], r.v[3][0]];
                            r.x[0] = u64::from(gfx.dispatch(name, x, v).unwrap());
                            calls += 1;
                        }
                    }
                    e => panic!("unexpected guest exit: {e:?}"),
                }
            }
            assert!(returned);
            assert_eq!(r.x[0], u64::from(expect_swap));
            assert_eq!(swaps, u32::from(expect_swap));
            assert_eq!(calls, 10);
            assert_eq!(
                presenter.successful_swaps(),
                before + u64::from(expect_swap)
            );
            if expect_swap {
                let bottom = if phase == 0 {
                    [0u8, 0, 255, 255]
                } else {
                    [0, 255, 0, 255]
                };
                let top = [255, 0, 0, 255];
                assert_eq!(pixels.0, [bottom.repeat(3), top.repeat(3)].concat());
            }
        }
        drop(gfx);
        ctx.close().unwrap();
    }
    println!("PASS: same ARM64 ELF on Dynarmic selected red/green from w0, preserved blue upper row, called scalar GLES imports and two real Mesa swaps; invalid surface handle refused. Not NativeActivity, visible GPU, APK or FPS evidence.");
}
