//! Native NDK package configuration snapshots. Only a deliberately selected
//! launch locale and a trusted live Activity viewport are projected. Other device qualifiers remain unspecified.
//! Handles identify process-local snapshots, not host pointers.
use crate::{Call, Outcome};
use std::{
    collections::BTreeMap,
    sync::{
        atomic::{AtomicU64, Ordering},
        Mutex, MutexGuard,
    },
};

const MAX_CONFIGURATIONS: usize = 1024;
const TOKEN_FIRST: u64 = 0x4143_0000_0000_0001;
const TOKEN_END: u64 = 0x4144_0000_0000_0000;

/// Android chooses portrait for square screens; deprecated ORIENTATION_SQUARE is
/// never emitted. Absent or invalid viewport is unknown, not a guessed device.
pub(crate) fn orientation(width: u32, height: u32) -> Option<u8> {
    if width == 0 || height == 0 || width > i32::MAX as u32 || height > i32::MAX as u32 {
        None
    } else {
        Some(if width > height { 2 } else { 1 })
    }
}

/// Explicit launch option only. Validate both axes as a pair before allocating
/// a desktop drawable; do not silently fall back if a requested profile is invalid.
fn requested_display(value: &str) -> Option<(u32, u32)> {
    let (width, height) = value.split_once('x')?;
    let dimension = |s: &str| {
        if s.is_empty() || s.len() > 4 || !s.bytes().all(|v| v.is_ascii_digit()) {
            return None;
        }
        s.parse::<u32>().ok().filter(|n| (64..=4096).contains(n))
    };
    let size = (dimension(width)?, dimension(height)?);
    (size.0 * size.1 <= 8_388_608).then_some(size)
}

/// Owner-only, called before display initialization. A zero return leaves the
/// existing default alone, one publishes validated dimensions, -1 fails closed.
#[no_mangle]
unsafe extern "C" fn armr_live_activity_initial_viewport_v1(
    width: *mut u32,
    height: *mut u32,
) -> i32 {
    std::panic::catch_unwind(|| {
        if width.is_null() || height.is_null() || width == height {
            return -1;
        }
        match std::env::var("ARMR_NATIVE_VIEWPORT") {
            Err(std::env::VarError::NotPresent) => 0,
            Ok(v) => match requested_display(&v) {
                Some((w, h)) => {
                    unsafe {
                        *width = w;
                        *height = h;
                    }
                    1
                }
                None => -1,
            },
            Err(_) => -1,
        }
    })
    .unwrap_or(-1)
}

fn next_token() -> Option<u64> {
    static NEXT: AtomicU64 = AtomicU64::new(TOKEN_FIRST);
    NEXT.fetch_update(Ordering::Relaxed, Ordering::Relaxed, |n| {
        (n < TOKEN_END).then(|| n + 1)
    })
    .ok()
}

