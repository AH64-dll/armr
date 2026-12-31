use std::env;
use std::ffi::OsStr;
use std::fs::File;
use std::io::Read;
use std::path::Path;
use std::process;

const MAX_DEX_BYTES: u64 = 8 * 1024 * 1024;
const MAX_ELF_BYTES: u64 = 8 * 1024 * 1024;
const CLASS: &str = "dev/armr/dexfixture/OwnedActivity";
const METHOD: &str = "transform";
const WRONG_CLASS: &str = "dev/armr/dexfixture/NotOwnedActivity";
const WRONG_METHOD: &str = "missingTransform";

fn fail(message: impl AsRef<str>) -> ! {
    eprintln!("owned_static_jint: {}", message.as_ref());
    process::exit(1);
}

fn read_capped(path: &OsStr, cap: u64, label: &str) -> Vec<u8> {
    let display = Path::new(path).display();
    let file = File::open(Path::new(path))
        .unwrap_or_else(|error| fail(format!("cannot open {label} {display}: {error}")));
    let mut bytes = Vec::new();
    file.take(cap + 1)
        .read_to_end(&mut bytes)
        .unwrap_or_else(|error| fail(format!("cannot read {label} {display}: {error}")));
    if bytes.len() as u64 > cap {
        fail(format!("{label} {display} exceeds the {cap}-byte cap"));
    }
    bytes
}

fn main() {
    let mut args = env::args_os();
    let _program = args.next();
    let dex_path = args
        .next()
        .unwrap_or_else(|| fail("usage: owned_static_jint DEX ELF"));
    let elf_path = args
        .next()
        .unwrap_or_else(|| fail("usage: owned_static_jint DEX ELF"));
    if args.next().is_some() {
        fail("usage: owned_static_jint DEX ELF");
    }

    let dex = read_capped(&dex_path, MAX_DEX_BYTES, "DEX");
    let elf = read_capped(&elf_path, MAX_ELF_BYTES, "ELF");

    let inputs = [19, -3, 0];
    let actual = armr_native_activity::call_owned_static_jint(&dex, &elf, CLASS, METHOD, &inputs)
        .unwrap_or_else(|error| fail(format!("positive call failed: {error:?}")));
    if actual != [36, 14, 17] {
        fail(format!("unexpected return values {actual:?}"));
    }
    println!("{CLASS}.{METHOD}{inputs:?} -> {actual:?}");

    for (class, method) in [(WRONG_CLASS, METHOD), (CLASS, WRONG_METHOD)] {
        match armr_native_activity::call_owned_static_jint(&dex, &elf, class, method, &[19]) {
            Ok(values) => fail(format!(
                "wrong target {class}.{method} unexpectedly returned {values:?}"
            )),
            Err(armr_native_activity::Fault::MissingEntry) => {
                println!("refused {class}.{method}: not declared")
            }
            Err(other) => fail(format!(
                "unexpected refusal for {class}.{method}: {other:?}"
            )),
        }
    }

    println!(
        "ARMR_OWNED_STATIC_JINT PASS actual_returns=[36,14,17] wrong_class_and_member_refused"
    );
}
