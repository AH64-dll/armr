//! API 33 typed PackageManager flags are 64-bit, unlike their old int overloads.
use super::{
    dispatch::{Call, Reply},
    reference::normalize,
};

#[derive(Clone, Copy)]
pub(super) enum Flags {
    Package,
    Application,
}

impl Flags {
    fn class(self) -> &'static str {
        match self {
            Self::Package => "android/content/pm/PackageManager$PackageInfoFlags",
            Self::Application => "android/content/pm/PackageManager$ApplicationInfoFlags",
        }
    }

    fn descriptor(self) -> &'static str {
        match self {
            Self::Package => "Landroid/content/pm/PackageManager$PackageInfoFlags;",
            Self::Application => "Landroid/content/pm/PackageManager$ApplicationInfoFlags;",
        }
    }

    pub(super) fn read(self, call: &Call<'_>, handle: u64) -> Result<u64, &'static str> {
        let entry = call.object(handle)?;
        let ty = std::str::from_utf8(&entry.payload.name).map_err(|_| "invalid flags receiver")?;
        if normalize(ty) != self.class() {
            return Err("wrong PackageManager flags class");
        }
        let raw = std::str::from_utf8(call.store.text(entry.identity))
            .map_err(|_| "invalid PackageManager flags payload")?;
        raw.parse::<u64>()
            .map_err(|_| "uninitialized PackageManager flags")
    }

    pub(super) fn method(
        call: &Call<'_>,
        kind: u32,
        class: &str,
        name: &str,
        sig: &str,
        arg: impl Fn(usize) -> Result<u64, &'static str>,
    ) -> Option<Result<Reply, &'static str>> {
        let flags = match class {
            "android/content/pm/PackageManager$PackageInfoFlags" => Self::Package,
            "android/content/pm/PackageManager$ApplicationInfoFlags" => Self::Application,
            _ => return None,
        };
        match (kind, name) {
            (4, "of") if sig.strip_prefix("(J)") == Some(flags.descriptor()) => Some(
                arg(0)
                    .map(|value| Reply::Object(flags.descriptor(), value.to_string().into_bytes())),
            ),
            (2, "getValue") if sig == "()J" => {
                Some(flags.read(call, call.receiver).map(Reply::Bits))
            }
            _ => None,
        }
    }
}
