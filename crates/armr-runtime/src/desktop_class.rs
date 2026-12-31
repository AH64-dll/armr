//! Retrieve the actual binary name of a desktop VM class. A subclass known to
//! OpenJDK need not appear in the compatibility backend's finite class table.
use super::super::jni_abi::Receive;
use super::*;
use std::ffi::CStr;
#[no_mangle]
unsafe extern "C" fn armr_jvm_class_name(
    desktop: &Desktop,
    id: u64,
    ctx: *mut c_void,
    receive: Receive,
) -> i32 {
    catch_unwind(AssertUnwindSafe(|| -> Result<()> {
        let mut lock = desktop.0.lock().map_err(|_| "JVM unavailable")?;
        let vm = lock.as_mut().ok_or("JVM not started")?;
        let stored = vm.tokens.strong(id)?;
        if !stored.class {
            return Err("not a desktop class");
        }
        let env = vm.environment(false)?;
        // SAFETY: the ID belongs to this VM/thread. A scoped JNI frame owns
        // both temporaries on success and exception; the callback copies the name.
        unsafe {
            let api = &**env;
            let pending = api.ExceptionCheck.ok_or("no exception check")?;
            let push = api.PushLocalFrame.ok_or("no frame")?;
            let pop = api.PopLocalFrame.ok_or("no frame")?;
            let get_class = api.GetObjectClass.ok_or("no class lookup")?;
            let lookup = api.GetMethodID.ok_or("no method lookup")?;
            let call = api.CallObjectMethodA.ok_or("no Java call")?;
            let get_utf = api.GetStringUTFChars.ok_or("no string access")?;
            let release_utf = api.ReleaseStringUTFChars.ok_or("no string release")?;
            if pending(env) != JNI_FALSE || push(env, 4) != JNI_OK {
                return Err("JVM not ready");
            }
            let text = (|| -> Result<Vec<u8>> {
                let obj = stored.raw as jobject;
                let class = get_class(env, obj);
                if class.is_null() {
                    return Err("no class");
                }
                let mid = lookup(
                    env,
                    class,
                    c"getName".as_ptr(),
                    c"()Ljava/lang/String;".as_ptr(),
                );
                if mid.is_null() {
                    return Err("no Class.getName");
                }
                let name = call(env, obj, mid, ptr::null());
                if name.is_null() || pending(env) != JNI_FALSE {
                    return Err("failed Class.getName");
                }
                let raw = get_utf(env, name, ptr::null_mut());
                if raw.is_null() {
                    return Err("failed class-name access");
                }
                let mut copied = CStr::from_ptr(raw).to_bytes().to_vec();
                release_utf(env, name, raw);
                for b in &mut copied {
                    if *b == b'.' {
                        *b = b'/';
                    }
                }
                Ok(copied)
            })();
            pop(env, ptr::null_mut());
            let text = text?;
            if receive(ctx, text.as_ptr().cast(), text.len()) == 0 {
                return Err("failed class-name copy");
            }
        }
        Ok(())
    }))
    .ok()
    .and_then(Result::ok)
    .is_some()
    .into()
}
