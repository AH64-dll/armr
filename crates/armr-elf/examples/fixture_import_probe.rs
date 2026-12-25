//! Verify static import diagnostics on the genuine C11/C12 original linker
//! fixture bytes. No CPU or guest address-space instance is constructed.
use armr_elf::{
    inspection::RelocationEncoding as F,
    modules::{host::HostBindings, probe::Disposition as D, PreparedModules},
    LoadPlan,
};
use std::{
    collections::{BTreeMap, BTreeSet},
    fs::File,
    io::Read,
    path::Path,
};
const BASE: u64 = 0x1000_0000;
fn err(e: impl std::fmt::Debug) -> String {
    format!("{e:?}")
}
fn read(p: &Path) -> Result<Vec<u8>, String> {
    let mut b = vec![];
    File::open(p)
        .map_err(err)?
        .take((1 << 20) + 1)
        .read_to_end(&mut b)
        .map_err(err)?;
    if b.len() > 1 << 20 {
        return Err("oversized fixture".into());
    }
    Ok(b)
}
fn packed(dir: &Path) -> Result<(), String> {
    let p = read(&dir.join("provider.so"))?;
    let empty = HostBindings::new(BTreeMap::new()).map_err(err)?;
    for (file, counts) in [
        (
            "root-rela.so",
            BTreeMap::from([(F::Rela, 14), (F::PltRela, 1)]),
        ),
        (
            "root-aps2.so",
            BTreeMap::from([(F::AndroidPackedRela, 14), (F::PltRela, 1)]),
        ),
        (
            "root-relr.so",
            BTreeMap::from([(F::AndroidPackedRela, 9), (F::Relr, 5), (F::PltRela, 1)]),
        ),
        (
            "root-android-relr.so",
            BTreeMap::from([
                (F::AndroidPackedRela, 9),
                (F::AndroidRelr, 5),
                (F::PltRela, 1),
            ]),
        ),
    ] {
        let b = read(&dir.join(file))?;
        let cat = BTreeMap::from([("root.so", b.as_slice()), ("provider.so", p.as_slice())]);
        let plans =
            PreparedModules::prepare("root.so", &cat, BASE, &BTreeSet::new()).map_err(err)?;
        let report = plans.inspect_bindings(&empty).map_err(err)?;
        let root = report
            .modules
            .iter()
            .find(|m| m.module == "root.so")
            .ok_or("missing root report")?;
        if root.relocations.encodings != counts
            || root.relocations.kinds != BTreeMap::from([(1027, 5), (1025, 4), (1026, 1), (257, 5)])
            || !root.relocations.unsupported.is_empty()
            || root.relocations.static_tls_required
        {
            return Err("wrong packed counts".into());
        }
        let actual = root
            .bindings
            .iter()
            .map(|i| (i.import.symbol, (i.import.uses, i.disposition.clone())))
            .collect::<BTreeMap<_, _>>();
        if actual
            != BTreeMap::from([
                (b"dep_values".as_slice(), (3, D::GuestExport("provider.so"))),
                (b"transform".as_slice(), (2, D::GuestExport("provider.so"))),
                (b"optional_value".as_slice(), (1, D::WeakZero)),
            ])
        {
            return Err(format!("wrong packed import inventory {actual:?}"));
        }
    }
    Ok(())
}
fn versioned(dir: &Path) -> Result<(), String> {
    let empty = HostBindings::new(BTreeMap::new()).map_err(err)?;
    for style in ["sysv", "gnu", "both"] {
        let b = read(&dir.join(style).join("root.so"))?;
        let p = read(&dir.join(style).join("provider.so"))?;
        let cat = BTreeMap::from([("root.so", b.as_slice()), ("provider.so", p.as_slice())]);
        let plans =
            PreparedModules::prepare("root.so", &cat, BASE, &BTreeSet::new()).map_err(err)?;
        let report = plans.inspect_bindings(&empty).map_err(err)?;
        let bindings = &report.modules.last().ok_or("missing report")?.bindings;
        let transforms = bindings
            .iter()
            .filter(|i| i.import.symbol == b"transform")
            .collect::<Vec<_>>();
        if transforms.len() != 2
            || transforms.iter().any(|i| {
                i.disposition != D::GuestExport("provider.so")
                    || i.import.version.is_none_or(|v| v.library != b"provider.so")
            })
            || transforms
                .iter()
                .map(|i| i.import.version.unwrap().version)
                .collect::<BTreeSet<_>>()
                != BTreeSet::from([b"ARMR_1".as_slice(), b"ARMR_2".as_slice()])
            || !bindings.iter().any(|i| {
                i.import.symbol == b"dep_values"
                    && i.disposition == D::GuestExport("provider.so")
                    && i.import.version.is_some_and(|v| v.version == b"ARMR_2")
            })
            || !bindings
                .iter()
                .any(|i| i.import.symbol == b"weak_value" && i.disposition == D::WeakZero)
        {
            return Err(format!("wrong actual version scope {bindings:?}"));
        }
    }
    Ok(())
}
fn host_missing(dir: &Path) -> Result<(), String> {
    let b = read(&dir.join("root.so"))?;
    let d = LoadPlan::parse(&b, BASE).map_err(err)?;
    let report = d
        .dynamic()
        .map_err(err)?
        .inspect_relocations()
        .map_err(err)?;
    let libc = report
        .imports
        .iter()
        .filter(|i| {
            i.version
                .is_some_and(|v| v.library == b"libc.so" && v.version == b"LIBC")
        })
        .map(|i| i.symbol)
        .collect::<BTreeSet<_>>();
    if libc
        != BTreeSet::from([
            b"malloc".as_slice(),
            b"free",
            b"memcpy",
            b"memset",
            b"strlen",
        ])
    {
        return Err(format!("wrong host ABI requirements {libc:?}"));
    }
    let cat = BTreeMap::from([("root.so", b.as_slice())]);
    let plans = PreparedModules::prepare(
        "root.so",
        &cat,
        BASE,
        &BTreeSet::from(["libc.so", "libdl.so"]),
    )
    .map_err(err)?;
    let no = HostBindings::new(BTreeMap::new()).map_err(err)?;
    let r = plans.inspect_bindings(&no).map_err(err)?;
    let bindings = &r.modules[0].bindings;
    if bindings.iter().any(|i| i.disposition != D::Missing)
        || bindings.len() != 8
        || plans.link_bound(&no).is_ok()
    {
        return Err("missing host grants mislabeled".into());
    }
    Ok(())
}
fn tls_candidates(dir: &Path) -> Result<(), String> {
    let b = read(&dir.join("root.so"))?;
    let p = read(&dir.join("provider.so"))?;
    let cat = BTreeMap::from([("root.so", b.as_slice()), ("provider.so", p.as_slice())]);
    let plans = PreparedModules::prepare("root.so", &cat, BASE, &BTreeSet::new()).map_err(err)?;
    let no = HostBindings::new(BTreeMap::new()).map_err(err)?;
    let report = plans.inspect_bindings(&no).map_err(err)?;
    let root = report.modules.last().ok_or("missing root")?;
    let expected = BTreeSet::from([b"external_tls".as_slice(), b"external_zero"]);
    let found = root
        .bindings
        .iter()
        .filter(|i| i.import.tls && i.disposition == D::StaticTlsExport("provider.so"))
        .map(|i| i.import.symbol)
        .collect::<BTreeSet<_>>();
    if found != expected || !root.relocations.static_tls_required || plans.link_bound(&no).is_ok() {
        return Err("TLS layout requirement mislabeled".into());
    }
    Ok(())
}
fn main() -> Result<(), String> {
    let args = std::env::args_os().skip(1).collect::<Vec<_>>();
    if args.len() != 4 {
        return Err("fixture_import_probe <packed-reloc dir> <hash-styles dir> <versioned-host dir> <static-tls dir>".into());
    }
    packed(Path::new(&args[0]))?;
    versioned(Path::new(&args[1]))?;
    host_missing(Path::new(&args[2]))?;
    tls_candidates(Path::new(&args[3]))?;
    println!("ARMR_STATIC_IMPORT_PROBE packed_formats=4 versioned_hash_styles=3 missing_host=8 exact_libc_requirements=5 weak_zero=true tls_candidates=2 static_layout_required=true no_mapping=true no_execution=true synthetic=true");
    Ok(())
}
