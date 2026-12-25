//! Original two-module ABI regression only (both input files must be explicitly owned).
use armr_native_activity::owned_cpu::run_local_trusted_catalog;
use std::{collections::BTreeMap, io::Read};
fn read(path: &std::ffi::OsStr) -> Vec<u8> {
    let mut b = vec![];
    std::fs::File::open(path)
        .unwrap()
        .take(1024 * 1024 + 1)
        .read_to_end(&mut b)
        .unwrap();
    assert!(b.len() <= 1024 * 1024);
    b
}
fn main() {
    let args: Vec<_> = std::env::args_os().skip(1).collect();
    assert_eq!(
        args.len(),
        2,
        "provide owned root.so then libarmrfixture.so"
    );
    let root = read(&args[0]);
    let helper = read(&args[1]);
    let mut catalog = BTreeMap::from([("root.so", root.as_slice())]);
    let missing = run_local_trusted_catalog("root.so", &catalog, b"ANativeActivity_onCreate");
    assert!(missing.unwrap_err().contains("Dependency"));
    catalog.insert("libarmrfixture.so", helper.as_slice());
    let r = run_local_trusted_catalog("root.so", &catalog, b"ANativeActivity_onCreate").unwrap();
    assert_eq!((r.posts, r.pixels, r.handled, r.destroyed), (3, 192, 2, 2));
    assert_eq!(r.saved, b"AQ1!\x01");
    println!("ARMR_NATIVE_ACTIVITY_DSO PASS supplied=2 missing_dependency=rejected creation_callbacks=dependency input=same_guest saved_and_restored=1 posts=3 pixels=192");
}
