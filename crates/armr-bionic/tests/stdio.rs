use armr_bionic::{fd::Access, Errno, GuestMemory, GuestSlice, Return, Services};
use armr_platform::SystemClocks;
use std::{fs, io::Write, path::PathBuf};
struct Scratch(PathBuf);
impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = fs::remove_file(&self.0);
    }
}
fn ok(x0: u64) -> Return {
    Return {
        x0,
        set_errno: None,
    }
}
fn args(a: u64, b: u64, c: u64, d: u64) -> [u64; 6] {
    [a, b, c, d, 0, 0]
}
#[test]
fn real_stdio_stream_read_seek_write_eof_and_descriptor_ownership() {
    let p = Scratch(std::env::temp_dir().join(format!("armr-stream-{}", std::process::id())));
    let mut f = fs::OpenOptions::new()
        .create_new(true)
        .read(true)
        .write(true)
        .open(&p.0)
        .unwrap();
    f.write_all(b"hello\nworld").unwrap();
    let s = Services::new(SystemClocks);
    s.grants
        .lock()
        .unwrap()
        .bind(b"/data/text", f, Access::ReadWrite)
        .unwrap();
    let tid = s.threads.lock().unwrap().attach().unwrap();
    let mut m = GuestSlice {
        base: 0x1000,
        data: &mut [0; 256],
        writable: true,
    };
    let call = |name, a, m: &mut GuestSlice| s.call(tid, name, a, m).unwrap();
    m.write(0x1000, b"/data/text\0").unwrap();
    m.write(0x1020, b"r+\0").unwrap();
    let h = call("fopen", args(0x1000, 0x1020, 0, 0), &mut m).x0;
    assert_ne!(h, 0);
    assert_eq!(call("fgets", args(0x1040, 20, h, 0), &mut m), ok(0x1040));
    assert_eq!(&m.data[64..71], b"hello\n\0");
    assert_eq!(call("ftell", args(h, 0, 0, 0), &mut m), ok(6));
    assert_eq!(call("fread", args(0x1040, 2, 3, h), &mut m), ok(2));
    assert_eq!(&m.data[64..69], b"world");
    assert_eq!(call("feof", args(h, 0, 0, 0), &mut m), ok(1));
    assert_eq!(call("rewind", args(h, 0, 0, 0), &mut m), ok(0));
    assert_eq!(call("feof", args(h, 0, 0, 0), &mut m), ok(0));
    assert_eq!(call("fseek", args(h, 6, 0, 0), &mut m), ok(0));
    m.write(0x1040, b"rust!").unwrap();
    assert_eq!(call("fwrite", args(0x1040, 1, 5, h), &mut m), ok(5));
    assert_eq!(call("fflush", args(h, 0, 0, 0), &mut m), ok(0));
    assert_eq!(fs::read(&p.0).unwrap(), b"hello\nrust!");
    let fd = call("fileno", args(h, 0, 0, 0), &mut m).x0;
    assert_eq!(call("close", args(fd, 0, 0, 0), &mut m), ok(0));
    assert_eq!(call("open", args(0x1000, 2, 0, 0), &mut m), ok(fd));
    assert_eq!(
        call("fgetc", args(h, 0, 0, 0), &mut m).set_errno,
        Some(Errno::BADF)
    );
    assert_eq!(
        call("fclose", args(h, 0, 0, 0), &mut m).set_errno,
        Some(Errno::BADF)
    );
    // Closing the stale stream cannot close the new descriptor that reused its number.
    assert_eq!(call("read", args(fd, 0x1040, 1, 0), &mut m), ok(1));
}
