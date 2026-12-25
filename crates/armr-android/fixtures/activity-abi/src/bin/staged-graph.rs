fn main() {
    let mut args = std::env::args_os().skip(1);
    let dir = args.next().expect("private staged graph fixture required");
    assert!(args.next().is_none(), "only the stage directory");
    match armr_native_activity::owned_graph::run_staged(std::path::Path::new(&dir)){
 Ok(r)=>println!("ARMR_STAGED_GRAPH PASS libraries={} assets={} asset_bytes={} saved={:02x?} init={} fini={} tls=checked cancel_no_guest_cleanup={}",r.libraries,r.files_read_by_guest,r.asset_bytes,r.saved,r.normal_exit.initializers,r.normal_exit.finalizers,r.cancellation_verified),
 Err(e)=>{eprintln!("{e}");std::process::exit(1);}
}
}
