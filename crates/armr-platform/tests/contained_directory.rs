use armr_platform::contained::{Access, Directory, Open, Remove};
use std::{
    fs, io,
    path::{Path, PathBuf},
};
struct Scratch(PathBuf);
impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}
fn open_directory(p: &Path) -> io::Result<fs::File> {
    #[cfg(windows)]
    {
        use std::os::windows::fs::OpenOptionsExt;
        fs::OpenOptions::new()
            .read(true)
            .custom_flags(0x02000000)
            .open(p)
    }
    #[cfg(not(windows))]
    {
        fs::File::open(p)
    }
}
#[test]
fn actual_directory_handle_mutation_snapshot_and_no_traversal() {
    let p =
        Scratch(std::env::temp_dir().join(format!("armr-contained-dir-{}", std::process::id())));
    fs::create_dir(&p.0).unwrap();
    let root = p.0.join("root");
    let outside = p.0.join("outside");
    fs::create_dir(&root).unwrap();
    fs::create_dir(&outside).unwrap();
    fs::write(outside.join("keep"), b"untouched").unwrap();
    let d = Directory::new(open_directory(&root).unwrap()).unwrap();
    d.mkdir(&[b"a"], 0o755).unwrap();
    d.mkdir(&[b"a", b"sub"], 0o700).unwrap();
    let f = d
        .open(
            &[b"a", b"z"],
            Open {
                access: Access::ReadWrite,
                create: true,
                exclusive: true,
                truncate: false,
                mode: 0o600,
            },
        )
        .unwrap();
    armr_platform::positioned::write_at(&f, b"hello", 0).unwrap();
    drop(f);
    d.rename(&[b"a", b"z"], &[b"a", b"sub", b"save"]).unwrap();
    assert_eq!(fs::read(root.join("a/sub/save")).unwrap(), b"hello");
    assert!(!root.join("a/z").exists());
    let entries = d.entries(&[b"a"], 8).unwrap();
    assert_eq!(
        entries
            .iter()
            .map(|e| e.name.as_slice())
            .collect::<Vec<_>>(),
        vec![b".".as_slice(), b"..", b"sub"]
    );
    assert_eq!(entries[2].kind, 4);
    assert_eq!(d.entries(&[b"a"], 8).unwrap(), entries); // independent iteration
    let entries = d.entries(&[b"a", b"sub"], 8).unwrap();
    assert_eq!(entries[2].name, b"save");
    assert_eq!(entries[2].kind, 8);
    assert!(d.entries(&[b"a", b"sub"], 2).is_err());
    assert!(d.remove(&[b"a", b"sub"], Remove::Directory).is_err());
    assert!(d.remove(&[b"a", b"sub"], Remove::File).is_err());
    assert!(d
        .remove(&[b"a", b"sub", b"save"], Remove::Directory)
        .is_err());
    assert!(d
        .rename(&[b"a", b"sub", b"save"], &[b"..", b"outside", b"keep"])
        .is_err());
    assert!(d.mkdir(&[b"..", b"escape"], 0o777).is_err());
    assert!(d.entries(&[b"..", b"outside"], 8).is_err());
    assert!(d.remove(&[], Remove::Directory).is_err());
    #[cfg(unix)]
    {
        std::os::unix::fs::symlink(&outside, root.join("link")).unwrap();
        fs::hard_link(outside.join("keep"), root.join("hard")).unwrap();
        assert!(d.mkdir(&[b"link", b"new"], 0o777).is_err());
        assert!(d.entries(&[b"link"], 8).is_err());
        assert!(d.remove(&[b"link"], Remove::Either).is_err());
        assert!(d.rename(&[b"hard"], &[b"rename-hard"]).is_err());
        assert!(d.remove(&[b"hard"], Remove::File).is_err());
        assert!(d.rename(&[b"a", b"sub", b"save"], &[b"hard"]).is_err());
        assert!(root
            .join("link")
            .symlink_metadata()
            .unwrap()
            .file_type()
            .is_symlink());
    }
    assert_eq!(fs::read(outside.join("keep")).unwrap(), b"untouched");
    assert!(!outside.join("new").exists());
    d.remove(&[b"a", b"sub", b"save"], Remove::File).unwrap();
    d.remove(&[b"a", b"sub"], Remove::Directory).unwrap();
    d.remove(&[b"a"], Remove::Either).unwrap();
    assert!(!root.join("a").exists());
}
