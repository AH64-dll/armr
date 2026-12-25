//! Real session guard storage and terminal import contract, no guest secrets logged.
use armr_bionic::{
    imports::{Error as ImportError, ImportBuilder},
    DispatchError, Errno, Services,
};
use armr_memory::{AddressSpace, Fault, Permissions};
use armr_platform::{SystemClocks, Wait};
use std::time::Duration;
#[test]
fn guard_data_is_readonly_shared_with_tls_and_bound_to_original_process() {
    let svc = Services::new(SystemClocks);
    let mut m = AddressSpace::new(4096, 16);
    let guard = svc.install_global_stack_guard(0x1000, &mut m).unwrap();
    assert_eq!(guard, 0x1000);
    assert_eq!(m.permissions(guard, 8), Ok(Permissions::R));
    let mut expected = [0; 8];
    m.read(guard, &mut expected).unwrap();
    assert_ne!(expected, [0; 8]);
    assert_eq!(expected[0], 0);
    assert_eq!(m.write(guard, &[0; 8]), Err(Fault::Denied));
    assert_eq!(
        svc.install_global_stack_guard(0x2000, &mut m),
        Err(Errno::BUSY)
    );
    m.map(0x2000, 64, Permissions::RW, &[]).unwrap();
    let tid = svc.attach_serial(0x2000, &mut m).unwrap();
    let mut got = [0; 8];
    m.read(0x2028, &mut got).unwrap();
    assert_eq!(got, expected);
    let mut other = AddressSpace::new(4096, 16);
    other.map(0x1000, 8, Permissions::R, &expected).unwrap();
    other.map(0x2000, 64, Permissions::RW, &[]).unwrap();
    assert_eq!(svc.global_stack_guard_address(&other), Err(Errno::FAULT));
    assert_eq!(svc.attach_serial(0x2000, &mut other), Err(Errno::FAULT));
    assert_eq!(svc.global_stack_guard_address(&m), Ok(guard));
    m.unmap(guard).unwrap();
    m.map(guard, 8, Permissions::R, &expected).unwrap();
    assert_eq!(svc.global_stack_guard_address(&m), Err(Errno::FAULT));
    m.map(0x3000, 64, Permissions::RW, &[]).unwrap();
    assert_eq!(svc.attach_serial(0x3000, &mut m), Err(Errno::FAULT));
    svc.detach_serial(tid, false, &mut m).unwrap();
}
#[test]
fn stack_protector_failure_is_terminal_not_an_errno_return() {
    let svc = Services::new(SystemClocks);
    let mut m = AddressSpace::new(4096, 16);
    m.map(0x2000, 64, Permissions::RW, &[]).unwrap();
    let tid = svc.attach_serial(0x2000, &mut m).unwrap();
    let mut table = ImportBuilder::new(0x3000).unwrap();
    let pc = table.register("__stack_chk_fail").unwrap();
    let imports = table.seal().unwrap();
    imports.map(&mut m).unwrap();
    assert_eq!(
        imports.dispatch(1, pc + 8, [0; 6], tid, &svc, &mut m),
        Err(ImportError::WrongSite)
    );
    assert_eq!(svc.stop.wait(Duration::ZERO).unwrap(), Wait::Elapsed);
    assert_eq!(
        imports.dispatch(1, pc + 4, [0; 6], tid, &svc, &mut m),
        Err(ImportError::Dispatch(DispatchError::StackProtection))
    );
    assert!(matches!(
        svc.stop.wait(Duration::ZERO).unwrap(),
        Wait::Interrupted(_)
    ));
}
