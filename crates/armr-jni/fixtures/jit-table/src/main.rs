//! Original synthetic AArch64 ET_DYN. The guest performs indirect JNI calls;
//! no commercial app, driver, Java backend or external services are involved.
use armr_cpu::owned::{Exit, OwnedCpu, Registers};
use armr_elf::LoadPlan;
use armr_jni::{
    abi::ReadGuest,
    dispatch::{call, WriteGuest},
    invocation::{Invocation, JVM_TRAP},
    table::{GuestTable, TRAP},
    vm::{ThreadKey, Vm, JNI_VERSION},
};
use armr_memory::{AddressSpace, Permissions};
const BASE: u64 = 0x1000_0000;
const ENV: u64 = 0x3000_0000;
const STUBS: u64 = 0x3000_1000;
const TEXT: u64 = 0x380;
const ENTRY: u64 = 0x400;
const ON_LOAD: u64 = 0x600;
const JVM: u64 = 0x3000_2000;
const JVM_CODE: u64 = 0x3000_3000;
const RETURN: u64 = 0x3000_4000;
struct GuestMut<'a>(&'a mut AddressSpace);
impl ReadGuest for GuestMut<'_> {
    fn read(&self, a: u64, b: &mut [u8]) -> bool {
        self.0.read(a, b).is_ok()
    }
}
impl WriteGuest for GuestMut<'_> {
    fn write(&mut self, a: u64, b: &[u8]) -> bool {
        self.0.write(a, b).is_ok()
    }
}
struct Guest<'a>(&'a AddressSpace);
impl ReadGuest for Guest<'_> {
    fn read(&self, a: u64, b: &mut [u8]) -> bool {
        self.0.read(a, b).is_ok()
    }
}
fn elf() -> Vec<u8> {
    let mut b = vec![0u8; 0x800];
    let u16at = |b: &mut [u8], o: usize, v: u16| b[o..o + 2].copy_from_slice(&v.to_le_bytes());
    let u32at = |b: &mut [u8], o: usize, v: u32| b[o..o + 4].copy_from_slice(&v.to_le_bytes());
    let u64at = |b: &mut [u8], o: usize, v: u64| b[o..o + 8].copy_from_slice(&v.to_le_bytes());
    b[..7].copy_from_slice(b"\x7fELF\x02\x01\x01");
    u16at(&mut b, 16, 3);
    u16at(&mut b, 18, 183);
    u32at(&mut b, 20, 1);
    u64at(&mut b, 24, ENTRY);
    u64at(&mut b, 32, 64);
    u16at(&mut b, 52, 64);
    u16at(&mut b, 54, 56);
    u16at(&mut b, 56, 2);
    let tags = [
        (5, 0x300),
        (10, 12),
        (6, 0x320),
        (11, 24),
        (4, 0x350),
        (0, 0),
    ];
    for (i, (tag, flags, off, length, align)) in [
        (1, 5, 0, 0x800, 4096),
        (2, 4, 0x200, tags.len() as u64 * 16, 8),
    ]
    .into_iter()
    .enumerate()
    {
        let p = 64 + 56 * i;
        u32at(&mut b, p, tag);
        u32at(&mut b, p + 4, flags);
        u64at(&mut b, p + 8, off);
        u64at(&mut b, p + 16, off);
        u64at(&mut b, p + 32, length);
        u64at(&mut b, p + 40, length);
        u64at(&mut b, p + 48, align);
    }
    for (i, (k, v)) in tags.into_iter().enumerate() {
        u64at(&mut b, 0x200 + i * 16, k);
        u64at(&mut b, 0x208 + i * 16, v);
    }
    u32at(&mut b, 0x350, 1);
    u32at(&mut b, 0x354, 2);
    b[0x300..0x30c].copy_from_slice(b"\0JNI_OnLoad\0");
    u32at(&mut b, 0x338, 1);
    b[0x33c] = 0x12;
    u16at(&mut b, 0x33e, 1);
    u64at(&mut b, 0x340, ON_LOAD);
    u64at(&mut b, 0x348, 14 * 4);
    u32at(&mut b, 0x358, 1);
    // jint JNI_OnLoad(JavaVM *vm, void *reserved): save FP/LR, ask the VM
    // for JNIEnv*, then call env->GetVersion. Preserve error code on failure.
    for (i, word) in [
        0xa9be7bfd, // stp x29,x30,[sp,#-32]!
        0x910043e1, // add x1,sp,#16 (output pointer)
        0x528000c2, // movz w2,#6
        0x72a00022, // movk w2,#1,lsl #16 (JNI 1.6)
        0xf9400008, // ldr x8,[x0]
        0xf9401908, // ldr x8,[x8,#48] (GetEnv)
        0xd63f0100, // blr x8
        0x350000a0, // cbnz w0, .return
        0xf9400be0, // ldr x0,[sp,#16]
        0xf9400008, // ldr x8,[x0]
        0xf9401108, // ldr x8,[x8,#32] (GetVersion)
        0xd63f0100, // blr x8
        0xa8c27bfd, // .return: ldp x29,x30,[sp],#32
        0xd65f03c0, // ret
    ]
    .into_iter()
    .enumerate()
    {
        u32at(&mut b, ON_LOAD as usize + 4 * i, word);
    }
    let input = [b'A', 0xc0, 0x80, 0xed, 0xa0, 0xbd, 0xed, 0xb9, 0x82, 0];
    b[TEXT as usize..TEXT as usize + input.len()].copy_from_slice(&input);
    // Original assembly: x19=env; x1 initially points to the guest MUTF-8.
    // Each call does LDR x8,[x0]; LDR x8,[x8,#slot*8]; BLR x8.
    let mov = |dst: u32, src: u32| 0xaa0003e0 | (src << 16) | dst;
    let mut op = vec![mov(19, 0)];
    let invoke = |op: &mut Vec<u32>, slot: u32| {
        op.extend([
            mov(0, 19),
            0xf9400008,
            0xf9400108 | (slot << 10),
            0xd63f0100,
        ]);
    };
    invoke(&mut op, 167);
    op.push(mov(20, 0)); // NewStringUTF -> reference
    op.push(mov(1, 20));
    invoke(&mut op, 164);
    op.push(mov(21, 0)); // UTF16 units
    op.push(mov(1, 20));
    invoke(&mut op, 168);
    op.push(mov(22, 0)); // modified bytes
    op.push(mov(1, 20));
    invoke(&mut op, 23); // DeleteLocalRef
    op.push(0xd4000001 | (0x42 << 5));
    for (i, v) in op.into_iter().enumerate() {
        u32at(&mut b, ENTRY as usize + 4 * i, v);
    }
    b
}

