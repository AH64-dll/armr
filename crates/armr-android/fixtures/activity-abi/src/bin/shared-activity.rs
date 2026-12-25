use armr_native_activity::owned_worker_activity;
use std::path::Path;
fn main() -> Result<(), String> {
    let mut args = std::env::args_os().skip(1);
    let first = args
        .next()
        .ok_or("original worker ELF or --stage STAGED_ROOT required")?;
    let receipt = if first == "--stage" {
        let p = args.next().ok_or("staged root required")?;
        if args.next().is_some() {
            return Err("unexpected argument".into());
        }
        owned_worker_activity::run_staged(Path::new(&p))?
    } else {
        if args.next().is_some() {
            return Err("unexpected argument".into());
        }
        owned_worker_activity::run_original(Path::new(&first))?
    };
    println!("ARMR_SHARED_WORKER_ACTIVITY PASS headless=true {receipt:?}");
    Ok(())
}
