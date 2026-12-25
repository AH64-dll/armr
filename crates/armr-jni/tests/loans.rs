use armr_jni::{loans::*, text::JavaString, vm::*};
struct B {
    bytes: Vec<u8>,
    gen: u64,
    flag: u8,
    fail_flag: bool,
}
impl GuestAllocator for B {
    fn writable(&self, a: u64, n: usize) -> bool {
        a == 8 && n == 1
    }
    fn allocate_copy(&mut self, b: &[u8], _: usize) -> Option<Allocation> {
        if !self.bytes.is_empty() {
            return None;
        }
        self.bytes = b.into();
        self.gen += 1;
        Some(Allocation {
            address: 32,
            generation: self.gen,
        })
    }
    fn set_copy_flag(&mut self, a: u64) -> bool {
        if a != 8 || self.fail_flag {
            return false;
        }
        self.flag = 1;
        true
    }
    fn release_exact(&mut self, a: Allocation) -> bool {
        if self.gen != a.generation || a.address != 32 || self.bytes.is_empty() {
            return false;
        }
        self.bytes.clear();
        true
    }
}
#[test]
fn canonical_copies_release_through_alias_after_throw() {
    let mut vm = Vm::new();
    let t = ThreadKey(5);
    let c = (t, vm.attach(t).unwrap());
    let a = vm
        .new_string(c.0, c.1, JavaString::from_units(&[0, 0xd800]).unwrap())
        .unwrap();
    let g = vm.new_global(c.0, c.1, a).unwrap();
    let mut b = B {
        bytes: vec![],
        gen: 0,
        flag: 0,
        fail_flag: false,
    };
    let mut l = Loans::default();
    l.acquire(&vm, c, a, Encoding::Utf16, 8, &mut b).unwrap();
    assert_eq!(b.bytes, [0, 0, 0, 0xd8, 0, 0]);
    assert_eq!(b.flag, 1);
    assert_eq!(
        l.release(&vm, c, g, 32, Encoding::ModifiedUtf8, &mut b),
        Err(LoanError::InvalidLoan)
    );
    assert_eq!(l.outstanding(), 1);
    vm.throw_new(c.0, c.1, "example/Error").unwrap();
    l.release(&vm, c, g, 32, Encoding::Utf16, &mut b).unwrap();
    vm.exception_clear(c.0, c.1).unwrap();
    l.acquire(&vm, c, a, Encoding::ModifiedUtf8, 0, &mut b)
        .unwrap();
    assert_eq!(b.bytes, [0xc0, 0x80, 0xed, 0xa0, 0x80, 0]);
    vm.delete(c.0, c.1, a, RefKind::Local).unwrap();
    l.release(&vm, c, g, 32, Encoding::ModifiedUtf8, &mut b)
        .unwrap();
    assert_eq!(
        l.release(&vm, c, g, 32, Encoding::ModifiedUtf8, &mut b),
        Err(LoanError::InvalidLoan)
    );
}
#[test]
fn stale_address_or_incorrect_object_never_frees_another_allocation() {
    let mut vm = Vm::new();
    let t = ThreadKey(1);
    let c = (t, vm.attach(t).unwrap());
    let a = vm.new_string(t, c.1, JavaString::default()).unwrap();
    let other = vm.new_string(t, c.1, JavaString::default()).unwrap();
    let mut b = B {
        bytes: vec![],
        gen: 0,
        flag: 0,
        fail_flag: true,
    };
    let mut l = Loans::default();
    assert_eq!(
        l.acquire(&vm, c, a, Encoding::Utf16, 100, &mut b),
        Err(LoanError::BadCopyFlag)
    );
    assert_eq!(
        l.acquire(&vm, c, a, Encoding::Utf16, 8, &mut b),
        Err(LoanError::BadCopyFlag)
    );
    assert!(b.bytes.is_empty());
    assert_eq!(l.outstanding(), 0);
    l.acquire(&vm, c, a, Encoding::Utf16, 0, &mut b).unwrap();
    assert_eq!(
        l.release(&vm, c, other, 32, Encoding::Utf16, &mut b),
        Err(LoanError::InvalidLoan)
    );
    b.gen += 1;
    b.bytes = vec![42];
    assert_eq!(
        l.release(&vm, c, a, 32, Encoding::Utf16, &mut b),
        Err(LoanError::InvalidLoan)
    );
    assert_eq!(l.drain(&mut b), 1);
    assert_eq!(b.bytes, [42]);
}