fn main() {
    let bytes = elf();
    let plan = LoadPlan::parse(&bytes, BASE).expect("ELF");
    let dynamic = plan.dynamic().unwrap();
    let onload = dynamic
        .export(b"JNI_OnLoad")
        .expect("regular ELF dynamic symbol export");
    let linked = dynamic.relocate(|_| None).unwrap();
    assert!(linked.initializers().is_empty());
    let mut memory = linked.address_space(1024 * 1024, 16).unwrap();
    let mut vm = Vm::new();
    let t = ThreadKey(1);
    let env = vm.attach(t).unwrap();
    let table = GuestTable::new(ENV, STUBS, t, env).unwrap();
    let data = table.object_and_table();
    let code = table.trampolines();
    memory.map(ENV, data.len(), Permissions::R, &data).unwrap();
    memory
        .map(STUBS, code.len(), Permissions::RX, &code)
        .unwrap();
    // The guest cannot write HLE destinations or execute the table itself.
    assert!(memory.write(ENV, &[0]).is_err());
    assert!(memory.write(STUBS, &[0]).is_err());
    assert!(memory.instruction(ENV).is_err());
    memory.map(0x4000_0000, 4096, Permissions::RW, &[]).unwrap();
    let invocation = Invocation::new(JVM, JVM_CODE).unwrap();
    let data = invocation.data();
    let code = invocation.stubs();
    memory.map(JVM, data.len(), Permissions::R, &data).unwrap();
    memory
        .map(JVM_CODE, code.len(), Permissions::RX, &code)
        .unwrap();
    memory
        .map(
            RETURN,
            4,
            Permissions::RX,
            &(0xd4000001u32 | (0x77 << 5)).to_le_bytes(),
        )
        .unwrap();
    let mut cpu = OwnedCpu::new(memory).unwrap();
    let mut r = Registers::at(plan.entry().unwrap(), 0x4000_1000);
    r.x[0] = ENV;
    r.x[1] = BASE + TEXT;
    let mut slots = vec![];
    let mut finished = false;
    for _ in 0..5 {
        let result = cpu.run(&mut r, 512).unwrap();
        match result.exit {
            Exit::Svc(0x42) => {
                finished = true;
                break;
            }
            Exit::Svc(n) if n == u32::from(TRAP) => {
                let slot = table
                    .resume_slot(TRAP, r.pc, r.x[0], t, vm.get_env(t, JNI_VERSION).unwrap())
                    .unwrap();
                r.x[0] = call(
                    &mut vm,
                    t,
                    env,
                    slot,
                    [r.x[1], r.x[2], r.x[3]],
                    &Guest(cpu.memory()),
                )
                .unwrap();
                slots.push(slot); // the guest's RET then executes on the next slice
            }
            other => panic!("unexpected guest exit {other:?}"),
        }
    }
    assert!(finished);
    assert_eq!(slots, [167, 164, 168, 23]);
    assert_ne!(r.x[20], 0);
    assert_eq!((r.x[21], r.x[22], vm.reference_count()), (4, 9, 0));
    for attached in [true, false] {
        if !attached {
            vm.detach(t, env).unwrap();
        }
        let mut r = Registers::at(onload, 0x4000_1000);
        r.x[0] = JVM;
        r.x[1] = 0;
        r.x[30] = RETURN;
        let mut calls = Vec::new();
        let mut returned = false;
        for _ in 0..3 {
            let run = cpu.run(&mut r, 512).unwrap();
            match run.exit {
                Exit::Svc(n) if n == u32::from(JVM_TRAP) => {
                    let slot = invocation.slot(JVM_TRAP, r.pc, r.x[0]).unwrap();
                    calls.push((true, slot));
                    r.x[0] = invocation
                        .call(
                            &vm,
                            t,
                            attached.then_some(&table),
                            slot,
                            [r.x[1], r.x[2]],
                            &mut GuestMut(cpu.memory_mut()),
                        )
                        .unwrap();
                }
                Exit::Svc(n) if n == u32::from(TRAP) => {
                    let slot = table
                        .resume_slot(TRAP, r.pc, r.x[0], t, vm.get_env(t, JNI_VERSION).unwrap())
                        .unwrap();
                    calls.push((false, slot));
                    r.x[0] = call(
                        &mut vm,
                        t,
                        env,
                        slot,
                        [r.x[1], r.x[2], r.x[3]],
                        &Guest(cpu.memory()),
                    )
                    .unwrap();
                }
                Exit::Svc(0x77) if r.pc == RETURN + 4 => {
                    returned = true;
                    break;
                }
                other => panic!("unexpected JNI_OnLoad exit {other:?}"),
            }
        }
        assert!(returned);
        assert_eq!(r.sp, 0x4000_1000);
        let mut output = [0; 8];
        cpu.memory().read(0x4000_0ff0, &mut output).unwrap();
        if attached {
            assert_eq!(r.x[0], u64::from(JNI_VERSION));
            assert_eq!(u64::from_le_bytes(output), ENV);
            assert_eq!(calls, [(true, 6), (false, 4)]);
        } else {
            assert_eq!(r.x[0], u64::from((-2i32) as u32));
            assert_eq!(output, [0; 8]);
            assert_eq!(calls, [(true, 6)]);
        }
    }
    println!("ARMR_NATIVE_JNI_ONLOAD PASS exported=true attached=0x00010006 detached=-2 stack_restored=true");
    println!("ARMR_NATIVE_JNI_TABLE PASS slots=167,164,168,23 utf16=4 mutf8=9 references_after=0");
}
