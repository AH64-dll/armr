//! Actual C-to-Rust ABI round trip with driver-produced pixels. Synthetic fixture.
use armr_gfx::gles::{DispatchError, ScalarApi, ScalarGles};
use armr_gfx::session::{InitError, Session, SessionApi, Target};
use armr_gfx::{AngleApi, Blit, CurrentSurface, Extent, GfxError, PresentPath, Presenter, Surface};
extern "C" {
    fn armr_angle_get_api_v1() -> *const AngleApi;
    fn armr_egl_get_session_api_v1() -> *const SessionApi;
    fn armr_gl_get_scalar_api_v1() -> *const ScalarApi;
    fn fixture_log_driver();
    fn fixture_pack_alignment() -> i32;
    fn fixture_pack_rows(n: i32) -> i32;
    fn fixture_unpack_bounds() -> i32;
    fn fixture_verify_raster_state() -> i32;
    fn fixture_alignment(a: i32) -> i32;
    fn fixture_temporarily_unbind() -> i32;
    fn fixture_rebind() -> i32;
}
struct MemoryTarget(Vec<u8>);
impl Blit for MemoryTarget {
    fn bottom_up_bgra(&mut self, _: Extent, px: &[u8]) -> Result<(), GfxError> {
        self.0 = px.to_vec();
        Ok(())
    }
}
fn main() {
    // SAFETY: statically linked test adapter never unloads; the fixture owns and
    // binds the native EGL context on this thread until session.close().
    unsafe {
        let a = &*armr_angle_get_api_v1();
        assert!(matches!(
            CurrentSurface::capture(a),
            Err(GfxError::NotCurrent)
        ));
        let api = &*armr_egl_get_session_api_v1();
        let target = Target::MesaPbuffer {
            width: 3,
            height: 2,
        };
        assert!(matches!(
            Session::open(
                api,
                a,
                Target::MesaPbuffer {
                    width: 0,
                    height: 2
                }
            ),
            Err(InitError::InvalidDimensions)
        ));
        unsafe extern "C" fn fail_setup(_: usize, _: usize, _: u32) -> i32 {
            0
        }
        let failing = SessionApi {
            configure_draw: fail_setup,
            ..*api
        };
        assert!(matches!(
            Session::open(&failing, a, target),
            Err(InitError::Configure)
        ));
        // A failed setup after context binding must still free/unbind correctly.
        assert!(matches!(
            CurrentSurface::capture(a),
            Err(GfxError::NotCurrent)
        ));
        let mut session = Session::open(api, a, target).expect("actual EGL pbuffer unavailable");
        assert!(matches!(
            Session::open(api, a, target),
            Err(InitError::ThreadBusy)
        ));
        fixture_log_driver();
        assert_eq!(fixture_unpack_bounds(), 1);
        {
            let mut s =
                ScalarGles::new(&*armr_gl_get_scalar_api_v1(), session.current().unwrap()).unwrap();
            // Distinct guest GP/FP banks (including mixed sample coverage), checked
            // against real Mesa state using a separate, read-only native query.
            let z = [0u64; 4];
            let bits = |n: f32| u64::from(n.to_bits());
            for (n, x, v) in [
                ("glDepthRangef", z, [bits(0.25), bits(0.75), 0, 0]),
                (
                    "glBlendColor",
                    z,
                    [bits(0.125), bits(0.25), bits(0.5), bits(1.)],
                ),
                ("glSampleCoverage", [1, 0, 0, 0], [bits(0.25), 0, 0, 0]),
                ("glFrontFace", [0x0900, 0, 0, 0], z),
                ("glCullFace", [0x0404, 0, 0, 0], z),
                ("glBlendFuncSeparate", [1, 0, 0, 1], z),
                ("glBlendEquationSeparate", [0x800b, 0x8006, 0, 0], z),
                ("glDepthFunc", [0x0206, 0, 0, 0], z),
                ("glStencilFuncSeparate", [0x0404, 0x0202, 7, 127], z),
                ("glStencilMaskSeparate", [0x0404, 63, 0, 0], z),
                ("glStencilOpSeparate", [0x0404, 0x150a, 0x1e01, 0x1e00], z),
                ("glHint", [0x8192, 0x1102, 0, 0], z),
                ("glLineWidth", z, [bits(1.), 0, 0, 0]),
                ("glPolygonOffset", z, [bits(-0.5), bits(2.), 0, 0]),
                ("glFlush", z, z),
                ("glFinish", z, z),
            ] {
                s.dispatch(n, x, v).unwrap();
            }
            assert_eq!(s.dispatch("glGetError", z, z), Ok(0));
            assert_eq!(fixture_verify_raster_state(), 1);
            for (name, x, v) in [
                ("glViewport", [0, 0, 3, 2], [0u64; 4]),
                ("glEnable", [0x0c11, 0, 0, 0], [0; 4]),
                ("glScissor", [0, 0, 3, 1], [0; 4]),
                ("glClearColor", [0; 4], [0x3f800000, 0, 0, 0x3f800000]),
                ("glClear", [0x4000, 0, 0, 0], [0; 4]),
                ("glScissor", [0, 1, 3, 1], [0; 4]),
                ("glClearColor", [0; 4], [0, 0, 0x3f800000, 0x3f800000]),
                ("glClear", [0x4000, 0, 0, 0], [0; 4]),
                ("glDisable", [0x0c11, 0, 0, 0], [0; 4]),
            ] {
                assert_eq!(s.dispatch(name, x, v), Ok(0));
            }
            assert_eq!(s.dispatch("glGetError", [0; 4], [0; 4]), Ok(0));
            // Driver must actually reject invalid GLES enumerant, and its error must
            // survive the host bridge, be returned once and not poison readback.
            s.dispatch("glEnable", [u32::MAX as u64, 0, 0, 0], [0; 4])
                .unwrap();
            assert_eq!(s.dispatch("glGetError", [0; 4], [0; 4]), Ok(0x0500));
            assert_eq!(s.dispatch("glGetError", [0; 4], [0; 4]), Ok(0));
            assert_eq!(
                s.dispatch("glDrawArrays", [0; 4], [0; 4]),
                Err(DispatchError::Unsupported)
            );
            assert_eq!(
                s.extent().unwrap(),
                Extent {
                    width: 3,
                    height: 2
                }
            );
            let mut p = Presenter::default();
            let mut b = MemoryTarget(vec![]);
            let probe = p
                .present(&mut s, PresentPath::ReadbackBlit, Some(&mut b), true, false)
                .unwrap()
                .unwrap();
            assert_eq!(
                (probe.pixels, probe.lit, probe.nonzero_alpha, probe.max_rgb),
                (6, 6, 6, 255)
            );
            assert_eq!(
                b.0,
                [[0, 0, 255, 255].repeat(3), [255, 0, 0, 255].repeat(3)].concat()
            );
            assert_ne!(fixture_alignment(8), 0);
            let mut untouched = [77u8; 24];
            s.read_rgba(&mut untouched).unwrap();
            assert_eq!(
                &untouched[..],
                [[255, 0, 0, 255].repeat(3), [0, 0, 255, 255].repeat(3)].concat()
            );
            assert_eq!(fixture_pack_alignment(), 8);
            if fixture_pack_rows(5) != 0 {
                untouched.fill(77);
                assert_eq!(s.read_rgba(&mut untouched), Err(GfxError::PackState));
                assert_eq!(untouched, [77; 24]);
                assert_ne!(fixture_pack_rows(0), 0);
            }
            assert_ne!(fixture_alignment(4), 0);
            assert_eq!(s.read_rgba(&mut [0; 23]), Err(GfxError::Bound));
            assert_ne!(fixture_temporarily_unbind(), 0);
            assert_eq!(s.swap(), Err(GfxError::NotCurrent));
            assert_eq!(
                s.dispatch("glGetError", [0; 4], [0; 4]),
                Err(DispatchError::Backend(GfxError::NotCurrent))
            );
            assert_ne!(fixture_rebind(), 0);
        }
        session.close().unwrap();
        assert!(matches!(
            CurrentSurface::capture(a),
            Err(GfxError::NotCurrent)
        ));
        // Cold reopen and RAII close (no explicit close).
        drop(Session::open(api, a, target).unwrap());
        assert!(matches!(
            CurrentSurface::capture(a),
            Err(GfxError::NotCurrent)
        ));
    }
    println!("PASS: real pbuffer RGBA->BGRA rows, probe, swap, bounds, pack-state, stale-context rejection, owned session rollback/close/reopen (no physical display).");
}
