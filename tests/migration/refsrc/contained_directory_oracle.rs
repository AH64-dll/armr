// Independent Linux-only oracle for actual contained directory API. Only the
// supplied disposable root and adjacent inert sibling are touched.
use armr_platform::contained::{Access, Directory, Open, Remove};
use armr_platform::{metadata, positioned};
use std::{fs, path::Path};

fn components(s: &[u8]) -> Vec<&[u8]> {
    s.split(|&v| v == b'/').collect()
}
fn main() {
    let root = std::env::args_os().nth(1).unwrap();
    let root = Path::new(&root);
    let outside = root.parent().unwrap().join("outside");
    assert_eq!(fs::read(outside.join("keep")).unwrap(), b"outside sentinel");
    let d = Directory::new(fs::File::open(root).unwrap()).unwrap();
    let open = Open { access: Access::ReadWrite, create: true, exclusive: true,
                      truncate: false, mode: 0o600 };
    let mut checks = 0u32;
    let mut check = |v: bool| { assert!(v); checks += 1; };
    d.mkdir(&[b"files"], 0o700).unwrap();
    d.mkdir(&[b"dst"], 0o700).unwrap();
    let f = d.open(&[b"files",b"original"],open).unwrap();
    positioned::write_at(&f, b"retained source",0).unwrap();
    let g = d.open(&[b"dst",b"old"],open).unwrap();
    positioned::write_at(&g,b"old target",0).unwrap();
    let old_inode = metadata::regular(&f).unwrap().inode;
    let replacement_inode = metadata::regular(&g).unwrap().inode;
    check(old_inode != replacement_inode);
    d.rename(&[b"files",b"original"],&[b"dst",b"old"]).unwrap();
    check(!root.join("files/original").exists());
    check(fs::read(root.join("dst/old")).unwrap() == b"retained source");
    // Linux rename replacement retains the open descriptions of both files.
    let mut old = [0u8;10];
    check(positioned::read_at(&g,&mut old,0).unwrap()==10 && &old == b"old target");
    check(metadata::regular(&g).unwrap().links == 0);
    check(metadata::regular(&f).unwrap().inode == old_inode);
    let new = d.open(&[b"dst",b"old"],Open {access:Access::Read,create:false,exclusive:false,truncate:false,mode:0}).unwrap();
    check(metadata::regular(&new).unwrap().inode == old_inode);
    d.rename(&[b"dst",b"old"],&[b"dst",b"old"]).unwrap();
    check(fs::read(root.join("dst/old")).unwrap()==b"retained source");
    check(d.rename(&[b"dst",b"old"], &[b"files"]).is_err());
    check(d.rename(&[b"files"], &[b"dst",b"old"]).is_err());
    check(d.mkdir(&[b"files"],0o700).is_err());

    // Force multi-buffer enumeration with sufficiently many regular files and
    // names that sort differently from insertion order; compare every byte,
    // type and real inode against the independently read filesystem.
    let long = "x".repeat(180);
    for i in (0..700).rev() {
        let name = format!("{i:04}-{long}");
        fs::write(root.join("files").join(name), b"").unwrap();
    }
    let unicode = "بيانات-😀";
    fs::write(root.join("files").join(unicode), b"").unwrap();
    fs::create_dir(root.join("files/sub")).unwrap();
    use std::os::unix::fs::{symlink, MetadataExt};
    symlink(&outside,root.join("files/link")).unwrap();
    fs::hard_link(outside.join("keep"),root.join("files/hard")).unwrap();
    fs::write(root.join("files/invalid:"),b"not in guest namespace").unwrap();
    let got = d.entries(&[b"files"], 708).unwrap();
    let mut expected:Vec<_> = fs::read_dir(root.join("files")).unwrap().map(|e|{
        let e=e.unwrap();
        let m=e.path().symlink_metadata().unwrap();
        let name=e.file_name().into_string().unwrap().into_bytes();
        let kind=if m.is_symlink(){10}else if m.is_dir(){4}else{8};
        (name,kind,m.ino())
    }).filter(|r|!r.0.contains(&b':')).collect();
    expected.sort_by(|a,b|a.0.cmp(&b.0));
    check(got.len()==expected.len()+2);
    check(got[0].name==b"." && got[0].kind==4);
    check(got[1].name==b".." && got[1].kind==4 && got[1].inode==0);
    for (a,(name,kind,inode)) in got[2..].iter().zip(&expected) {
        check(&a.name==name && &a.kind==kind && &a.inode==inode);
    }
    check(d.entries(&[b"files"],got.len()).unwrap()==got);
    check(d.entries(&[b"files"],got.len()-1).is_err());
    check(d.entries(&[b"files"],4097).is_err());
    check(d.entries(&[b"files"],1).is_err());
    check(d.entries(&[],4).unwrap().len()==4);
    check(d.entries(&[],4).unwrap()==d.entries(&[],4).unwrap());
    // Two simultaneous root and multi-page scans report the same independent
    // Linux contents without sharing stream position; no host mutation.
    std::thread::scope(|s|{
        let a=s.spawn(||d.entries(&[b"files"],708).unwrap());
        let b=s.spawn(||d.entries(&[b"files"],708).unwrap());
        assert_eq!(a.join().unwrap(), b.join().unwrap());
    });
    checks+=1;
    let mut check = |v: bool| { assert!(v); checks += 1; };

    for x in [b"files/..".as_slice(),b"files/.",b"files/a:b",b"files/a\\b",
              b"files/a*",b"files/a.",b"files/a ",b"files//x",b"files/\x00"] {
        let p=components(x);
        check(d.mkdir(&p,0o700).is_err());
        check(d.rename(&[b"dst",b"old"],&p).is_err());
        check(d.remove(&p,Remove::Either).is_err());
    }
    check(d.rename(&[b"dst",b"old"],&[b"files",b"link",b"keep"]).is_err());
    check(d.remove(&[b"files",b"link"],Remove::Either).is_err());
    check(d.rename(&[b"files",b"hard"],&[b"files",b"moved"]).is_err());
    check(d.remove(&[b"files",b"hard"],Remove::File).is_err());
    check(d.rename(&[b"dst",b"old"],&[b"files",b"hard"]).is_err());
    check(d.open(&[b"files",b"hard"],Open{access:Access::Write,create:false,exclusive:false,truncate:true,mode:0}).is_err());
    check(d.remove(&[],Remove::Directory).is_err());
    check(d.remove(&[b"files"],Remove::Directory).is_err());
    check(d.remove(&[b"files"],Remove::File).is_err());
    check(d.remove(&[b"dst",b"old"],Remove::Directory).is_err());
    check(fs::read(outside.join("keep")).unwrap()==b"outside sentinel");
    check(fs::read(root.join("dst/old")).unwrap()==b"retained source");
    d.remove(&[b"dst",b"old"],Remove::File).unwrap();
    check(!root.join("dst/old").exists());
    d.remove(&[b"dst"],Remove::Either).unwrap();
    check(!root.join("dst").exists());
    println!("PASS {checks} actual Linux contained-directory checks; no Windows or adversarial host-sandbox claim.");
}
