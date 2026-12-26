//! Android system properties: the few a game asks for.
use crate::call::{Call, Outcome};

fn value(name: &[u8]) -> &'static str {
    match name {
        b"ro.build.version.sdk" => "35",
        b"ro.build.version.release" => "15",
        b"ro.build.version.codename" => "REL",
        b"ro.product.cpu.abi" | b"ro.product.cpu.abilist" | b"ro.product.cpu.abilist64" => {
            "arm64-v8a"
        }
        b"ro.debuggable" => "0",
        b"ro.secure" => "1",
        b"ro.product.brand"
        | b"ro.product.device"
        | b"ro.product.manufacturer"
        | b"ro.product.model" => "ARMR",
        // Android returns an empty value for a property that is not set.
        _ => "",
    }
}
pub fn get(c: &mut Call) -> Outcome {
    let name = c
        .host
        .string(c.x(0), 128)
        .ok_or("system property name is unreadable or exceeds its bound")?;
    if name.is_empty() {
        return Err("system property name is empty".into());
    }
    let value = value(&name);
    let text = [value.as_bytes(), b"\0"].concat();
    if c.x(1) == 0 || !c.host.write(c.x(1), &text) {
        return Err("system property output buffer is invalid".into());
    }
    c.ret(value.len() as u64)
}
