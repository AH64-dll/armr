use std::path::Path;
fn main() -> Result<(), String> {
    let mut args = std::env::args_os().skip(1);
    let p = args.next().ok_or("owned staged root required")?;
    if args.next().is_some() {
        return Err("unexpected argument".into());
    }
    let r = armr_native_activity::owned_java_assets::run_staged(Path::new(&p))?;
    println!("ARMR_JAVA_ASSETS PASS files={} bytes={} guest_save={:02x?} provenance_refusals={} refs_after={}",r.assets,r.bytes,r.guest_save,r.refused_provenance,r.references_after);
    Ok(())
}
