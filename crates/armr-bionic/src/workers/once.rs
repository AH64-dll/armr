//! Native stack-preserving pthread_once. A yielded guest initializer executes
//! on the actual owning processor and current guarded stack; clearing or
//! restaging the caller's live frame would be incorrect.
use super::{
    Action, ClockSource, Errno, Error, Exit, Fault, GuestStack, ImportError, Processor, Registers,
    ThreadRuntime,
};
use std::sync::Arc;

impl<C: ClockSource + Send + Sync + 'static> ThreadRuntime<C> {
    /// Call this variant from the native owner at an exact SVC boundary.
    /// It supports nested guest callbacks using the paused frame; no host
    /// memory pointer or foreign evaluator is called. Caller applies returned
    /// x0, or handles an explicit thread-exit action.
    pub fn dispatch_frame(
        self: &Arc<Self>,
        tid: u32,
        imm: u32,
        cpu: &mut Processor,
        paused: &Registers,
        stack: &GuestStack,
    ) -> Result<Action, Error> {
        self.dispatch_depth(tid, imm, cpu, paused, stack, 0)
    }
    fn dispatch_depth(
        self: &Arc<Self>,
        tid: u32,
        imm: u32,
        cpu: &mut Processor,
        paused: &Registers,
        stack: &GuestStack,
        depth: usize,
    ) -> Result<Action, Error> {
        let _active = self.begin_dispatch()?;
        let name = self
            .machine
            .inspect(|m| self.imports.name(imm, paused.pc, m))
            .map_err(Error::Cpu)?
            .map_err(Error::Import)?;
        if name != "pthread_once" {
            return self.dispatch(tid, imm, paused.pc, paused.x[..6].try_into().unwrap());
        }
        if depth >= 32 {
            return Err(Error::Nesting);
        }
        let address = paused.x[0];
        let callback = paused.x[1];
        let lease = self
            .services
            .threads
            .lock()
            .map_err(|_| Error::Cleanup)?
            .begin_call(tid)
            .map_err(|e| Error::Import(ImportError::Dispatch(e)))?;
        // Runtime owns the calling logical worker through nested callbacks.
        // Release only the per-import lease so callback imports can reenter.
        self.services
            .threads
            .lock()
            .map_err(|_| Error::Cleanup)?
            .end_call(tid);
        let valid = self
            .machine
            .inspect(|m| {
                m.allocation_id(lease.0, 64) == Ok(lease.1)
                    && m.check_write(lease.0, 64).is_ok()
                    && paused.thread_pointer == lease.0
                    && stack.validate_sp(m, paused.sp).is_ok()
                    && self.code.accepts(m, callback)
            })
            .map_err(Error::Cpu)?;
        if !valid {
            return Err(Error::InvalidStart);
        }
        if address == 0 || address % 4 != 0 {
            return Ok(Action::Return(Errno::INVAL.0 as u64));
        }
        let mut s = self.state.lock().map_err(|_| Error::Cleanup)?;
        let key = self
            .machine
            .inspect(|m| m.allocation_id(address, 4))
            .map_err(Error::Cpu)?
            .map_err(|_| Error::Memory)?;
        let key = (address, key);
        loop {
            if s.stopped {
                return Err(Error::Cancelled);
            }
            let marker = self
                .machine
                .inspect(|m| {
                    if m.allocation_id(address, 4) != Ok(key.1) {
                        return Err(Fault::Unmapped);
                    }
                    let mut b = [0; 4];
                    m.read(address, &mut b)?;
                    m.check_write(address, 4)?;
                    Ok(u32::from_le_bytes(b))
                })
                .map_err(Error::Cpu)?
                .map_err(|_| Error::Memory)?;
            if let Some(owner) = s.once_running.get(&key) {
                if *owner == tid {
                    return Ok(Action::Return(35));
                }
                s = self.changed.wait(s).map_err(|_| Error::Cleanup)?;
                continue;
            }
            match marker {
                2 => return Ok(Action::Return(0)),
                0 => break,
                _ => return Ok(Action::Return(22)),
            }
        }
        if s.once_running.len() >= 4096 {
            return Ok(Action::Return(11));
        }
        self.machine
            .edit(|m| {
                if m.allocation_id(address, 4) != Ok(key.1) {
                    return Err(Fault::Unmapped);
                }
                m.write(address, &1u32.to_le_bytes())
            })
            .map_err(Error::Cpu)?
            .map_err(|_| Error::Memory)?;
        s.once_running.insert(key, tid);
        drop(s);
        let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            self.nested_initializer(tid, cpu, paused, stack, callback, depth + 1)
        }))
        .unwrap_or(Err(Error::WorkerPanic));
        let done = matches!(result, Ok(Action::Return(_)));
        let mut s = self.state.lock().map_err(|_| Error::Cleanup)?;
        let write = self.machine.edit(|m| {
            if m.allocation_id(address, 4) != Ok(key.1) {
                return Err(Fault::Unmapped);
            }
            m.write(address, &if done { 2u32 } else { 0u32 }.to_le_bytes())
        });
        s.once_running.remove(&key);
        self.changed.notify_all();
        drop(s);
        write.map_err(Error::Cpu)?.map_err(|_| Error::Memory)?;
        match result {
            Ok(Action::Return(_)) => Ok(Action::Return(0)),
            other => other,
        }
    }
    fn nested_initializer(
        self: &Arc<Self>,
        tid: u32,
        cpu: &mut Processor,
        paused: &Registers,
        stack: &GuestStack,
        callback: u64,
        depth: usize,
    ) -> Result<Action, Error> {
        if !self
            .machine
            .inspect(|m| stack.validate_sp(m, paused.sp).is_ok() && self.code.accepts(m, callback))
            .map_err(Error::Cpu)?
        {
            return Err(Error::InvalidStart);
        }
        let mut r = paused.clone();
        r.pc = callback;
        r.x[..8].fill(0);
        r.v[..8].fill([0, 0]);
        r.x[30] = self.config.return_gate;
        // Preserve the suspended caller frame and stack above its current SP.
        // Real guest callback can grow naturally into validated stack below SP.
        for _ in 0..self.config.max_slices {
            if self.state.lock().map_err(|_| Error::Cleanup)?.stopped {
                return Err(Error::Cancelled);
            }
            match cpu
                .run(&mut r, self.config.slice_ticks)
                .map_err(Error::Cpu)?
                .exit
            {
                Exit::Budget => continue,
                Exit::Svc(0) => {
                    let good = r.pc == self.config.return_gate + 4
                        && r.sp == paused.sp
                        && self
                            .machine
                            .inspect(|m| {
                                stack.validate_sp(m, r.sp).is_ok()
                                    && self.return_key.matches(m, self.config.return_gate, 4)
                                    && m.instruction(self.config.return_gate) == Ok(0xd4000001)
                            })
                            .map_err(Error::Cpu)?;
                    return if good {
                        Ok(Action::Return(0))
                    } else {
                        Err(Error::UnexpectedExit)
                    };
                }
                Exit::Svc(imm) => match self.dispatch_depth(tid, imm, cpu, &r, stack, depth)? {
                    Action::Return(x) => r.x[0] = x,
                    Action::Exit(x) => return Ok(Action::Exit(x)),
                },
                Exit::Cancelled => return Err(Error::Cancelled),
                _ => return Err(Error::GuestFault),
            }
        }
        Err(Error::Timeout)
    }
}