/// These fields correspond to the documented scalar getters in the installed
/// Android NDK configuration.h. All have an unset/default value of 0 (density
/// specifically DEFAULT, not the distinct 0xfffe ANY resource wildcard).
#[derive(Clone, Copy)]
pub(crate) enum Field {
    Mcc,
    Mnc,
    Orientation,
    Touchscreen,
    Density,
    Keyboard,
    Navigation,
    KeysHidden,
    NavHidden,
    SdkVersion,
    ScreenSize,
    ScreenLong,
    ScreenRound,
    UiModeType,
    UiModeNight,
    ScreenWidthDp,
    ScreenHeightDp,
    SmallestScreenWidthDp,
    LayoutDirection,
    GrammaticalGender,
}
const FIELD_COUNT: usize = Field::GrammaticalGender as usize + 1;
const FIELDS: [Field; FIELD_COUNT] = [
    Field::Mcc,
    Field::Mnc,
    Field::Orientation,
    Field::Touchscreen,
    Field::Density,
    Field::Keyboard,
    Field::Navigation,
    Field::KeysHidden,
    Field::NavHidden,
    Field::SdkVersion,
    Field::ScreenSize,
    Field::ScreenLong,
    Field::ScreenRound,
    Field::UiModeType,
    Field::UiModeNight,
    Field::ScreenWidthDp,
    Field::ScreenHeightDp,
    Field::SmallestScreenWidthDp,
    Field::LayoutDirection,
    Field::GrammaticalGender,
];
// Raw NDK setters write fixed-width fields and packed qualifiers, not the full
// incoming int. Each tuple is (kept low bits, official ACONFIGURATION_* diff bit).
impl Field {
    fn masks(self) -> (i32, i32) {
        use Field::*;
        match self {
            Mcc => (0xffff, 0x0001),
            Mnc => (0xffff, 0x0002),
            Orientation => (0xff, 0x0080),
            Touchscreen => (0xff, 0x0008),
            Density => (0xffff, 0x0100),
            Keyboard => (0xff, 0x0010),
            Navigation => (0xff, 0x0040),
            KeysHidden | NavHidden => (0x03, 0x0020),
            SdkVersion => (0xffff, 0x0400),
            ScreenSize => (0x0f, 0x0800),
            ScreenLong => (0x03, 0x0800),
            ScreenRound => (0x03, 0x8000),
            UiModeType => (0x0f, 0x1000),
            UiModeNight => (0x03, 0x1000),
            ScreenWidthDp | ScreenHeightDp => (0xffff, 0x0200),
            SmallestScreenWidthDp => (0xffff, 0x2000),
            LayoutDirection => (0x03, 0x4000),
            GrammaticalGender => (0x03, 0x2_0000),
        }
    }
}

#[derive(Clone, Copy, Default)]
struct Snapshot {
    values: [i32; FIELD_COUNT],
    language: [u8; 2],
    country: [u8; 2],
}
impl Snapshot {
    fn default_package(orientation: Option<u8>) -> Result<Self, String> {
        let mut snapshot = Self::default();
        // Same explicit option as Java package resources; no ambient locale,
        // host geometry or target-SDK inference.
        snapshot.values[Field::Orientation as usize] = i32::from(orientation.unwrap_or(0));
        if let Some(locale) = crate::jni::resources::launch_locale()? {
            snapshot.language = locale.language();
            snapshot.country = locale.country();
        }
        Ok(snapshot)
    }
}

#[derive(Default)]
struct State {
    live: BTreeMap<u64, Snapshot>,
    closed: bool,
}
impl State {
    fn snapshot_mut(&mut self, token: u64) -> Result<&mut Snapshot, String> {
        self.live
            .get_mut(&token)
            .ok_or_else(|| "unknown, deleted, or foreign AConfiguration handle".into())
    }
    fn snapshot(&self, token: u64) -> Result<Snapshot, String> {
        self.live
            .get(&token)
            .copied()
            .ok_or_else(|| "unknown, deleted, or foreign AConfiguration handle".into())
    }
}

#[derive(Default)]
pub(crate) struct Configurations(Mutex<State>);

impl Configurations {
    fn lock(&self) -> Result<MutexGuard<'_, State>, String> {
        let state = self.0.lock().map_err(|_| "AConfiguration state poisoned")?;
        if state.closed {
            return Err("AConfiguration runtime already shut down".into());
        }
        Ok(state)
    }

    pub(crate) fn shutdown(&self) -> Outcome {
        let mut state = self.0.lock().map_err(|_| "AConfiguration state poisoned")?;
        state.live.clear();
        state.closed = true;
        Ok(())
    }
}

pub(crate) fn new(c: &mut Call) -> Outcome {
    let mut state = c.runtime.configurations.lock()?;
    if state.live.len() >= MAX_CONFIGURATIONS {
        return c.ret(0);
    }
    let Some(token) = next_token() else {
        return c.ret(0);
    };
    // Never reuse a deleted token, even if another guest process allocates
    // one immediately after it. No host or guest memory is dereferenced.
    state.live.insert(token, Snapshot::default());
    c.ret(token)
}

pub(crate) fn delete(c: &mut Call) -> Outcome {
    let handle = c.x(0);
    if handle == 0 {
        return c.ret(0);
    }
    let mut state = c.runtime.configurations.lock()?;
    if state.live.remove(&handle).is_none() {
        return Err("unknown, deleted, or foreign AConfiguration handle".into());
    }
    c.ret(0)
}

