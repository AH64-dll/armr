use armr_android::{
    native::{AbiError, Delivery, Fields, Host, Layout, NativeActivity},
    Event, LifecycleError,
};
const BASE: u64 = 0x1000;
const ENTRY: u64 = 0x2000;
const CODE: u64 = 0x2010;
struct Memory {
    b: [u8; 512],
    did: u64,
    cid: u64,
    calls: usize,
}
impl Default for Memory {
    fn default() -> Self {
        Self {
            b: [0; 512],
            did: 1,
            cid: 1,
            calls: 0,
        }
    }
}
impl Memory {
    fn range(a: u64, n: usize) -> Option<std::ops::Range<usize>> {
        let i = usize::try_from(a.checked_sub(BASE)?).ok()?;
        let end = i.checked_add(n).filter(|&x| x <= 512)?;
        Some(i..end)
    }
}
impl Host for Memory {
    fn read(&self, a: u64, b: &mut [u8]) -> bool {
        if let Some(r) = Self::range(a, b.len()) {
            b.copy_from_slice(&self.b[r]);
            true
        } else {
            false
        }
    }
    fn write(&mut self, a: u64, b: &[u8]) -> bool {
        if let Some(r) = Self::range(a, b.len()) {
            self.b[r].copy_from_slice(b);
            true
        } else {
            false
        }
    }
    fn data_id(&self, a: u64, n: usize) -> Option<u64> {
        Self::range(a, n).map(|_| self.did)
    }
    fn code_id(&self, a: u64) -> Option<u64> {
        [ENTRY, CODE].contains(&a).then_some(self.cid)
    }
    fn call_guest(&mut self, a: u64, x: &[u64]) -> Result<u64, AbiError> {
        self.calls += 1;
        if a == ENTRY {
            assert_eq!(x, [BASE, 0, 0]);
            assert!(self.write(BASE + 0x80, &CODE.to_le_bytes()));
            assert!(self.write(BASE + 0x80 + 5 * 8, &CODE.to_le_bytes()));
        } else {
            assert_eq!(a, CODE);
            assert_eq!(x, [BASE]);
        }
        Ok(0)
    }
    fn take_saved(&mut self, _: u64, _: usize) -> Result<Vec<u8>, AbiError> {
        Err(AbiError::SavedState)
    }
}
fn create(mem: &mut Memory) -> NativeActivity {
    NativeActivity::create(
        mem,
        10,
        Layout {
            activity: BASE,
            callbacks: BASE + 0x80,
            out_size: BASE + 0x180,
        },
        Fields {
            java_vm: 1,
            jni_env: 2,
            java_activity: 3,
            internal_path: 4,
            external_path: 0,
            sdk: 26,
            asset_manager: 0,
            obb_path: 0,
        },
        ENTRY,
        None,
    )
    .unwrap()
}
#[test]
fn wrong_owner_before_guest_and_stop_after_destruction() {
    let mut m = Memory::default();
    let mut a = create(&mut m);
    assert_eq!(
        a.dispatch(&mut m, 11, Event::Start),
        Err(AbiError::Lifecycle(LifecycleError::WrongThread))
    );
    assert_eq!(m.calls, 1);
    assert_eq!(a.dispatch(&mut m, 10, Event::Start), Ok(Delivery::Called));
    assert_eq!(
        a.dispatch(&mut m, 10, Event::Stop),
        Ok(Delivery::NotRegistered)
    );
    assert_eq!(a.dispatch(&mut m, 10, Event::Destroy), Ok(Delivery::Called));
    assert_eq!(
        a.dispatch(&mut m, 10, Event::LowMemory),
        Err(AbiError::Cancelled)
    );
    assert_eq!(m.calls, 3);
}
#[test]
fn stale_code_and_data_or_tampered_header_never_call_callback() {
    for which in 0..3 {
        let mut m = Memory::default();
        let mut a = create(&mut m);
        let want = match which {
            0 => {
                m.cid += 1;
                AbiError::StaleCode
            }
            1 => {
                m.did += 1;
                AbiError::StaleData
            }
            _ => {
                assert!(m.write(BASE + 8, &13u64.to_le_bytes()));
                AbiError::ChangedHeader
            }
        };
        assert_eq!(a.dispatch(&mut m, 10, Event::Start), Err(want));
        assert!(a.cancelled());
        assert_eq!(m.calls, 1);
    }
}
#[test]
fn explicit_cancel_never_calls_guest_cleanup() {
    let mut m = Memory::default();
    let mut a = create(&mut m);
    a.cancel();
    assert_eq!(
        a.dispatch(&mut m, 10, Event::Destroy),
        Err(AbiError::Cancelled)
    );
    assert_eq!(m.calls, 1);
}
