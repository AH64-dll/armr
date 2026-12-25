// QA adapter: calls actual production parser, writes each full pre-relocation segment.
// Only the test harness' fixed synthetic corpus is accepted by the outer driver.
use armr_elf::{LoadPlan, READ};
use std::{convert::TryFrom, env, fs, path::Path};

fn main() {
    let args: Vec<_> = env::args_os().collect();
    assert_eq!(args.len(), 3);
    let root = Path::new(&args[2]);
    let bytes = fs::read(&args[1]).expect("read fixture");
    let plan = LoadPlan::parse(&bytes, 0x4800000000).expect("valid segment layout");
    println!("entry {}", plan.entry().unwrap_or(0));
    for (i, s) in plan.segments().iter().enumerate() {
        assert!(s.memory_size <= (2 << 20), "fixture-only capture limit");
        let mut data = vec![0xa5; usize::try_from(s.memory_size).unwrap()];
        plan.read(s.guest_start, &mut data, READ)
            .expect("read actual segment");
        fs::write(root.join(format!("{i}.bin")), data).unwrap();
        println!(
            "load {} {} {} {} {} {}",
            s.flags, s.file_offset, s.virtual_address, s.guest_start, s.file_size, s.memory_size
        );
    }
}
