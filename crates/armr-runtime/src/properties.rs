//! Narrow compatibility properties. Nominal API profile is not a device
//! identity, complete Android SDK implementation, security or integrity result.
pub(crate) const COMPAT_API_LEVEL: i32 = 35;
pub(crate) const COMPAT_RELEASE: &str = "15";
pub(crate) fn build_string(name: &str) -> Option<&'static str> {
    Some(match name {
        "MANUFACTURER" | "BRAND" | "MODEL" | "DEVICE" | "PRODUCT" | "HARDWARE" | "BOARD" | "ID"
        | "DISPLAY" => "ARMR",
        "BOOTLOADER" | "RADIO" | "SERIAL" | "HOST" | "USER" | "TYPE" | "TAGS" | "FINGERPRINT" => {
            "unknown"
        }
        _ => return None,
    })
}
use crate::call::{Call, Outcome};

fn value(name: &[u8]) -> &'static str {
    match name {
        b"ro.build.version.sdk" => "35",
        b"ro.build.version.release" => COMPAT_RELEASE,
        b"ro.build.version.codename" => "REL",
        b"ro.product.cpu.abi" | b"ro.product.cpu.abilist" | b"ro.product.cpu.abilist64" => {
            "arm64-v8a"
        }
        b"ro.product.brand" => build_string("BRAND").unwrap(),
        b"ro.product.device" => build_string("DEVICE").unwrap(),
        b"ro.product.manufacturer" => build_string("MANUFACTURER").unwrap(),
        b"ro.product.model" => build_string("MODEL").unwrap(),
        b"ro.product.name" => build_string("PRODUCT").unwrap(),
        b"ro.product.board" => build_string("BOARD").unwrap(),
        b"ro.hardware" => build_string("HARDWARE").unwrap(),
        // No actual Android boot/security/signature/fingerprint property.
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
