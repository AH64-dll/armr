//! Portable value types shared across ARMR's first-party Rust crates.
#![forbid(unsafe_code)]

use std::{error::Error, fmt};

/// A guest virtual address. Converting this value into a host pointer is never implicit.
#[repr(transparent)]
#[derive(Debug, Copy, Clone, Eq, PartialEq, Ord, PartialOrd, Hash, Default)]
pub struct GuestAddress(pub u64);
impl GuestAddress {
    pub const fn new(value: u64) -> Self {
        Self(value)
    }
    pub const fn get(self) -> u64 {
        self.0
    }
    pub fn checked_add(self, offset: u64) -> Option<Self> {
        self.0.checked_add(offset).map(Self)
    }
}

/// A non-overflowing half-open guest range. Empty ranges are valid.
#[derive(Debug, Copy, Clone, Eq, PartialEq, Hash)]
pub struct GuestRange {
    start: GuestAddress,
    len: u64,
    end: GuestAddress,
}
impl GuestRange {
    pub fn new(start: GuestAddress, len: u64) -> Result<Self> {
        let end = start
            .checked_add(len)
            .ok_or_else(|| ArmrError::new(ErrorKind::Overflow, "guest range end overflows"))?;
        Ok(Self { start, len, end })
    }
    pub const fn start(self) -> GuestAddress {
        self.start
    }
    pub const fn len(self) -> u64 {
        self.len
    }
    pub const fn is_empty(self) -> bool {
        self.len == 0
    }
    pub const fn end_exclusive(self) -> GuestAddress {
        self.end
    }
    pub fn contains(self, address: GuestAddress) -> bool {
        address >= self.start && address < self.end
    }
    pub fn contains_range(self, other: Self) -> bool {
        other.start >= self.start && other.end <= self.end
    }
}

/// Stable error categories across platform/service boundaries.
#[non_exhaustive]
#[derive(Debug, Copy, Clone, Eq, PartialEq)]
pub enum ErrorKind {
    InvalidInput,
    Overflow,
    Unsupported,
    Unavailable,
    PermissionDenied,
    Io,
    Protocol,
    Cancelled,
    Internal,
}
#[derive(Debug, Clone, Eq, PartialEq)]
pub struct ArmrError {
    pub kind: ErrorKind,
    pub message: String,
}
impl ArmrError {
    pub fn new(kind: ErrorKind, message: impl Into<String>) -> Self {
        Self {
            kind,
            message: message.into(),
        }
    }
}
impl fmt::Display for ArmrError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{:?}: {}", self.kind, self.message)
    }
}
impl Error for ArmrError {}
impl From<std::io::Error> for ArmrError {
    fn from(value: std::io::Error) -> Self {
        use std::io::ErrorKind as Io;
        let kind = match value.kind() {
            Io::PermissionDenied => ErrorKind::PermissionDenied,
            Io::InvalidInput | Io::InvalidData => ErrorKind::InvalidInput,
            Io::Unsupported => ErrorKind::Unsupported,
            Io::NotFound => ErrorKind::Unavailable,
            _ => ErrorKind::Io,
        };
        Self::new(kind, value.to_string())
    }
}
pub type Result<T> = std::result::Result<T, ArmrError>;
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn half_open_and_overflow() {
        let range = GuestRange::new(GuestAddress(8), 4).unwrap();
        assert!(!range.contains(GuestAddress(7)));
        assert!(range.contains(GuestAddress(8)));
        assert!(range.contains(GuestAddress(11)));
        assert!(!range.contains(GuestAddress(12)));
        assert!(range.contains_range(GuestRange::new(GuestAddress(12), 0).unwrap()));
        assert!(GuestRange::new(GuestAddress(u64::MAX), 1).is_err());
    }
    #[test]
    fn io_error_has_category() {
        let error = ArmrError::from(std::io::Error::new(
            std::io::ErrorKind::PermissionDenied,
            "test",
        ));
        assert_eq!(error.kind, ErrorKind::PermissionDenied);
    }
}
