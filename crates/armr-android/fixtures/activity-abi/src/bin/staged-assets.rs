//! No ELF/path overrides: the fixture driver authenticates its three file grants.
fn main() {
    let mut args = std::env::args_os().skip(1);
    let root = args.next().expect("expected owned staging directory");
    assert!(args.next().is_none(), "expected just the owned directory");
    match armr_native_activity::owned_assets::run_staged(std::path::Path::new(&root)){
        Ok(r)=>println!("ARMR_STAGED_ASSETS PASS files={} bytes={} guest_save={:02x?} destroyed=1 allocations=0",r.assets,r.bytes,r.guest_save),
        Err(e)=>{eprintln!("owned fixture refused: {e}");std::process::exit(1);}
    }
}
