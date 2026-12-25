//! Genuine initial-exec ARM64 TLS across two separate owner OS threads.
use armr_cpu::{
    owned::{shared::Machine, Exit},
    Arg,
};
use armr_elf::{modules::PreparedModules, LoadPlan, READ};
use armr_memory::{stack::GuestStack, Permissions};
use std::{
    collections::{BTreeMap, BTreeSet},
    ffi::OsStr,
    fs::File,
    io::Read,
};
const GATE: u64 = 0x6e000000;
const TP: [u64; 2] = [0x6d000000, 0x6c000000];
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
        return Err("fixture exceeds cap".into());
    }
    Ok(b)
}
fn main() -> Result<(), String> {
    let args = std::env::args_os().skip(1).collect::<Vec<_>>();
    if args.len() != 2 {
        return Err("fixture_tls <owned root.so> <provider.so>".into());
    }
    let root = read(&args[0])?;
    let provider = read(&args[1])?;
    // Refuse impossible PT_TLS layouts and out-of-block relocation targets.
    for (field, value) in [(48, 24), (40, u64::MAX), (32, u64::MAX)] {
        let mut malformed = provider.clone();
        let at = malformed_phdr_offset(&provider, 7)?
            .checked_add(field)
            .ok_or("fixture offset")?;
        malformed[at..at + 8].copy_from_slice(&value.to_le_bytes());
        if LoadPlan::parse(&malformed, 0x10000000).is_ok() {
            return Err("accepted invalid PT_TLS metadata".into());
        }
    }
    let mut bad = root.clone();
    let rela = dynamic_file_offset(&root, 7)?;
    let at = bad[rela..]
        .chunks_exact(24)
        .take(128)
        .position(|r| u32::from_le_bytes(r[8..12].try_into().unwrap()) == 1030)
        .ok_or("missing real IE relocation")?;
    let addend = rela + 24 * at + 16;
    bad[addend..addend + 8].copy_from_slice(&i64::MAX.to_le_bytes());
    let malformed = BTreeMap::from([
        ("root.so", bad.as_slice()),
        ("provider.so", provider.as_slice()),
    ]);
    let mal = PreparedModules::prepare("root.so", &malformed, 0x10000000, &BTreeSet::new())
        .map_err(err)?;
    if mal.link_static_tls(|_| None).is_ok() {
        return Err("accepted out-of-block TP offset".into());
    }
    let cat = BTreeMap::from([
        ("root.so", root.as_slice()),
        ("provider.so", provider.as_slice()),
    ]);
    let p = PreparedModules::prepare("root.so", &cat, 0x10000000, &BTreeSet::new()).map_err(err)?;
    if p.link(|_| None).is_ok() {
        return Err("TLS graph admitted without layout".into());
    }
    let (mods, tls) = p.link_static_tls(|_| None).map_err(err)?;
    let mut image = mods
        .catalog_image(b"fixture_tls", 2 << 20, 64)
        .map_err(err)?;
    if tls.module_offset("root.so").is_none_or(|o| o % 64 != 0) || tls.bytes()[..64] != [0; 64] {
        return Err("TLS overlapped prefix or lost alignment".into());
    }
    if tls.map(&mut image.memory, TP[0] + 1).is_ok() {
        return Err("unaligned TLS mapping".into());
    }
    for (i, tp) in TP.into_iter().enumerate() {
        tls.map(&mut image.memory, tp).map_err(err)?;
        image
            .memory
            .write(tp + 40, &(0x1234u64 + i as u64).to_le_bytes())
            .map_err(err)?;
    }
    if tls.map(&mut image.memory, TP[0]).is_ok() {
        return Err("TLS mapping alias".into());
    }
    image
        .memory
        .map(GATE, 4, Permissions::RX, &0xd40000e1u32.to_le_bytes())
        .map_err(err)?;
    let stacks = [
        GuestStack::map(&mut image.memory, 0x6f000000, 32768).map_err(err)?,
        GuestStack::map(&mut image.memory, 0x6f100000, 32768).map_err(err)?,
    ];
    let machine = Machine::new(image.memory, 2).map_err(err)?;
    let entry = image.entry;
    let mut workers = vec![];
    for (i, stack) in stacks.into_iter().enumerate() {
        let m = machine.clone();
        workers.push(std::thread::spawn(move || -> Result<[u64; 2], String> {
            let mut cpu = m.attach().map_err(err)?;
            let mut seen = [0; 2];
            let delta = if i == 0 { 3 } else { 5 };
            for out in &mut seen {
                let mut r = cpu
                    .prepare_call(entry, GATE, &stack, &[Arg::Gpr(delta)], TP[i])
                    .map_err(err)?;
                if cpu.run(&mut r, 4096).map_err(err)?.exit != Exit::Svc(7)
                    || r.pc != GATE + 4
                    || r.sp != stack.top()
                {
                    return Err("TLS routine did not return".into());
                }
                *out = r.x[0];
            }
            Ok(seen)
        }));
    }
    let mut values = vec![];
    for w in workers {
        values.push(w.join().map_err(|_| "worker failed")??)
    }
    if values != [[701300, 1001601], [701300, 1201801]] {
        return Err(format!("TLS isolation {values:?}"));
    }
    for (i, tp) in TP.into_iter().enumerate() {
        let mut guard = [0u8; 8];
        machine
            .inspect(|m| m.read(tp + 40, &mut guard))
            .map_err(err)?
            .map_err(err)?;
        if u64::from_le_bytes(guard) != 0x1234 + i as u64 {
            return Err("Bionic prefix corrupted".into());
        }
    }
    println!("ARMR_OWNED_TLS two_workers=true initialized=13+7 zero=true isolated=true bionic_prefix=true cross_module=true layout_required=true relocated_tls_seed=true malformed_refused=4 synthetic=true");
    Ok(())
}

fn malformed_phdr_offset(bytes: &[u8], kind: u32) -> Result<usize, String> {
    let p = LoadPlan::parse(bytes, 0x10000000).map_err(err)?;
    let offset =
        usize::try_from(u64::from_le_bytes(bytes[32..40].try_into().unwrap())).map_err(err)?;
    let i = p
        .program_headers()
        .chunks_exact(56)
        .position(|b| u32::from_le_bytes(b[..4].try_into().unwrap()) == kind)
        .ok_or("missing PT_TLS")?;
    Ok(offset + i * 56)
}
fn dynamic_file_offset(bytes: &[u8], tag: u64) -> Result<usize, String> {
    let p = LoadPlan::parse(bytes, 0x10000000).map_err(err)?;
    let (va, len) = p.dynamic_range();
    let mut data = vec![0; len as usize];
    p.read(p.load_bias() + va, &mut data, READ).map_err(err)?;
    let raw = |r: &[u8]| u64::from_le_bytes(r.try_into().unwrap());
    let v = data
        .chunks_exact(16)
        .find(|r| raw(&r[..8]) == tag)
        .map(|r| raw(&r[8..]))
        .ok_or("missing relocation table")?;
    p.segments()
        .iter()
        .find_map(|s| {
            v.checked_sub(s.virtual_address)
                .filter(|&d| d < s.file_size)
                .map(|d| (s.file_offset + d) as usize)
        })
        .ok_or("relocation table not file-backed".into())
}
