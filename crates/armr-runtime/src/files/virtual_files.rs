use super::*;

pub(super) fn source(host: &Host, path: &str) -> Option<Source> {
    if path == "/dev/urandom" {
        return Some(Source::Random);
    }
    if !path.starts_with("/proc/") && !path.starts_with("/sys/") {
        return None;
    }
    let processors = std::env::var("ISOMR_CPU_COUNT")
        .ok()
        .and_then(|s| s.parse::<usize>().ok())
        .filter(|n| (1..=4096).contains(n))
        .unwrap_or_else(|| std::thread::available_parallelism().map_or(1, usize::from));
    let bytes=match path {
        "/proc/cpuinfo"=>{
            let mut text=String::new();
            for i in 0..processors {
                text.push_str(&format!("processor\t: {i}\nFeatures\t: fp asimd evtstrm aes pmull sha1 sha2 crc32\nCPU implementer\t: 0x41\nCPU architecture: 8\nCPU variant\t: 0x0\nCPU part\t: 0xd03\nCPU revision\t: 4\n\n"));
            }
            text.push_str("Hardware\t: Isomr AArch64\n");
            text.into_bytes()
        }
        "/sys/devices/system/cpu/online"|"/sys/devices/system/cpu/possible"|"/sys/devices/system/cpu/present"=>format!("0-{}\n",processors-1).into_bytes(),
        "/proc/self/stat"=>format!("1 (armr) R{} {}{}\n"," 0".repeat(24),host.stack_top()," 0".repeat(24)).into_bytes(),
        "/proc/self/maps"=>b"410000000000-420000000000 r-xp 00000000 00:00 0   [guest]\n700000000000-720000000000 rw-p 00000000 00:00 0   [heap]\n".to_vec(),
        "/proc/self/auxv"=>[6u64,4096,17,100,8,0,11,1000,12,1000,13,1000,14,1000,16,0,26,0,23,0,0,0].into_iter().flat_map(u64::to_le_bytes).collect(),
        _=>{
            let (index,field)=path.strip_prefix("/sys/devices/system/cpu/cpu")?.split_once('/')?;
            index.parse::<u32>().ok()?;
            match field{"cpu_capacity"=>b"1024\n".to_vec(),"cpufreq/cpuinfo_max_freq"=>b"2400000\n".to_vec(),_=>return None}
        }
    };
    Some(Source::Text(Cursor::new(bytes)))
}
