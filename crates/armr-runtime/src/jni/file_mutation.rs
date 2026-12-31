//! Exact Java File mutators. The typed Boolean JNI dispatcher validates the
//! receiver and A/V/direct arguments before this framework method is called.
use super::{
    context_dir::native_text,
    dispatch::{Call, Reply},
    file_path::normalize as normalize_path,
    reference::normalize as normalize_class,
};
use crate::files::{Files, JavaFileMutation};

#[derive(Clone, Copy)]
pub(super) struct Mutation(JavaFileMutation);

fn guest_absolute(files: &Files, raw: &[u8]) -> Option<String> {
    if raw.is_empty() {
        return None;
    }
    let value = native_text(&normalize_path(raw))?;
    if value.starts_with('/') {
        Some(value)
    } else {
        Some(format!(
            "{}/{}",
            files.guest_cwd()?.trim_end_matches('/'),
            value
        ))
    }
}

impl Mutation {
    pub(super) fn lookup(kind: u32, name: &str, sig: &str) -> Option<Self> {
        use JavaFileMutation::*;
        Some(Self(match (kind, name, sig) {
            (3, "mkdir", "()Z") => Mkdir,
            (3, "mkdirs", "()Z") => Mkdirs,
            (3, "createNewFile", "()Z") => CreateNew,
            (3, "delete", "()Z") => Delete,
            (3, "renameTo", "(Ljava/io/File;)Z") => Rename,
            _ => return None,
        }))
    }

    pub(super) fn invoke(
        self,
        call: &Call<'_>,
        source: &[u8],
        arg: impl Fn(usize) -> Result<u64, &'static str>,
    ) -> Result<Reply, &'static str> {
        use JavaFileMutation::*;
        // Null rename destination is Java NullPointerException, not an empty
        // path or a successful operation.
        let destination = if matches!(self.0, Rename) {
            let handle = arg(0)?;
            if handle == 0 {
                return Ok(Reply::Throw(
                    "java/lang/NullPointerException",
                    "null rename destination",
                ));
            }
            let entry = call.object(handle)?;
            let ty = std::str::from_utf8(&entry.payload.name)
                .map_err(|_| "invalid File rename destination type")?;
            if normalize_class(ty) != "java/io/File" {
                return Err("invalid File rename destination");
            }
            Some(call.store.text(entry.identity))
        } else {
            None
        };
        let unavailable = || {
            if matches!(self.0, CreateNew) {
                Reply::Throw(
                    "java/io/IOException",
                    "private data file could not be created",
                )
            } else {
                Reply::Bits(0)
            }
        };
        let Some((files, package)) = call.files.zip(call.store.package.name()) else {
            return Ok(unavailable());
        };
        let Some(path) = guest_absolute(files, source) else {
            return Ok(unavailable());
        };
        let target = match destination {
            Some(raw) => match guest_absolute(files, raw) {
                Some(path) => Some(path),
                None => return Ok(unavailable()),
            },
            None => None,
        };
        Ok(
            match files.java_file_mutation(self.0, package, &path, target.as_deref()) {
                Ok(changed) => Reply::Bits(changed.into()),
                Err(_) => unavailable(),
            },
        )
    }
}
