//! Actual C-to-Rust ABI round trip with driver-produced pixels. Synthetic fixture.
use armr_gfx::{AngleApi, Blit, CurrentSurface, Extent, GfxError, PresentPath, Presenter, Surface};
extern "C" {
    fn armr_angle_get_api_v1() -> *const AngleApi;
    fn fixture_open() -> i32;
    fn fixture_alignment(a: i32) -> i32;
    fn fixture_unbind();
    fn fixture_close();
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
    // binds the native EGL context on this thread until fixture_close.
    unsafe {
        let a = &*armr_angle_get_api_v1();
        assert!(matches!(
            CurrentSurface::capture(a),
            Err(GfxError::NotCurrent)
        ));
        assert_ne!(fixture_open(), 0, "actual EGL pbuffer unavailable");
        {
            let mut s = CurrentSurface::capture(a).unwrap();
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
            assert_eq!(s.read_rgba(&mut untouched), Err(GfxError::PackState));
            assert_eq!(untouched, [77; 24]);
            assert_ne!(fixture_alignment(4), 0);
            assert_eq!(s.read_rgba(&mut [0; 23]), Err(GfxError::Bound));
            fixture_unbind();
            assert_eq!(s.swap(), Err(GfxError::NotCurrent));
        }
        fixture_close();
    }
    println!("PASS: real pbuffer RGBA->BGRA rows, probe, swap, bounds, pack-state and stale-context rejection (no physical display).");
}
