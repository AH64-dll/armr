//! Android (POSIX) lets a guest replace or delete a file which is still open,
//! which is how games save atomically: write a temporary, rename it over the
//! old save. The old handle keeps the old bytes; the name is free at once.
use armr_platform::contained::{Access, Directory, Open, Remove};
use std::{
    fs, io,
    path::{Path, PathBuf},
};
struct Scratch(PathBuf);
impl Scratch {
    fn new(tag: &str) -> Self {
        let p = std::env::temp_dir().join(format!("armr-open-{tag}-{}", std::process::id()));
        fs::create_dir(&p).unwrap();
        Self(p)
    }
}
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
fn create(d: &Directory, name: &[u8], bytes: &[u8]) -> io::Result<fs::File> {
    let f = d.open(
        &[name],
        Open {
            access: Access::ReadWrite,
            create: true,
            exclusive: true,
            truncate: false,
            mode: 0o600,
        },
    )?;
    armr_platform::positioned::write_at(&f, bytes, 0)?;
    Ok(f)
}
fn first_bytes(f: &fs::File) -> [u8; 3] {
    let mut b = [0; 3];
    armr_platform::positioned::read_at(f, &mut b, 0).unwrap();
    b
}
#[test]
fn rename_replaces_a_file_that_is_still_open() {
    let p = Scratch::new("rename");
    let d = Directory::new(open_directory(&p.0).unwrap()).unwrap();
    let old = create(&d, b"save.dat", b"old").unwrap();
    drop(create(&d, b"save.tmp", b"new").unwrap());
    d.rename(&[b"save.tmp"], &[b"save.dat"]).unwrap();
    assert_eq!(fs::read(p.0.join("save.dat")).unwrap(), b"new");
    assert!(!p.0.join("save.tmp").exists());
    assert_eq!(&first_bytes(&old), b"old");
}
#[test]
fn unlinked_open_file_frees_its_name_immediately() {
    let p = Scratch::new("unlink");
    let d = Directory::new(open_directory(&p.0).unwrap()).unwrap();
    let old = create(&d, b"save.dat", b"old").unwrap();
    d.remove(&[b"save.dat"], Remove::File).unwrap();
    drop(create(&d, b"save.dat", b"new").unwrap());
    assert_eq!(fs::read(p.0.join("save.dat")).unwrap(), b"new");
    assert_eq!(&first_bytes(&old), b"old");
}
#[test]
fn rename_never_replaces_a_different_kind_of_entry() {
    let p = Scratch::new("kinds");
    let d = Directory::new(open_directory(&p.0).unwrap()).unwrap();
    drop(create(&d, b"file", b"abc").unwrap());
    d.mkdir(&[b"dir"], 0o700).unwrap();
    assert!(d.rename(&[b"file"], &[b"dir"]).is_err());
    assert!(d.rename(&[b"dir"], &[b"file"]).is_err());
    assert_eq!(fs::read(p.0.join("file")).unwrap(), b"abc");
    assert!(p.0.join("dir").is_dir());
}
