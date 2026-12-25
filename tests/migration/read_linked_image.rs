use armr_elf::{LoadPlan, READ};
use std::{env, fs, path::Path};
fn main() {
    let args: Vec<_> = env::args_os().collect();
    assert_eq!(args.len(), 4);
    let b = fs::read(&args[1]).unwrap();
    let root = Path::new(&args[2]);
    let bind = args[3] == "bind";
    let Some(plan) = LoadPlan::parse(&b, 0x4800000000).ok() else {
        println!("reject");
        return;
    };
    let Ok(d) = plan.dynamic() else {
        println!("reject");
        return;
    };
    let Ok(v) = d.relocate(|_| bind.then_some(0x6a00000000)) else {
        println!("reject");
        return;
    };
    println!("linked");
    for s in d.needed() {
        println!("needed {}", std::str::from_utf8(s).unwrap());
    }
    for a in v.initializers() {
        println!("init {a}");
    }
    for s in [
        "isomr_tls_export",
        "isomr_absolute_export",
        "isomr_end_marker",
        "isomr_host_double",
        "isomr_provider",
        "not_present",
    ] {
        println!("export {} {}", s, d.export(s.as_bytes()).unwrap_or(0));
    }
    for (i, s) in plan.segments().iter().enumerate() {
        assert!(s.memory_size <= 2 << 20);
        let mut data = vec![0xa5; s.memory_size as usize];
        v.read(s.guest_start, &mut data, READ)
            .expect("read complete relocated segment");
        fs::write(root.join(format!("{i}.bin")), data).unwrap();
    }
}
