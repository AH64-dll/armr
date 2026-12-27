//! Java storage queries use the same mounted filesystem as guest statvfs.
pub struct Volume {
    pub total: u64,
    pub free: u64,
    pub available: u64,
    pub unit: u64,
}
impl Volume {
    pub fn get(&self, class: &str, name: &str, sig: &str) -> Option<u64> {
        let unit = self.unit.max(1);
        if class == "java/io/File" && sig == "()J" {
            return match name {
                "getFreeSpace" => Some(self.free),
                "getUsableSpace" => Some(self.available),
                "getTotalSpace" => Some(self.total),
                _ => None,
            };
        }
        if !matches!(class, "android/os/StatFs" | "android/os/StatFsV") {
            return None;
        }
        let n = match (name, sig) {
            ("getFreeBytes", "()J") => self.free,
            ("getAvailableBytes", "()J") => self.available,
            ("getTotalBytes", "()J") => self.total,
            ("getBlockSizeLong", "()J") | ("getBlockSize", "()I") => unit,
            ("getBlockCountLong", "()J") | ("getBlockCount", "()I") => self.total / unit,
            ("getFreeBlocksLong", "()J") | ("getFreeBlocks", "()I") => self.free / unit,
            ("getAvailableBlocksLong", "()J") | ("getAvailableBlocks", "()I") => {
                self.available / unit
            }
            _ => return None,
        };
        Some(if sig == "()I" { n as u32 as u64 } else { n })
    }
}
#[test]
fn byte_and_block_queries_differ() {
    let v = Volume {
        total: 1 << 34,
        free: 8192,
        available: 4096,
        unit: 4096,
    };
    assert_eq!(
        v.get("android/os/StatFs", "getFreeBlocksLong", "()J"),
        Some(2)
    );
    assert_eq!(v.get("java/io/File", "getUsableSpace", "()J"), Some(4096));
    assert_eq!(v.get("java/io/File", "length", "()J"), None);
}
