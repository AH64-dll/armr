//! Native adapter for the same typed and bounded launcher manifest as `armr`.
use super::guarded;
use armr_package::{launch_directory, load_launch_profile, GameDriver};
use std::ffi::{c_char, c_int, c_void, CStr};
use std::path::Path;
#[path = "profile_catalog.rs"]
mod profile_catalog;

#[repr(C)]
struct Text {
    data: *const c_char,
    len: usize,
}
impl From<&str> for Text {
    fn from(s: &str) -> Self {
        Self {
            data: s.as_ptr().cast(),
            len: s.len(),
        }
    }
}

/// Core host-backed Android DSO identities for the real game launcher.
/// Admission still resolves each ELF import independently; this list does not
/// promise every symbol, synthesize a provider, or grant filesystem access.
/// Conditional providers such as AAudio are added only if their backend exists.
const ANDROID_DSO: &[&str] = &[
    "libandroid.so",
    "libc.so",
    "libdl.so",
    "libEGL.so",
    "libGLESv1_CM.so",
    "libGLESv2.so",
    "libGLESv3.so",
    "liblog.so",
    "libm.so",
    "libmediandk.so",
    "libOpenSLES.so",
    "libstdc++.so",
    "libz.so",
    "libjnigraphics.so",
];
#[no_mangle]
extern "C" fn armr_profile_visit_android_sonames_v1(
    receive: Option<extern "C" fn(*mut c_void, Text) -> c_int>,
    out: *mut c_void,
) -> c_int {
    let Some(receive) = receive else {
        return 0;
    };
    i32::from(
        ANDROID_DSO
            .iter()
            .all(|&name| receive(out, Text::from(name)) != 0),
    )
}

// Zero is never a valid render timeout. Native callers pass a borrowed, bounded
// UTF-8 argument; both executable and profile paths use the very same parser.
#[no_mangle]
unsafe extern "C" fn armr_profile_parse_timeout_v1(text: Text) -> u64 {
    if text.data.is_null() || text.len == 0 || text.len > 256 * 1024 {
        return 0;
    }
    // SAFETY: the host keeps this slice live and unmodified for the call.
    let bytes = unsafe { std::slice::from_raw_parts(text.data.cast::<u8>(), text.len) };
    std::str::from_utf8(bytes)
        .ok()
        .and_then(armr_package::parse_render_timeout)
        .unwrap_or(0)
}

// Field order is the C contract in include/armr_profile_file.h.
#[repr(C)]
struct View {
    id: Text,
    name: Text,
    payload: Text,
    data: Text,
    root_lib: Text,
    package_name: Text,
    package_version: Text,
    package_code_path: Text,
    exe: Text,
    script: Text,
    description: Text,
    render_timeout: u64,
    heap_capacity_mib: u32,
    pvz: u32,
    host_inflate: u32,
    compact_heap: u32,
    native_activity: u32,
    native_activity_entry: Text,
    native_activity_worker_render: u32,
    native_activity_recreate_once: u32,
    native_activity_guest_owner_render: u32,
}

#[no_mangle]
unsafe extern "C" fn armr_load_game_profile_v1(
    path: *const c_char,
    receive: Option<unsafe extern "C" fn(*mut c_void, *const View) -> c_int>,
    out: *mut c_void,
    error: *mut c_char,
    capacity: usize,
) -> c_int {
    // SAFETY: the host supplies a live output object, NUL-terminated UTF-8
    // path and writable error buffer. The callback borrows this stack view
    // only for the duration of this call and handles its own exceptions.
    unsafe {
        guarded(error, capacity, || {
            if path.is_null() || out.is_null() {
                return Err("missing game profile input".into());
            }
            let receive = receive.ok_or("missing game profile output callback")?;
            let path = CStr::from_ptr(path)
                .to_str()
                .map_err(|_| "profile path is not UTF-8")?;
            let path = std::path::absolute(Path::new(path)).map_err(|e| e.to_string())?;
            let profile = load_launch_profile(&path).map_err(|e| e.to_string())?;
            let root = path
                .parent()
                .and_then(Path::parent)
                .ok_or("missing library root")?;
            let folder = |dir| launch_directory(root, dir).map_err(|e| e.to_string());
            let payload = folder(&profile.payload_dir)?;
            let data = folder(&profile.data_dir)?;
            if profile.driver == GameDriver::ManagedPilot {
                return Err(
                    "managed_pilot is a Rust CLI path, not a native-game host profile".into(),
                );
            }
            if profile.driver == GameDriver::ManagedMixedPilot {
                return Err(
                    "managed_mixed_pilot is a Rust CLI path, not a native-game host profile".into(),
                );
            }
            let native_activity = if profile.driver == GameDriver::NativeActivity {
                Some(
                    armr_package::validate_native_activity_payload(
                        &payload,
                        &profile.package_name,
                        &profile.root_lib,
                    )
                    .map_err(|e| e.to_string())?,
                )
            } else {
                None
            };
            let view = View {
                id: profile.id.as_str().into(),
                name: profile.name.as_str().into(),
                payload: payload.to_str().ok_or("payload path is not UTF-8")?.into(),
                data: data.to_str().ok_or("data path is not UTF-8")?.into(),
                root_lib: profile.root_lib.as_str().into(),
                package_name: profile.package_name.as_str().into(),
                package_version: profile.package_version.as_str().into(),
                package_code_path: profile.package_code_path.as_str().into(),
                exe: profile.exe.as_str().into(),
                script: profile.script.as_str().into(),
                description: profile.description.as_str().into(),
                render_timeout: profile.render_timeout,
                heap_capacity_mib: profile.heap_capacity_mib,
                pvz: u32::from(profile.driver == GameDriver::Pvz),
                host_inflate: u32::from(profile.host_inflate),
                compact_heap: u32::from(profile.compact_heap),
                native_activity: u32::from(native_activity.is_some()),
                native_activity_entry: native_activity
                    .as_ref()
                    .map_or("", |route| route.entry.as_str())
                    .into(),
                native_activity_worker_render: u32::from(profile.native_activity_worker_render),
                native_activity_recreate_once: u32::from(profile.native_activity_recreate_once),
                native_activity_guest_owner_render: u32::from(
                    profile.native_activity_guest_owner_render,
                ),
            };
            if receive(out, &view) == 0 {
                return Err("cannot copy game profile".into());
            }
            Ok(())
        })
    }
}

