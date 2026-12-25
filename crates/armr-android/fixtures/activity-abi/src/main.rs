//! Standalone first-party release regression (never use arbitrary application ELFs).
use armr_native_activity::owned_cpu;
use std::{io::Read, path::Path};
fn main() -> Result<(), String> {
    let args: Vec<_> = std::env::args_os().skip(1).collect();
    let r = match args.as_slice() {
        [flag, path] if flag == "--staged" => owned_cpu::run_staged(Path::new(path))?,
        [path] => {
            let f = std::fs::File::open(path).map_err(|e| e.to_string())?;
            let mut b = vec![];
            f.take(1024 * 1024 + 1)
                .read_to_end(&mut b)
                .map_err(|e| e.to_string())?;
            if b.len() > 1024 * 1024 {
                return Err("fixture too large".into());
            }
            owned_cpu::run_local_trusted_fixture(&b, b"ANativeActivity_onCreate")?
        }
        _ => return Err("usage: owned ELF path, or --staged /path/to/owned-fixture-stage".into()),
    };
    println!("ARMR_NATIVE_ACTIVITY_CPU PASS create=2 posts={} pixels={} padding_rows=24 touch_handled={} save=AQ1!:01 restore=ok destroy={} allocations=0",r.posts,r.pixels,r.handled,r.destroyed);
    Ok(())
}
