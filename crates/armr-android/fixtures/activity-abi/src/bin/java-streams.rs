use std::path::Path;
fn main() -> Result<(), String> {
    let mut args = std::env::args_os().skip(1);
    let p = args.next().ok_or("owned stage required")?;
    if args.next().is_some() {
        return Err("unexpected argument".into());
    }
    let x = armr_native_activity::owned_java_streams::run_staged(Path::new(&p))?;
    println!("ARMR_JAVA_STREAMS PASS files={} bytes={} saved={:02x?} provenance_refusals={} refs_after={}",x.assets,x.bytes,x.saved,x.refused,x.references_after);
    Ok(())
}
