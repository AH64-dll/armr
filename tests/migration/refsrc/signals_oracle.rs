// Independent trace adapter for actual public Rust Bionic dispatch; no signal
// delivery or host signal calls. Regions and attached guest IDs match the
// deterministic C++ oracle transport.
use armr_bionic::Services;
use armr_memory::{AddressSpace, Permissions};
use armr_platform::SystemClocks;
use std::io::{self, BufRead};

fn main() {
    let services = Services::new(SystemClocks);
    let mut mem = AddressSpace::new(8192, 12);
    for (addr, size, perm) in [
        (0x1000, 128, Permissions::RW),
        (0x2000, 512, Permissions::RW),
        (0x3000, 8, Permissions::RW),
        (0x4000, 16, Permissions::RW),
        (0x4018, 16, Permissions::RW),
        (0x5000, 8, Permissions::R),
    ] {
        mem.map(addr, size, perm, &[]).unwrap();
    }
    let t1 = services.attach_serial(0x1000, &mut mem).unwrap();
    let t2 = services.attach_serial(0x1040, &mut mem).unwrap();
    assert_eq!((t1, t2), (1, 2));
    for raw in io::stdin().lock().lines() {
        let row = raw.unwrap();
        let mut parts = row.split_whitespace();
        let op = parts.next().unwrap();
        let mut n = || parts.next().unwrap();
        match op {
            "w" => {
                let address = n().parse::<u64>().unwrap();
                let hex = n();
                assert!(!hex.is_empty() && hex.len() % 2 == 0 && hex.len() <= 1024);
                let data: Vec<_> = hex.as_bytes().chunks_exact(2).map(|v|
                    u8::from_str_radix(std::str::from_utf8(v).unwrap(), 16).unwrap()).collect();
                mem.write(address, &data).unwrap();
            }
            "c" => {
                let tid = n().parse::<u32>().unwrap();
                assert!((1..=2).contains(&tid));
                let name = n();
                let mut a = [0u64; 6];
                for x in &mut a[..3] { *x = n().parse().unwrap(); }
                let errno_at = if tid == 1 {0x1000} else {0x1040};
                mem.write(errno_at, &77u32.to_le_bytes()).unwrap();
                let r = services.invoke_serial(tid, name, a, &mut mem).unwrap();
                let mut err = [0; 4];
                mem.read(errno_at, &mut err).unwrap();
                println!("c {} {}", r, u32::from_le_bytes(err));
            }
            "r" => {
                let address = n().parse::<u64>().unwrap();
                let len = n().parse::<usize>().unwrap();
                assert!((1..=512).contains(&len));
                let mut bytes = vec![0u8; len];
                mem.read(address, &mut bytes).unwrap();
                print!("r ");
                for b in bytes { print!("{b:02x}"); }
                println!();
            }
            _ => panic!("unexpected trace operation"),
        }
        assert!(parts.next().is_none());
    }
}
