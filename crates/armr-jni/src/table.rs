//! Materializes the JNI 1.6 guest JNIEnv and callable AArch64 trampolines.
//! The embedding must map the object/table read-only and the stubs RX only,
//! keep the mappings valid until detach, and route only this session's yields.
use crate::vm::{Env, ThreadKey};
pub const SLOT_COUNT: usize = 233;
pub const TRAP: u16 = 0xfe62;
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TableError {
    Layout,
    WrongThreadOrEnvironment,
    NotTableTrap,
    ReservedSlot,
}
#[derive(Debug)]
pub struct GuestTable {
    guest_env: u64,
    stubs: u64,
    thread: ThreadKey,
    env: Env,
}
impl GuestTable {
    pub fn new(
        guest_env: u64,
        stubs: u64,
        thread: ThreadKey,
        env: Env,
    ) -> Result<Self, TableError> {
        let data = guest_env
            .checked_add(8 + 8 * SLOT_COUNT as u64)
            .ok_or(TableError::Layout)?;
        let code = stubs
            .checked_add(8 * SLOT_COUNT as u64)
            .ok_or(TableError::Layout)?;
        if guest_env == 0
            || stubs == 0
            || guest_env % 8 != 0
            || stubs % 4 != 0
            || !(code <= guest_env || data <= stubs)
        {
            return Err(TableError::Layout);
        }
        Ok(Self {
            guest_env,
            stubs,
            thread,
            env,
        })
    }
    pub(crate) fn pointer(&self, t: ThreadKey, e: Env) -> Result<u64, TableError> {
        if (t, e) == (self.thread, self.env) {
            Ok(self.guest_env)
        } else {
            Err(TableError::WrongThreadOrEnvironment)
        }
    }
    /// Guest JNIEnv* points at a pointer, which itself points at the JNI table.
    pub fn object_and_table(&self) -> Vec<u8> {
        let mut b = Vec::with_capacity(8 + SLOT_COUNT * 8);
        b.extend((self.guest_env + 8).to_le_bytes());
        for i in 0..SLOT_COUNT {
            let ptr = if i < 4 {
                0
            } else {
                self.stubs + (i * 8) as u64
            };
            b.extend(ptr.to_le_bytes());
        }
        b
    }
    pub fn trampolines(&self) -> Vec<u8> {
        Self::stub_image()
    }
    /// All environments may share this immutable RX image. Each table object
    /// still has a unique address/owner and must be checked on every yield.
    pub fn stub_image() -> Vec<u8> {
        let trap = 0xd4000001u32 | (u32::from(TRAP) << 5);
        [trap.to_le_bytes(), 0xd65f03c0u32.to_le_bytes()]
            .concat()
            .repeat(SLOT_COUNT)
    }
    /// The JIT supplies the *post-SVC* PC. A matching immediate anywhere
    /// else is not a host service call, even if the guest copies the SVC opcode.
    pub fn resume_slot(
        &self,
        svc: u16,
        post_pc: u64,
        guest_x0: u64,
        thread: ThreadKey,
        current_env: Env,
    ) -> Result<u16, TableError> {
        if svc != TRAP {
            return Err(TableError::NotTableTrap);
        }
        if guest_x0 != self.guest_env || thread != self.thread || current_env != self.env {
            return Err(TableError::WrongThreadOrEnvironment);
        }
        let rel = post_pc
            .checked_sub(self.stubs + 4)
            .ok_or(TableError::NotTableTrap)?;
        if rel % 8 != 0 || rel / 8 >= SLOT_COUNT as u64 {
            return Err(TableError::NotTableTrap);
        }
        let slot = (rel / 8) as u16;
        if slot < 4 {
            return Err(TableError::ReservedSlot);
        }
        Ok(slot)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::vm::Vm;
    #[test]
    fn dispatch_only_at_exact_stub_pc_for_attached_owner() {
        let mut vm = Vm::new();
        let t = ThreadKey(73);
        let e = vm.attach(t).unwrap();
        let table = GuestTable::new(0x1000, 0x3000, t, e).unwrap();
        let data = table.object_and_table();
        assert_eq!(&data[0..8], &0x1008u64.to_le_bytes());
        assert_eq!(&data[8..40], &[0; 32]);
        let at = 8 + 167 * 8;
        let stub = u64::from_le_bytes(data[at..at + 8].try_into().unwrap());
        assert_eq!(table.resume_slot(TRAP, stub + 4, 0x1000, t, e), Ok(167));
        assert_eq!(
            table.resume_slot(TRAP, 0x9000, 0x1000, t, e),
            Err(TableError::NotTableTrap)
        );
        assert!(table
            .resume_slot(TRAP, stub + 4, 0x1000, ThreadKey(99), e)
            .is_err());
        assert!(table.resume_slot(TRAP, stub + 4, 0, t, e).is_err());
        assert_eq!(
            table.resume_slot(TRAP, 0x3004, 0x1000, t, e),
            Err(TableError::ReservedSlot)
        );
        assert!(GuestTable::new(0x1000, 0x1100, t, e).is_err());
        assert!(GuestTable::new(0x1000, u64::MAX - 3, t, e).is_err());
    }
}
