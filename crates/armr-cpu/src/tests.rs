use super::*;
#[test]
fn mixed_spill_alignment() {
    let mut args = vec![Arg::Gpr(1); 8];
    args.extend([Arg::F32Bits(0xdeadbeef); 8]);
    args.extend([Arg::Gpr(3), Arg::V128([4, 5]), Arg::F32Bits(0xffc01234)]);
    let f = marshal(&args, 48).unwrap();
    assert_eq!(f.x, [1; 8]);
    assert_eq!(f.v, [[0xdeadbeef, 0]; 8]);
    assert_eq!(f.stack.len(), 48);
    let words: Vec<_> = f
        .stack
        .chunks_exact(8)
        .map(|b| u64::from_le_bytes(b.try_into().unwrap()))
        .collect();
    assert_eq!(words, [3, 0, 4, 5, 0xffc01234, 0]);
    assert_eq!(marshal(&args, 47), Err(Error::StackLimit));
}
#[test]
fn limits_and_float_payloads() {
    assert_eq!(marshal(&[], 0).unwrap(), CallFrame::default());
    assert_eq!(
        marshal(&[Arg::F64Bits(u64::MAX)], 0).unwrap().v[0],
        [u64::MAX, 0]
    );
    assert_eq!(
        marshal(&vec![Arg::Gpr(0); MAX_ARGS + 1], usize::MAX),
        Err(Error::Invalid)
    );
}
#[test]
fn v1_layout() {
    assert_eq!(std::mem::size_of::<RawArg>(), 24);
    assert_eq!(std::mem::size_of::<RawResult>(), 280);
    assert_eq!(std::mem::size_of::<Api>(), 24);
    assert_eq!(std::mem::offset_of!(Api, call), 8);
    assert_eq!(std::mem::offset_of!(RawResult, diagnostic), 24);
}

#[test]
fn boundary_propagates_native_failures_and_splits_typed_values() {
    unsafe extern "C" fn call(
        _: *mut c_void,
        pc: u64,
        _: u64,
        raw: *const RawArg,
        n: u32,
        out: *mut RawResult,
    ) -> u32 {
        // SAFETY: the safe wrapper keeps the output and its argument buffer live.
        let out = unsafe { &mut *out };
        if pc == 8 {
            out.diagnostic[..5].copy_from_slice(b"fault");
            return 2;
        }
        if n != 1 {
            return 1;
        }
        // SAFETY: n==1; input pointer is valid for one initialized argument.
        let arg = unsafe { &*raw };
        if arg.kind != 3 || arg.reserved != 0 {
            return 1;
        }
        out.x0 = 42;
        out.v0_lo = arg.lo;
        out.v0_hi = arg.hi;
        0
    }
    unsafe extern "C" fn halt(_: *mut c_void) -> u32 {
        0
    }
    let mut token = 0u8;
    let handle = NonNull::from(&mut token).cast();
    let api = Api {
        version: 1,
        size: 24,
        call: Some(call),
        request_halt: Some(halt),
    };
    // SAFETY: the fixture callbacks take an opaque token, keep no pointers,
    // don't unwind, and both token and table outlive the borrowed CPU.
    let mut cpu = unsafe { BorrowedCpu::from_native(handle, &api) }.unwrap();
    assert_eq!(
        cpu.call(4, 1, &[Arg::V128([6, 7])]),
        Ok(Returned { x0: 42, v0: [6, 7] })
    );
    assert_eq!(cpu.call(8, 1, &[]), Err(Error::Guest("fault".to_owned())));
    assert_eq!(cpu.call(1, 1, &[]), Err(Error::Invalid));
    assert_eq!(cpu.call(4, 0, &[]), Err(Error::Invalid));
}