/// Revalidate using the selected payload after the native game session lease
/// has been acquired. A cooperative importer can replace the payload between
/// the initial profile read and lease acquisition; do not use a stale entry.
#[no_mangle]
unsafe extern "C" fn armr_validate_native_activity_entry_v1(
    payload: *const c_char,
    package: *const c_char,
    root_library: *const c_char,
    receive: Option<unsafe extern "C" fn(*mut c_void, Text) -> c_int>,
    out: *mut c_void,
    error: *mut c_char,
    capacity: usize,
) -> c_int {
    // Older consumers only requested the entry symbol.
    unsafe {
        armr_validate_native_activity_entry_v2(
            payload,
            package,
            root_library,
            receive,
            out,
            std::ptr::null_mut(),
            error,
            capacity,
        )
    }
}

#[no_mangle]
unsafe extern "C" fn armr_validate_native_activity_entry_v2(
    payload: *const c_char,
    package: *const c_char,
    root_library: *const c_char,
    receive: Option<unsafe extern "C" fn(*mut c_void, Text) -> c_int>,
    out: *mut c_void,
    orientation: *mut u32,
    error: *mut c_char,
    capacity: usize,
) -> c_int {
    // SAFETY: caller holds the selected game lease, keeps these terminated
    // UTF-8 strings live and copies callback text synchronously.
    unsafe {
        guarded(error, capacity, || {
            if payload.is_null() || package.is_null() || root_library.is_null() || out.is_null() {
                return Err("missing NativeActivity validation input".into());
            }
            let receive = receive.ok_or("missing NativeActivity entry callback")?;
            let utf8 = |text| {
                CStr::from_ptr(text)
                    .to_str()
                    .map_err(|_| "NativeActivity validation input is not UTF-8")
            };
            let route = armr_package::validate_native_activity_payload(
                Path::new(utf8(payload)?),
                utf8(package)?,
                utf8(root_library)?,
            )
            .map_err(|e| e.to_string())?;
            if receive(out, route.entry.as_str().into()) == 0 {
                return Err("cannot copy NativeActivity entry".into());
            }
            if !orientation.is_null() {
                *orientation = match route.fixed_portrait {
                    Some(true) => 1,
                    Some(false) => 2,
                    None => 0,
                };
            }
            Ok(())
        })
    }
}

/// Return the shared Unicode directory used by --game profile, compatibility
/// policy and script lookup. The C++ callback copies the text synchronously.
#[no_mangle]
unsafe extern "C" fn armr_find_games_directory_v1(
    receive: Option<unsafe extern "C" fn(*mut c_void, Text) -> c_int>,
    out: *mut c_void,
) -> c_int {
    // SAFETY: out is the host's live result object; callback cannot retain the
    // slice. The legacy directory API uses return 0 rather than an error buffer.
    unsafe {
        guarded(std::ptr::null_mut(), 0, || {
            if out.is_null() {
                return Err("missing directory destination".into());
            }
            let root = armr_package::find_library_root().map_err(|e| e.to_string())?;
            let games = root.join("games");
            let path = games.to_str().ok_or("games directory is not UTF-8")?;
            if receive.ok_or("missing directory receiver")?(out, path.into()) == 0 {
                return Err("could not copy games directory".into());
            }
            Ok(())
        })
    }
}

// Report the complete eligible, sorted sibling catalog before guest load.
// The callback synchronously copies each borrowed UTF-8 name.
#[no_mangle]
unsafe extern "C" fn armr_profile_native_siblings_v1(
    payload: *const c_char,
    receive: Option<unsafe extern "C" fn(*mut c_void, Text) -> c_int>,
    out: *mut c_void,
    error: *mut c_char,
    capacity: usize,
) -> c_int {
    // SAFETY: the native launcher provides its trusted payload path, live
    // result object, synchronous callback, and writable error buffer.
    unsafe {
        guarded(error, capacity, || {
            if payload.is_null() || out.is_null() {
                return Err("missing sibling catalog input".into());
            }
            let receive = receive.ok_or("missing sibling catalog receiver")?;
            let path = CStr::from_ptr(payload)
                .to_str()
                .map_err(|_| "payload path is not UTF-8")?;
            for name in
                profile_catalog::sibling_catalog(Path::new(path)).map_err(|e| e.to_string())?
            {
                if receive(out, name.as_str().into()) == 0 {
                    return Err("could not copy sibling name".into());
                }
            }
            Ok(())
        })
    }
}
