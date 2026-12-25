//! Actual native caller with two imports of the same name but distinct versions.
use armr_cpu::owned::{Exit, OwnedCpu};
use armr_elf::{
    modules::{
        runtime::{Open, Registry},
        PreparedModules,
    },
    LoadPlan,
};
use armr_memory::{stack::GuestStack, AddressSpace, Permissions};
use std::{
    collections::{BTreeMap, BTreeSet},
    ffi::OsStr,
    fs::File,
    io::Read,
};
fn err(e: impl std::fmt::Debug) -> String {
    format!("{e:?}")
}
fn read(p: &OsStr) -> Result<Vec<u8>, String> {
    let mut b = Vec::new();
    File::open(p)
        .map_err(err)?
        .take((1 << 20) + 1)
        .read_to_end(&mut b)
        .map_err(err)?;
    if b.len() > 1 << 20 {
        return Err("oversize fixture".into());
    }
    Ok(b)
}
fn main() -> Result<(), String> {
    let args = std::env::args_os().skip(1).collect::<Vec<_>>();
    if args.len() != 3 {
        return Err("fixture_versioned <owned versioned root> <provider> <wrong-provider>".into());
    }
    let root = read(&args[0])?;
    let provider = read(&args[1])?;
    let wrong = read(&args[2])?;
    let cat = BTreeMap::from([
        ("root.so", root.as_slice()),
        ("provider.so", provider.as_slice()),
    ]);
    let planned =
        PreparedModules::prepare("root.so", &cat, 0x10000000, &BTreeSet::new()).map_err(err)?;
    let mods = planned.link(|_| None).map_err(err)?;
    let p = &mods.modules()[0].metadata;
    let (v1, v2) = (
        p.versioned_export(b"contract_value", b"ARMR_1"),
        p.versioned_export(b"contract_value", b"ARMR_2"),
    );
    if v1.is_none() || v2.is_none() || v1 == v2 || p.export(b"contract_value") != v2 {
        return Err("default/hidden version disagreement".into());
    }
    let image = mods
        .catalog_image(b"version_fixture", 2 << 20, 64)
        .map_err(err)?;
    execute(image.memory, image.entry)?;
    let mut mem = AddressSpace::new(2 << 20, 64);
    let mut registry = Registry::new(0x10000000).map_err(err)?;
    for name in ["provider.so", "root.so"] {
        let Open::Staged(t) = registry
            .stage(name, &cat, &BTreeSet::new(), |_| None, &mut mem)
            .map_err(err)?
        else {
            return Err("unexpected initialized module".into());
        };
        registry.commit(t, &mem).map_err(err)?;
    }
    let dynamic_entry = registry
        .export("root.so", b"version_fixture")
        .ok_or("missing dynamic entry")?;
    execute(mem, dynamic_entry)?;
    let bad = BTreeMap::from([
        ("root.so", root.as_slice()),
        ("provider.so", wrong.as_slice()),
    ]);
    let plan =
        PreparedModules::prepare("root.so", &bad, 0x10000000, &BTreeSet::new()).map_err(err)?;
    if plan.link(|_| Some(0x7770)).is_ok() {
        return Err("version mismatch bound by name".into());
    }
    let naked = LoadPlan::parse(&root, 0x10000000).map_err(err)?;
    let d = naked.dynamic().map_err(err)?;
    if d.relocate(|_| Some(0x7770)).is_ok() {
        return Err("unversioned callback accepted named import".into());
    }
    for (image, tag, offset, value) in [
        (&root, 0x6ffffffe, 8u64, 0u32),
        (&root, 0x6ffffffe, 16, 0),
        (&root, 0x6ffffff0, 2, 0x8003),
        (&provider, 0x6ffffffc, 8, 0),
        (&provider, 0x6ffffffc, 16, 4),
    ] {
        let mut bad = image.clone();
        let at = version_offset(image, tag, offset)?;
        bad.get_mut(at..at + 4)
            .ok_or("short malformation")?
            .copy_from_slice(&value.to_le_bytes());
        if LoadPlan::parse(&bad, 0x10000000)
            .and_then(|p| p.dynamic().map(|_| ()))
            .is_ok()
        {
            return Err(format!(
                "accepted malformed version control {tag:x}+{offset}"
            ));
        }
    }
    println!("ARMR_OWNED_VERSION static_result=1131 dynamic_result=1131 two_versions=true default_v2=true mismatch_refused=true malformed_refused=5 synthetic=true");
    Ok(())
}

fn execute(mut memory: AddressSpace, entry: u64) -> Result<(), String> {
    let gate = 0x7ff00000;
    memory
        .map(gate, 4, Permissions::RX, &0xd40000e1u32.to_le_bytes())
        .map_err(err)?;
    let stack = GuestStack::map(&mut memory, 0x7fe00000, 32768).map_err(err)?;
    let mut cpu = OwnedCpu::new(memory).map_err(err)?;
    let mut regs = cpu.prepare_call(entry, gate, &stack, &[], 0).map_err(err)?;
    if cpu.run(&mut regs, 4096).map_err(err)?.exit != Exit::Svc(7)
        || regs.pc != gate + 4
        || regs.sp != stack.top()
        || regs.x[0] != 1131
    {
        return Err(format!("unexpected guest value {}", regs.x[0]));
    }
    Ok(())
}
fn version_offset(image: &[u8], tag: u64, offset: u64) -> Result<usize, String> {
    let p = LoadPlan::parse(image, 0x10000000).map_err(err)?;
    let (va, n) = p.dynamic_range();
    let mut data = vec![0; usize::try_from(n).map_err(err)?];
    p.read(p.load_bias() + va, &mut data, armr_elf::READ)
        .map_err(err)?;
    let raw64 = |b: &[u8]| u64::from_le_bytes(b.try_into().unwrap());
    let v = data
        .chunks_exact(16)
        .find(|r| raw64(&r[..8]) == tag)
        .map(|r| raw64(&r[8..]))
        .ok_or("missing fixture version tag")?;
    let v = v.checked_add(offset).ok_or("version address overflow")?;
    p.segments()
        .iter()
        .find_map(|s| {
            v.checked_sub(s.virtual_address)
                .filter(|&d| d.checked_add(4).is_some_and(|end| end <= s.file_size))
                .map(|d| s.file_offset + d)
        })
        .and_then(|v| usize::try_from(v).ok())
        .ok_or("not file backed".into())
}
