//! What an import handler sees: the registers of one guest call and checked
//! access to guest memory.
use crate::{Host, Registers, Runtime};
use armr_bionic::{Errno, GuestMemory};

/// Largest single guest memory transfer, as in the C++ `GuestAddressSpace`.
pub const TRANSFER: u64 = 64 << 20;

/// Handlers report a message; the C++ dispatcher then ends the guest call.
pub type Outcome = Result<(), String>;

pub struct Call<'a> {
    pub trace: Option<String>,
    pub sleep_ns: Option<u64>,
    pub registers: &'a mut Registers,
    pub host: &'a Host,
    pub runtime: &'a Runtime,
    /// Set only by native execution of the real AArch64 svc instruction.
    pub(crate) raw_kernel: bool,
}

impl Call<'_> {
    pub fn x(&self, index: usize) -> u64 {
        self.registers.x[index]
    }
    pub fn ret(&mut self, value: u64) -> Outcome {
        self.registers.x[0] = value;
        Ok(())
    }
    /// A C `int` result.
    pub fn ret_int(&mut self, value: i32) -> Outcome {
        self.ret(i64::from(value) as u64)
    }
    /// A kernel syscall returns the negative errno; a libc wrapper returns
    /// -1 and writes the actual guest thread's errno. Raw kernel calls never
    /// update userspace errno storage.
    pub(crate) fn errno_failure(&mut self, errno: i32) -> Outcome {
        if self.raw_kernel {
            self.ret_int(-errno)
        } else {
            self.host.set_errno(errno);
            self.ret_int(-1)
        }
    }
    pub fn d(&self, index: usize) -> f64 {
        f64::from_bits(self.registers.v[index][0])
    }
    pub fn s(&self, index: usize) -> f32 {
        f32::from_bits(self.registers.v[index][0] as u32)
    }
    pub fn ret_d(&mut self, value: f64) -> Outcome {
        self.registers.v[0] = [value.to_bits(), 0];
        Ok(())
    }
    pub fn ret_s(&mut self, value: f32) -> Outcome {
        self.registers.v[0] = [u64::from(value.to_bits()), 0];
        Ok(())
    }
}

/// A transfer size the runtime accepts.
pub fn size(bytes: u64) -> Result<usize, String> {
    if bytes > TRANSFER {
        return Err("guest memory operation exceeds its transfer bound".into());
    }
    Ok(bytes as usize)
}

/// Why a string scan stopped.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Stop {
    Terminator,
    Bound,
    Unreadable,
}

/// Reads guest memory front to back in pieces, down to single bytes at the
/// edge of a mapping, so that exactly the readable bytes are seen.
pub struct Reader<'a> {
    host: &'a Host,
    next: u64,
    buffer: [u8; 4096],
    at: usize,
    filled: usize,
    piece: usize,
}

impl<'a> Reader<'a> {
    pub fn new(host: &'a Host, address: u64) -> Self {
        Self {
            host,
            next: address,
            buffer: [0; 4096],
            at: 0,
            filled: 0,
            piece: 64,
        }
    }
    /// The readable bytes that come next; empty at an unreadable address.
    pub fn chunk(&mut self) -> &[u8] {
        if self.at == self.filled {
            self.at = 0;
            self.filled = 0;
            let page = 4096 - (self.next & 4095) as usize;
            let mut size = self.piece.min(page);
            // Address 0 and the wrap past the top of memory end the scan.
            while size > 0 && self.next != 0 {
                if self.host.read(self.next, &mut self.buffer[..size]) {
                    self.filled = size;
                    self.next = self.next.wrapping_add(size as u64);
                    self.piece = (size * 2).min(4096);
                    break;
                }
                size /= 2;
            }
        }
        &self.buffer[self.at..self.filled]
    }
    pub fn consume(&mut self, count: usize) {
        self.at += count;
    }
    pub fn byte(&mut self) -> Option<u8> {
        let byte = *self.chunk().first()?;
        self.consume(1);
        Some(byte)
    }
}

impl Host {
    /// Bytes before the terminator, the bound or unreadable memory.
    pub fn string_length(&self, address: u64, bound: u64) -> (u64, Stop) {
        let bound = bound.min(TRANSFER);
        let mut reader = Reader::new(self, address);
        let mut length = 0;
        while length < bound {
            let chunk = reader.chunk();
            if chunk.is_empty() {
                return (length, Stop::Unreadable);
            }
            let count = (chunk.len() as u64).min(bound - length) as usize;
            if let Some(end) = chunk[..count].iter().position(|&b| b == 0) {
                return (length + end as u64, Stop::Terminator);
            }
            reader.consume(count);
            length += count as u64;
        }
        (length, Stop::Bound)
    }
    /// Length for the `strlen` family: a string that runs into unreadable
    /// memory ends there, because guests pass garbage pointers during start
    /// up and the C++ runtime has always let them go on.
    pub fn tolerant_length(&self, address: u64) -> Result<u64, String> {
        if address == 0 {
            return Err("guest string pointer is null".into());
        }
        let (length, stop) = self.string_length(address, TRANSFER);
        if stop == Stop::Unreadable {
            crate::log(&format!(
                "ISOMR_STRLEN_FAIL addr={address:x} scanned={length}"
            ));
        }
        Ok(length)
    }
    pub fn bytes(&self, address: u64, count: u64) -> Result<Vec<u8>, String> {
        let mut bytes = Vec::new();
        bytes
            .try_reserve_exact(size(count)?)
            .map_err(|_| "guest string copy allocation failed")?;
        bytes.resize(count as usize, 0);
        if !self.read(address, &mut bytes) {
            return Err("guest string copy touches an invalid range".into());
        }
        Ok(bytes)
    }
    /// A terminated string of fewer than `limit` bytes, without terminator.
    pub fn string(&self, address: u64, limit: u64) -> Option<Vec<u8>> {
        match self.string_length(address, limit) {
            (length, Stop::Terminator) => self.bytes(address, length).ok(),
            _ => None,
        }
    }
    pub fn read_u32(&self, address: u64) -> Option<u32> {
        let mut bytes = [0; 4];
        self.read(address, &mut bytes)
            .then(|| u32::from_le_bytes(bytes))
    }
    pub fn read_u64(&self, address: u64) -> Option<u64> {
        let mut bytes = [0; 8];
        self.read(address, &mut bytes)
            .then(|| u64::from_le_bytes(bytes))
    }
    pub fn write_u32(&self, address: u64, value: u32) -> bool {
        self.write(address, &value.to_le_bytes())
    }
    pub fn write_u64(&self, address: u64, value: u64) -> bool {
        self.write(address, &value.to_le_bytes())
    }
}

/// Lets `armr-bionic`'s services run over the live runtime's memory.
impl GuestMemory for Host {
    fn check_read(&self, address: u64, size: usize) -> Result<(), Errno> {
        let mut probe = vec![0; size];
        GuestMemory::read(self, address, &mut probe)
    }
    fn check_write(&self, address: u64, size: usize) -> Result<(), Errno> {
        if self.writable(address, size) {
            Ok(())
        } else {
            Err(Errno::FAULT)
        }
    }
    fn read(&self, address: u64, out: &mut [u8]) -> Result<(), Errno> {
        if Host::read(self, address, out) {
            Ok(())
        } else {
            Err(Errno::FAULT)
        }
    }
    fn write(&mut self, address: u64, bytes: &[u8]) -> Result<(), Errno> {
        if Host::write(self, address, bytes) {
            Ok(())
        } else {
            Err(Errno::FAULT)
        }
    }
}
