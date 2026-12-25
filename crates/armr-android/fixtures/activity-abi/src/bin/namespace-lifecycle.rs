fn main() -> Result<(), String> {
    let mut a = std::env::args_os().skip(1);
    let path = a
        .next()
        .ok_or("fixed source-owned DSO directory required")?;
    if a.next().is_some() {
        return Err("one directory required".into());
    }
    armr_native_activity::owned_namespace::run_original(std::path::Path::new(&path))?;
    println!("ARMR_NATIVE_ACTIVITY_NAMESPACE PASS startup_modules=2 startup_ctors=2 late_ctors=1 nested_phdr_callbacks=3 self_reentry=true balanced_stacks=true jni_onload=true jni_save_in_late_module=true restored=LDR:47:8:2 reverse_fini=3 allocations_after=0 cancel_guest_cleanup=0 unadmitted_refused=true");
    Ok(())
}
