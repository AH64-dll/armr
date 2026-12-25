//! Bounded harness for the original, fixed silent PCM fixture only.
use armr_audio::opensl::{GuestIo, Method, OpenSl, Sl, METHODS};
use armr_cpu::owned::{Exit, OwnedCpu, Registers};
use armr_elf::LoadPlan;
use armr_memory::{AddressSpace, Permissions};
use std::{io::Read, time::Duration};
const BASE: u64 = 0x1000_0000;
const CELLS: u64 = 0x2000_0000;
const STOP: u64 = 0x3000_0000;
const STACK: u64 = 0x4000_0000;
const PIN: u64 = 0x5000_0000;
fn svc(n: u32) -> u32 {
    0xd4000001 | (n << 5)
}
struct Io<'a> {
    m: &'a mut AddressSpace,
    next: &'a mut u64,
}
impl GuestIo for Io<'_> {
    fn read(&self, a: u64, out: &mut [u8]) -> bool {
        self.m.read(a, out).is_ok()
    }
    fn readable(&self, a: u64, n: usize) -> bool {
        self.m.check_read(a, n).is_ok()
    }
    fn write(&mut self, a: u64, bs: &[u8]) -> bool {
        self.m.write(a, bs).is_ok()
    }
    fn pin(&mut self, words: &[u64]) -> Option<u64> {
        if words.len() > 16 || *self.next >= PIN + 0x10000 {
            return None;
        }
        let mut data = [0u8; 128];
        for (i, w) in words.iter().enumerate() {
            data[i * 8..i * 8 + 8].copy_from_slice(&w.to_le_bytes());
        }
        let start = *self.next;
        self.m.map(start, 128, Permissions::R, &data).ok()?;
        *self.next += 128;
        Some(start)
    }
    fn code_id(&self, pc: u64) -> Option<u64> {
        self.m.instruction(pc).ok()?;
        self.m.allocation_id(pc, 4).ok()
    }
}
struct Host {
    cpu: OwnedCpu,
    sl: OpenSl,
    next: u64,
}
impl Host {
    fn call(&mut self, pc: u64, args: &[u64]) -> u64 {
        assert!((BASE..CELLS).contains(&pc));
        self.cpu.memory().instruction(pc).unwrap();
        let mut r = Registers::at(pc, STACK + 65536);
        r.x[..args.len()].copy_from_slice(args);
        r.x[30] = STOP;
        for _ in 0..512 {
            match self.cpu.run(&mut r, 8192).unwrap().exit {
                Exit::Svc(0) => {
                    assert_eq!(r.pc, STOP + 4);
                    assert_eq!(r.sp, STACK + 65536);
                    return r.x[0];
                }
                Exit::Svc(n) if (1..=15).contains(&n) => {
                    let i = n as usize - 1;
                    let at = CELLS + 8 * i as u64;
                    assert_eq!(r.pc, at + 4);
                    assert_eq!(self.cpu.memory().instruction(at).unwrap(), svc(n));
                    let mut io = Io {
                        m: self.cpu.memory_mut(),
                        next: &mut self.next,
                    };
                    if i == 0 {
                        r.x[0] =
                            self.sl.create_engine(r.x[..6].try_into().unwrap(), &mut io) as u64;
                    } else {
                        let method = METHODS[i - 1];
                        let status = self
                            .sl
                            .method(method, r.x[..8].try_into().unwrap(), &mut io);
                        if method == Method::Destroy {
                            assert_eq!(status, Sl::Success);
                        } else {
                            r.x[0] = status as u64;
                        }
                    }
                }
                Exit::Budget => continue,
                other => panic!("unexpected guest exit {other:?} pc={:x}", r.pc),
            }
        }
        panic!("fixture exhausted bounded guest budget")
    }
}
fn traps(m: &mut AddressSpace) {
    let mut data = vec![];
    for n in 1..=15 {
        data.extend_from_slice(&svc(n).to_le_bytes());
        data.extend_from_slice(&0xd65f03c0u32.to_le_bytes());
    }
    m.map(CELLS, data.len(), Permissions::RX, &data).unwrap();
}
fn main() {
    let f = std::fs::File::open(std::env::args_os().nth(1).unwrap()).unwrap();
    let mut b = Vec::new();
    f.take(1_048_577).read_to_end(&mut b).unwrap();
    assert!(b.len() <= 1_048_576);
    let plan = LoadPlan::parse(&b, BASE).unwrap();
    let dyns = plan.dynamic().unwrap();
    assert!(dyns.needed().is_empty());
    let begin = dyns.export(b"armr_audio_begin").unwrap();
    let finish = dyns.export(b"armr_audio_finish").unwrap();
    let mut pre = AddressSpace::new(1 << 20, 128);
    traps(&mut pre);
    let mut next = PIN;
    let sl = OpenSl::new(
        &mut Io {
            m: &mut pre,
            next: &mut next,
        },
        std::array::from_fn(|i| CELLS + 8 * (i as u64 + 1)),
    )
    .unwrap();
    let linked = dyns
        .relocate(|sym| {
            if sym == b"slCreateEngine" {
                Some(CELLS)
            } else {
                sl.data_export(std::str::from_utf8(sym).ok()?)
            }
        })
        .unwrap();
    assert!(linked.initializers().is_empty());
    let mut mem = linked.address_space(4 << 20, 256).unwrap();
    traps(&mut mem);
    for p in (PIN..next).step_by(128) {
        let mut tmp = [0; 128];
        pre.read(p, &mut tmp).unwrap();
        mem.map(p, 128, Permissions::R, &tmp).unwrap();
    }
    mem.map(STOP, 4, Permissions::RX, &svc(0).to_le_bytes())
        .unwrap();
    mem.map(STACK, 65536, Permissions::RW, &[]).unwrap();
    let mut host = Host {
        cpu: OwnedCpu::new(mem).unwrap(),
        sl,
        next,
    };
    let player = host.call(begin, &[]);
    assert_ne!(player, 0, "guest OpenSL setup failed");
    let cb = host
        .sl
        .take_callback(
            player,
            Duration::from_secs(3),
            &Io {
                m: host.cpu.memory_mut(),
                next: &mut host.next,
            },
        )
        .unwrap()
        .unwrap();
    assert!(cb.valid_code(&Io {
        m: host.cpu.memory_mut(),
        next: &mut host.next
    }));
    host.call(cb.pc, &cb.args);
    host.sl.acknowledge(cb).unwrap();
    assert_eq!(host.call(finish, &[]), 1);
    host.sl.shutdown();
    println!("ARMR_OPENSL_GUEST PASS real AArch64 OpenSL engine/mix/player, actual public-header vtables, 80 silent frames @8kHz, one guest completion callback + position 10ms, stop/reset/destroy and stale queue rejection. Timed discard only; no audible host device.");
}