pub(crate) fn from_asset_manager(c: &mut Call) -> Outcome {
    let (handle, manager) = (c.x(0), c.x(1));
    // A native activity obtains its manager through the actual JNI-validated
    // AAssetManager_fromJava path. A legacy guessed/borrowed asset handle
    // cannot turn into a trusted configuration context.
    if !c.runtime.assets.is_configuration_manager(manager) {
        return Err(
            "AConfiguration_fromAssetManager requires a live verified asset manager".into(),
        );
    }
    let orientation = c.runtime.activity_control.resource_orientation(manager)?;
    let snapshot = Snapshot::default_package(orientation)?;
    let mut state = c.runtime.configurations.lock()?;
    *state.snapshot_mut(handle)? = snapshot;
    c.ret(0)
}

pub(crate) fn scalar(c: &mut Call, field: Field) -> Outcome {
    let snapshot = c.runtime.configurations.lock()?.snapshot(c.x(0))?;
    c.ret_int(snapshot.values[field as usize])
}

pub(crate) fn set_scalar(c: &mut Call, field: Field) -> Outcome {
    let value = (c.x(1) as i32) & field.masks().0;
    c.runtime
        .configurations
        .lock()?
        .snapshot_mut(c.x(0))?
        .values[field as usize] = value;
    c.ret(0)
}

pub(crate) fn copy(c: &mut Call) -> Outcome {
    let mut state = c.runtime.configurations.lock()?;
    let src = state.snapshot(c.x(1))?;
    *state.snapshot_mut(c.x(0))? = src;
    c.ret(0)
}
pub(crate) fn diff(c: &mut Call) -> Outcome {
    let state = c.runtime.configurations.lock()?;
    let a = state.snapshot(c.x(0))?;
    let b = state.snapshot(c.x(1))?;
    let mut result = if a.language != b.language || a.country != b.country {
        0x0004
    } else {
        0
    };
    for f in FIELDS {
        if a.values[f as usize] != b.values[f as usize] {
            result |= f.masks().1;
        }
    }
    c.ret_int(result)
}
pub(crate) fn set_locale(c: &mut Call, country: bool) -> Outcome {
    let mut bytes = [0u8; 2];
    if c.x(1) == 0 || !c.host.read(c.x(1), &mut bytes) {
        return Err("AConfiguration locale input needs two readable bytes".into());
    }
    let mut state = c.runtime.configurations.lock()?;
    let snap = state.snapshot_mut(c.x(0))?;
    if country {
        snap.country = bytes;
    } else {
        snap.language = bytes;
    }
    c.ret(0)
}

/// Android's two-character locale outputs are explicitly *not* C strings.
/// The destination must provide at least two writable bytes; no hidden NUL write.
fn locale(c: &mut Call, country: bool) -> Outcome {
    let snapshot = c.runtime.configurations.lock()?.snapshot(c.x(0))?;
    let out = c.x(1);
    let text = if country {
        &snapshot.country
    } else {
        &snapshot.language
    };
    if out == 0 || !c.host.writable(out, 2) || !c.host.write(out, text) {
        return Err("AConfiguration locale output is not writable for two bytes".into());
    }
    c.ret(0)
}
pub(crate) fn language(c: &mut Call) -> Outcome {
    locale(c, false)
}
pub(crate) fn country(c: &mut Call) -> Outcome {
    locale(c, true)
}

#[cfg(all(test, unix))]
mod tests {
    use crate::testing::Guest;

    #[test]
    fn explicit_viewport_is_bounded_and_square_is_portrait() {
        use super::{orientation, requested_display};
        for bad in [
            "",
            "0x600",
            "600x",
            "-1x600",
            "1280X720",
            "3000x3000",
            " 800x600",
            "720x1280x9",
            "800x63",
        ] {
            assert_eq!(requested_display(bad), None, "{bad}");
        }
        assert_eq!(requested_display("720x1280"), Some((720, 1280)));
        assert_eq!(orientation(720, 1280), Some(1));
        assert_eq!(orientation(720, 720), Some(1));
        assert_eq!(orientation(1280, 720), Some(2));
        assert_eq!(orientation(0, 720), None);
    }

