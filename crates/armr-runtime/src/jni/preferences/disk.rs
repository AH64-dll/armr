//! A versioned ARMR-local preference snapshot. Byte keys and strings retain
//! JNI modified UTF-8; this is deliberately not an Android XML importer.
use super::{Value, Values};
use crate::files::Files;
use armr_jni::text::JavaString;
use cap_std::fs::OpenOptions;
use std::io::{self, Read, Write};

pub(super) const LIMIT: usize = 1024 * 1024;
pub(super) const COUNT: usize = 4096;
pub(super) const KEY: usize = 4096;
pub(super) const TEXT: usize = 65536;
const HEADER: &[u8] = b"ARMPRF\x01\0";

pub(super) fn valid_string(bytes: &[u8]) -> bool {
    JavaString::from_storage(bytes).is_ok()
}

pub(super) fn filename(name: &[u8]) -> Option<String> {
    // Binary names are encoded as lowercase hex to avoid separator traversal,
    // disk-dependent case folding, and Windows reserved names. Limit component
    // length to fit portable filesystems.
    if name.is_empty()
        || name.len() > 112
        || !valid_string(name)
        || matches!(name, b"." | b"..")
        || name.contains(&b'/')
        || name.contains(&b'\\')
        || name.contains(&b':')
        || name.contains(&0)
        || name.windows(2).any(|v| v == [0xc0, 0x80])
    {
        return None;
    }
    use std::fmt::Write;
    let mut encoded = String::from("armr-");
    for b in name {
        write!(&mut encoded, "{b:02x}").ok()?;
    }
    encoded.push_str(".prefs");
    Some(encoded)
}

pub(super) fn pack(values: &Values) -> Option<Vec<u8>> {
    if values.len() > COUNT {
        return None;
    }
    let mut out = HEADER.to_vec();
    out.extend_from_slice(&(values.len() as u32).to_le_bytes());
    // Sorted keys keep storage byte-for-byte deterministic.
    for (key, value) in values {
        if key.len() > KEY || !valid_string(key) {
            return None;
        }
        let (tag, bytes): (u8, Vec<u8>) = match value {
            Value::Int(n) => (1, n.to_le_bytes().to_vec()),
            Value::Long(n) => (2, n.to_le_bytes().to_vec()),
            Value::Boolean(n) => (3, vec![u8::from(*n)]),
            Value::Text(s) if s.len() <= TEXT && valid_string(s) => (4, s.clone()),
            Value::Float(n) => (5, n.to_le_bytes().to_vec()),
            _ => return None,
        };
        let size = 9 + key.len() + bytes.len();
        if size > LIMIT - out.len() {
            return None;
        }
        out.extend_from_slice(&(key.len() as u32).to_le_bytes());
        out.extend_from_slice(key);
        out.push(tag);
        out.extend_from_slice(&(bytes.len() as u32).to_le_bytes());
        out.extend_from_slice(&bytes);
    }
    Some(out)
}

pub(super) fn unpack(mut src: &[u8]) -> Option<Values> {
    if src.len() > LIMIT {
        return None;
    }
    src = src.strip_prefix(HEADER)?;
    fn take<'a>(src: &mut &'a [u8], count: usize) -> Option<&'a [u8]> {
        let (a, b) = src.split_at_checked(count)?;
        *src = b;
        Some(a)
    }
    fn count(src: &mut &[u8]) -> Option<usize> {
        Some(u32::from_le_bytes(take(src, 4)?.try_into().ok()?) as usize)
    }
    let n = count(&mut src)?;
    if n > COUNT {
        return None;
    }
    let mut values = Values::new();
    for _ in 0..n {
        let len = count(&mut src)?;
        if len > KEY {
            return None;
        }
        let key = take(&mut src, len)?.to_vec();
        if !valid_string(&key) {
            return None;
        }
        let tag = take(&mut src, 1)?[0];
        let len = count(&mut src)?;
        if len > TEXT {
            return None;
        }
        let data = take(&mut src, len)?;
        let value = match tag {
            1 => Value::Int(u32::from_le_bytes(data.try_into().ok()?)),
            2 => Value::Long(u64::from_le_bytes(data.try_into().ok()?)),
            3 => Value::Boolean(match data {
                [0] => false,
                [1] => true,
                _ => return None,
            }),
            4 if valid_string(data) => Value::Text(data.to_vec()),
            5 => Value::Float(u32::from_le_bytes(data.try_into().ok()?)),
            _ => return None,
        };
        if values.insert(key, value).is_some() {
            return None;
        }
    }
    src.is_empty().then_some(values)
}

#[derive(Clone, Copy)]
pub(super) struct Backing<'a> {
    pub files: &'a Files,
    pub package: &'a str,
}

impl Backing<'_> {
    pub(super) fn load(self, name: &[u8]) -> io::Result<Values> {
        let invalid = || io::Error::from(io::ErrorKind::InvalidData);
        let name = filename(name).ok_or_else(invalid)?;
        let dir = match self.files.java_preferences_dir(self.package, false) {
            Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(Values::new()),
            other => other?,
        };
        let mut options = OpenOptions::new();
        options.read(true);
        #[cfg(unix)]
        {
            use cap_std::fs::OpenOptionsExt;
            options.custom_flags(libc::O_NONBLOCK | libc::O_NOFOLLOW);
        }
        let file = match dir.open_with(&name, &options) {
            Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(Values::new()),
            other => other?,
        };
        let meta = file.metadata()?;
        if !meta.is_file() || meta.len() > LIMIT as u64 {
            return Err(invalid());
        }
        let mut bytes = Vec::new();
        file.take(LIMIT as u64 + 1).read_to_end(&mut bytes)?;
        unpack(&bytes).ok_or_else(invalid)
    }

    pub(super) fn publish(self, name: &[u8], bytes: &[u8]) -> io::Result<()> {
        let name = filename(name).ok_or(io::ErrorKind::InvalidInput)?;
        if bytes.len() > LIMIT {
            return Err(io::ErrorKind::InvalidInput.into());
        }
        let dir = self.files.java_preferences_dir(self.package, true)?;
        let mut random = [0u8; 8];
        getrandom::fill(&mut random)
            .map_err(|_| io::Error::other("preference temp name unavailable"))?;
        let temp = format!(".armr-pref-{:016x}.tmp", u64::from_le_bytes(random));
        let mut options = OpenOptions::new();
        options.write(true).create_new(true);
        #[cfg(unix)]
        {
            use cap_std::fs::OpenOptionsExt;
            options.mode(0o600);
        }
        let mut file = dir.open_with(&temp, &options)?;
        let result = (|| {
            file.write_all(bytes)?;
            file.sync_all()?;
            drop(file);
            dir.rename(&temp, &dir, &name)?;
            Ok(())
        })();
        if result.is_err() {
            let _ = dir.remove_file(&temp);
        }
        result
    }
}
