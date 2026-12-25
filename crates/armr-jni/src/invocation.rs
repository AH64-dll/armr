//! JavaVM invocation-table bridge. GetEnv (slot 6) writes the caller's
//! registered *guest* JNIEnv pointer or null, never a host-sized pointer.
//! Attach requires session-owned allocation of a new guest table; do not
//! manufacture a pointer when the real host has not bound that thread.
use crate::{
    dispatch::WriteGuest,
    table::{GuestTable, TableError},
    vm::{Error, ThreadKey, Vm},
};
pub const JVM_TRAP: u16 = 0xfe61;
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum InvokeError {
    Table(TableError),
    BadOutput,
    MissingBinding,
    UnexpectedSlot(u16),
    Vm(Error),
}
pub struct Invocation {
    object: u64,
    stubs: u64,
}
impl Invocation {
    pub fn new(object: u64, stubs: u64) -> Result<Self, TableError> {
        let data = object.checked_add(8 + 8 * 8).ok_or(TableError::Layout)?;
        let code = stubs.checked_add(8 * 8).ok_or(TableError::Layout)?;
        if object == 0
            || stubs == 0
            || object % 8 != 0
            || stubs % 4 != 0
            || !(code <= object || data <= stubs)
        {
            return Err(TableError::Layout);
        }
        Ok(Self { object, stubs })
    }
    pub fn data(&self) -> Vec<u8> {
        let mut data = (self.object + 8).to_le_bytes().to_vec();
        for slot in 0..8 {
            data.extend(if slot < 3 { 0 } else { self.stubs + 8 * slot }.to_le_bytes());
        }
        data
    }
    pub fn stubs(&self) -> Vec<u8> {
        let svc = 0xd4000001u32 | (u32::from(JVM_TRAP) << 5);
        [svc.to_le_bytes(), 0xd65f03c0u32.to_le_bytes()]
            .concat()
            .repeat(8)
    }
    pub fn slot(&self, svc: u16, pc: u64, x0: u64) -> Result<u16, TableError> {
        if x0 != self.object {
            return Err(TableError::WrongThreadOrEnvironment);
        }
        let offset = pc
            .checked_sub(self.stubs + 4)
            .ok_or(TableError::NotTableTrap)?;
        if svc != JVM_TRAP || offset % 8 != 0 || offset / 8 >= 8 {
            return Err(TableError::NotTableTrap);
        }
        if offset / 8 < 3 {
            return Err(TableError::ReservedSlot);
        }
        Ok((offset / 8) as u16)
    }
    /// A signed JNI status travels in W0 (upper 32 bits are zero).
    pub fn call(
        &self,
        vm: &Vm,
        t: ThreadKey,
        thread_table: Option<&GuestTable>,
        slot: u16,
        args: [u64; 2],
        mem: &mut impl WriteGuest,
    ) -> Result<u64, InvokeError> {
        match slot {
            // A guest may not destroy its hosting VM.
            3 => Ok(u64::from(u32::MAX)),
            6 => {
                let output = args[0];
                if output == 0 || output.checked_add(7).is_none() {
                    return Err(InvokeError::BadOutput);
                }
                let (value, code) = match vm.get_env(t, args[1] as u32) {
                    Ok(e) => {
                        let table = thread_table.ok_or(InvokeError::MissingBinding)?;
                        (table.pointer(t, e).map_err(InvokeError::Table)?, 0i32)
                    }
                    Err(Error::UnsupportedVersion) => (0, -3),
                    Err(Error::Detached) => (0, -2),
                    Err(e) => return Err(InvokeError::Vm(e)),
                };
                if !mem.write(output, &value.to_le_bytes()) {
                    return Err(InvokeError::BadOutput);
                }
                Ok(u64::from(code as u32))
            }
            n => Err(InvokeError::UnexpectedSlot(n)),
        }
    }
}
