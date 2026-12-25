//! Test-only loader for an owned ET_DYN, with named RX PLT import cells.
use armr_cpu::owned::{Exit, OwnedCpu, Registers};
use armr_elf::LoadPlan;
use armr_memory::{AddressSpace, Permissions};
use std::{fs, path::Path};
const BASE: u64 = 0x1000_0000;
const CELLS: u64 = 0x2000_0000;
const STOP: u64 = 0x3000_0000;
const STACK: u64 = 0x4000_0000;
fn svc(n: u32) -> u32 {
    0xd4000001 | (n << 5)
}
pub struct Image {
    cpu: OwnedCpu,
    entry: u64,
    names: Vec<&'static str>,
}
impl Image {
    pub fn load(path: &Path, entry_name: &[u8], names: Vec<&'static str>) -> Self {
        let src = fs::read(path).unwrap();
        let plan = LoadPlan::parse(&src, BASE).expect("parse owned ARM64 ELF");
        let d = plan.dynamic().unwrap();
        let entry = d.export(entry_name).expect("entry");
        let linked = d
            .relocate(|name| {
                names
                    .iter()
                    .position(|s| s.as_bytes() == name)
                    .map(|i| CELLS + i as u64 * 8)
            })
            .unwrap();
        let mut mem = linked.address_space(4 * 1024 * 1024, 64).unwrap();
        let cells: Vec<_> = (0..names.len())
            .flat_map(|i| {
                [svc(i as u32 + 1), 0xd65f03c0]
                    .into_iter()
                    .flat_map(u32::to_le_bytes)
            })
            .collect();
        mem.map(CELLS, cells.len(), Permissions::RX, &cells)
            .unwrap();
        mem.map(STOP, 4, Permissions::RX, &svc(0).to_le_bytes())
            .unwrap();
        mem.map(STACK, 65536, Permissions::RW, &[]).unwrap();
        Self {
            cpu: OwnedCpu::new(mem).unwrap(),
            entry,
            names,
        }
    }
    #[allow(dead_code)]
    pub fn procedure_slots(&self) -> Vec<(&'static str, u64)> {
        self.names
            .iter()
            .enumerate()
            .map(|(i, n)| (*n, CELLS + i as u64 * 8))
            .collect()
    }
    pub fn call(
        &mut self,
        args: [u64; 3],
        mut handler: impl FnMut(&str, &Registers, &mut AddressSpace) -> u64,
    ) -> u64 {
        let mut r = Registers::at(self.entry, STACK + 65536);
        r.x[..3].copy_from_slice(&args);
        r.x[30] = STOP;
        for _ in 0..256 {
            match self.cpu.run(&mut r, 4096).unwrap().exit {
                Exit::Budget => continue,
                Exit::Svc(0) => {
                    assert_eq!(r.pc, STOP + 4);
                    return r.x[0];
                }
                Exit::Svc(imm) => {
                    let idx = usize::try_from(imm.checked_sub(1).unwrap()).unwrap();
                    let name = *self.names.get(idx).expect("unregistered guest trap");
                    let at = CELLS + idx as u64 * 8;
                    assert_eq!(r.pc, at + 4);
                    assert_eq!(self.cpu.memory().instruction(at).unwrap(), svc(imm));
                    assert_eq!(self.cpu.memory().instruction(at + 4).unwrap(), 0xd65f03c0);
                    r.x[0] = handler(name, &r, self.cpu.memory_mut());
                }
                x => panic!("unexpected guest exit {x:?}"),
            }
        }
        panic!("owned fixture exhausted its bounded call budget");
    }
}
