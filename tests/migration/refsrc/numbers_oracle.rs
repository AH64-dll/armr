// Independent QA adapter: invoke actual Rust bionic service with an inert owned string.
use armr_bionic::{GuestSlice, Services};
use armr_platform::SystemClocks;
use std::io::{self, BufRead};

fn main() {
    let s = Services::new(SystemClocks);
    let t = s.threads.lock().unwrap().attach().unwrap();
    for raw in io::stdin().lock().lines() {
        let row=raw.unwrap();
        let mut cells=row.split_whitespace();
        let name=cells.next().unwrap();
        let base=cells.next().unwrap().parse::<u64>().unwrap();
        let data=cells.next().unwrap().as_bytes().chunks_exact(2).map(|v| {
            u8::from_str_radix(std::str::from_utf8(v).unwrap(),16).unwrap()
        }).collect::<Vec<_>>();
        assert!(data.len()<=512);
        let mut mem=[0u8; 1024];
        mem[..data.len()].copy_from_slice(&data);
        let mut view=GuestSlice{base:0x1000,data:&mut mem,writable:true};
        let r=s.call(t,name,[0x1000,0x1300,base,0,0,0],&mut view).unwrap();
        let end=u64::from_le_bytes(mem[768..776].try_into().unwrap())-0x1000;
        println!("{} {} {}",r.x0,r.set_errno.map_or(0,|v|v.0),end);
    }
}
