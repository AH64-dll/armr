//! Android permission grants are decisions of an installed-package/UID
//! authority. A manifest declaration, host account, or unknown integer-method
//! default is not a grant. Native-only ARMR has no such authority yet.
use super::{
    context_dir::is_context,
    dispatch::{Call, Reply},
    reference::normalize,
};

pub(super) fn query(
    call: &Call<'_>,
    kind: u32,
    class: &str,
    name: &str,
    sig: &str,
    arg: impl Fn(usize) -> Result<u64, &'static str>,
) -> Option<Result<Reply, &'static str>> {
    if kind != 1 {
        return None;
    }
    let pm = class == "android/content/pm/PackageManager";
    let matched =
        (pm && name == "checkPermission" && sig == "(Ljava/lang/String;Ljava/lang/String;)I")
            || (is_context(class)
                && matches!(
                    (name, sig),
                    ("checkPermission", "(Ljava/lang/String;II)I")
                        | (
                            "checkSelfPermission"
                                | "checkCallingPermission"
                                | "checkCallingOrSelfPermission",
                            "(Ljava/lang/String;)I"
                        )
                ));
    if !matched {
        return None;
    }
    Some((|| {
        let receiver = call.object(call.receiver)?;
        let ty = normalize(
            std::str::from_utf8(&receiver.payload.name)
                .map_err(|_| "invalid permission receiver")?,
        );
        if (pm && ty != class) || (!pm && !is_context(ty)) {
            return Err("wrong Android permission receiver");
        }
        let denied = Reply::Bits(u64::from(u32::MAX)); // Android PERMISSION_DENIED == -1.
        let permission = arg(0)?;
        if permission == 0 {
            return Ok(if pm {
                denied
            } else {
                Reply::Throw("java/lang/IllegalArgumentException", "permission is null")
            });
        }
        let _ = call.string(permission)?;
        if pm {
            let package = arg(1)?;
            if package != 0 {
                let _ = call.string(package)?;
            }
        }
        Ok(denied)
    })())
}