    // Real dispatch/guest-memory boundary: the owned app covers the healthy
    // NDK path; this single check covers invalid capabilities that cannot be
    // deliberately given to a live Android application without aborting it.
    #[test]
    fn configuration_handles_and_locale_widths() {
        let g = Guest::new();
        let foreign = Guest::new();
        let conf = g.call("AConfiguration_new", &[]);
        let other = foreign.call("AConfiguration_new", &[]);
        assert_ne!(conf, 0);
        assert_ne!(conf, other);
        assert!(g.try_call("AConfiguration_getDensity", &[other]).is_err());
        assert!(g
            .try_call("AConfiguration_fromAssetManager", &[conf, 0])
            .is_err());
        let manager = g.call("AAssetManager_fromJava", &[1, 2]);
        g.call("AConfiguration_fromAssetManager", &[conf, manager]);
        for name in [
            "AConfiguration_getDensity",
            "AConfiguration_getSdkVersion",
            "AConfiguration_getOrientation",
            "AConfiguration_getScreenWidthDp",
            "AConfiguration_getGrammaticalGender",
        ] {
            assert_eq!(g.call(name, &[conf]), 0);
        }
        g.write(g.data, &[0xa5, 0xa5, 0xa5, 0xa5]);
        g.call("AConfiguration_getLanguage", &[conf, g.data + 1]);
        let mut bytes = [0; 4];
        assert!(g.runtime.host.read(g.data, &mut bytes));
        assert_eq!(bytes, [0xa5, 0, 0, 0xa5]);
        assert!(g
            .try_call(
                "AConfiguration_getCountry",
                &[conf, g.data + g.size as u64 - 1]
            )
            .is_err());

        // A caller's snapshot must never manufacture a device qualifier.
        let local = g.call("AConfiguration_new", &[]);
        g.call("AConfiguration_setGrammaticalGender", &[local, 7]);
        assert_eq!(g.call("AConfiguration_getGrammaticalGender", &[local]), 3);
        assert_eq!(g.call("AConfiguration_diff", &[conf, local]), 0x20000);
        assert!(g.try_call("AConfiguration_copy", &[local, other]).is_err());
        assert_eq!(g.call("AConfiguration_getGrammaticalGender", &[local]), 3);
        assert!(g
            .try_call(
                "AConfiguration_setLanguage",
                &[local, g.data + g.size as u64 - 1]
            )
            .is_err());
        g.call("AConfiguration_fromAssetManager", &[local, manager]);
        assert_eq!(g.call("AConfiguration_diff", &[conf, local]), 0);
        g.call("AConfiguration_delete", &[local]);
        assert!(g
            .try_call("AConfiguration_setDensity", &[local, 123])
            .is_err());
        g.call("AConfiguration_delete", &[conf]);
        assert!(g.try_call("AConfiguration_getDensity", &[conf]).is_err());
        assert!(g.try_call("AConfiguration_delete", &[conf]).is_err());
        let new_conf = g.call("AConfiguration_new", &[]);
        assert_ne!(new_conf, conf);
        g.runtime.configurations.shutdown().unwrap();
        assert!(g
            .try_call("AConfiguration_getDensity", &[new_conf])
            .is_err());
        assert!(g.try_call("AConfiguration_new", &[]).is_err());
        g.runtime.assets.shutdown(&g.runtime.host).unwrap();

        // A legacy guest-supplied/borrowed manager token might be adopted by
        // the old asset open path but never authorizes configuration access.
        let borrowed = Guest::new();
        let token = borrowed.runtime.host.allocate(8, true).unwrap();
        borrowed.write(borrowed.data, b"../invalid\0");
        assert_eq!(
            borrowed.call("AAssetManager_open", &[token, borrowed.data, 0]),
            0
        );
        let handle = borrowed.call("AConfiguration_new", &[]);
        assert!(borrowed
            .try_call("AConfiguration_fromAssetManager", &[handle, token])
            .is_err());
        borrowed
            .runtime
            .assets
            .shutdown(&borrowed.runtime.host)
            .unwrap();
        assert!(borrowed.runtime.host.release(token));
    }
}
