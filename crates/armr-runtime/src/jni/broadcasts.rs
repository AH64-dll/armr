//! The native host has no Android broadcast manager or sticky registry.
//! A null-receiver query therefore has no matching sticky Intent. Registering
//! a receiver cannot be acknowledged until it can actually receive broadcasts.
//! A real JVM backend continues to use its own Java method implementation.
//! https://developer.android.com/reference/android/content/Context#registerReceiver(android.content.BroadcastReceiver,android.content.IntentFilter)
use super::{
    context_dir::is_context,
    dispatch::{Call, Reply},
    reference::normalize,
};

struct Signature {
    permission_and_handler: bool,
    flags: Option<usize>,
}
fn signature(name: &str, sig: &str) -> Option<Signature> {
    if name != "registerReceiver" {
        return None;
    }
    let (permission_and_handler, flags) = match sig {
        "(Landroid/content/BroadcastReceiver;Landroid/content/IntentFilter;)Landroid/content/Intent;" => (false, None),
        "(Landroid/content/BroadcastReceiver;Landroid/content/IntentFilter;I)Landroid/content/Intent;" => (false, Some(2)),
        "(Landroid/content/BroadcastReceiver;Landroid/content/IntentFilter;Ljava/lang/String;Landroid/os/Handler;)Landroid/content/Intent;" => (true, None),
        "(Landroid/content/BroadcastReceiver;Landroid/content/IntentFilter;Ljava/lang/String;Landroid/os/Handler;I)Landroid/content/Intent;" => (true, Some(4)),
        _ => return None,
    };
    Some(Signature {
        permission_and_handler,
        flags,
    })
}

pub(super) fn register(
    call: &Call<'_>,
    name: &str,
    sig: &str,
    arg: impl Fn(usize) -> Result<u64, &'static str>,
) -> Option<Result<Reply, &'static str>> {
    let spec = signature(name, sig)?;
    Some(query_or_register(call, spec, arg))
}

fn query_or_register(
    call: &Call<'_>,
    spec: Signature,
    arg: impl Fn(usize) -> Result<u64, &'static str>,
) -> Result<Reply, &'static str> {
    let that = call.object(call.receiver)?;
    if !is_context(std::str::from_utf8(&that.payload.name).map_err(|_| "invalid Context type")?) {
        return Err("invalid registerReceiver Context");
    }
    let broadcast_receiver = arg(0)?;
    let filter = arg(1)?;
    if filter == 0 {
        return Ok(Reply::Throw("java/lang/NullPointerException", "filter"));
    }
    let filter = call.object(filter)?;
    if normalize(
        std::str::from_utf8(&filter.payload.name).map_err(|_| "invalid IntentFilter type")?,
    ) != "android/content/IntentFilter"
    {
        return Err("expected IntentFilter");
    }
    if spec.permission_and_handler {
        let permission = arg(2)?;
        let handler = arg(3)?;
        if permission != 0 {
            call.string(permission)?;
        }
        if handler != 0 {
            call.object(handler)?;
        }
        // These arguments never authorize a registration. There is no
        // broadcast to schedule or deliver, with or without a permission.
    }
    if let Some(index) = spec.flags {
        const EXPORTED: u32 = 0x2;
        const NOT_EXPORTED: u32 = 0x4;
        let flags = arg(index)? as u32;
        if flags & (EXPORTED | NOT_EXPORTED) == EXPORTED | NOT_EXPORTED {
            return Ok(Reply::Throw(
                "java/lang/IllegalArgumentException",
                "Conflicting receiver export flags",
            ));
        }
    }
    if broadcast_receiver == 0 {
        return Ok(Reply::Bits(0)); // no matching sticky Intent; no registration
    }
    call.object(broadcast_receiver)?;
    Ok(Reply::Throw(
        "java/lang/UnsupportedOperationException",
        "Android broadcast delivery is not implemented by the native host",
    ))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::jni::{
        handles::{Entry, GLOBAL_OBJECT},
        locals::Locals,
        payload::{Payload, Store},
    };
    const BASIC: &str = "(Landroid/content/BroadcastReceiver;Landroid/content/IntentFilter;)Landroid/content/Intent;";
    const FLAGS: &str = "(Landroid/content/BroadcastReceiver;Landroid/content/IntentFilter;I)Landroid/content/Intent;";
    const HANDLER: &str = "(Landroid/content/BroadcastReceiver;Landroid/content/IntentFilter;Ljava/lang/String;Landroid/os/Handler;)Landroid/content/Intent;";
    const FULL: &str = "(Landroid/content/BroadcastReceiver;Landroid/content/IntentFilter;Ljava/lang/String;Landroid/os/Handler;I)Landroid/content/Intent;";
    #[test]
    fn queries_return_absence_and_nonnull_registration_refuses() {
        let mut store = Store::default();
        for (id, ty) in [
            (1, "android/app/NativeActivity"),
            (2, "android/content/IntentFilter"),
            (3, "android/content/BroadcastReceiver"),
            (4, "java/lang/String"),
        ] {
            store
                .put(
                    GLOBAL_OBJECT,
                    id,
                    Entry {
                        identity: id,
                        backend: 0,
                        payload: Payload {
                            method: 0,
                            name: ty.as_bytes().into(),
                        },
                    },
                    b"",
                )
                .unwrap();
        }
        let locals = Locals::default();
        let call = Call {
            store: &store,
            thread: 1,
            locals: &locals,
            files: None,
            receiver: 1,
            args: 0,
        };
        let invoke = |sig, words: &[u64]| {
            register(&call, "registerReceiver", sig, |i| {
                words.get(i).copied().ok_or("missing argument")
            })
        };
        for (sig, words) in [
            (BASIC, &[0, 2][..]),
            (FLAGS, &[0, 2, 0]),
            (HANDLER, &[0, 2, 4, 0]),
            (FULL, &[0, 2, 0, 0, 4]),
        ] {
            assert!(matches!(invoke(sig, words), Some(Ok(Reply::Bits(0)))));
        }
        assert!(matches!(
            invoke(BASIC, &[3, 2]),
            Some(Ok(Reply::Throw(
                "java/lang/UnsupportedOperationException",
                _
            )))
        ));
        assert!(matches!(
            invoke(BASIC, &[0, 0]),
            Some(Ok(Reply::Throw("java/lang/NullPointerException", _)))
        ));
        assert!(matches!(
            invoke(FLAGS, &[0, 2, 6]),
            Some(Ok(Reply::Throw("java/lang/IllegalArgumentException", _)))
        ));
        assert!(matches!(
            invoke(FULL, &[0, 2, 0, 0, 6]),
            Some(Ok(Reply::Throw("java/lang/IllegalArgumentException", _)))
        ));
        assert!(matches!(invoke(BASIC, &[0, 4]), Some(Err(_))));
        assert!(matches!(invoke(BASIC, &[0, 1234]), Some(Err(_))));
        assert!(matches!(invoke(BASIC, &[1234, 2]), Some(Err(_))));
        assert!(matches!(invoke(FLAGS, &[0, 2]), Some(Err(_))));
        assert!(invoke("()Landroid/content/Intent;", &[]).is_none());
        assert!(register(&call, "unrelated", BASIC, |_| panic!(
            "unmatched call must not inspect arguments"
        ))
        .is_none());
        let bad_context = Call {
            receiver: 2,
            ..call
        };
        assert!(matches!(
            register(&bad_context, "registerReceiver", BASIC, |_| Ok(0)),
            Some(Err(_))
        ));
    }
}
