//! Native bridge for the shared, guest-address-free Android OpenSL policy.
use armr_audio::iid::{kind, negotiate, Request, TABLE};
const INVALID: u32 = 2;
#[repr(C)]
struct Definition {
    symbol: [u8; 48],
    uuid: [u8; 16],
}
#[no_mangle]
extern "C" fn armr_sl_iid_count_v1() -> u32 {
    TABLE.len() as u32
}
#[no_mangle]
extern "C" fn armr_sl_iid_definition_v1(index: u32, out: &mut Definition) -> u32 {
    let Some(e) = TABLE.get(index as usize) else {
        return INVALID;
    };
    out.symbol = [0; 48];
    out.symbol[..e.name.len()].copy_from_slice(e.name.as_bytes());
    out.uuid = e.uuid;
    0
}
#[no_mangle]
extern "C" fn armr_sl_iid_kind_v1(id: &[u8; 16]) -> u32 {
    kind(id)
}
#[no_mangle]
extern "C" fn armr_sl_negotiate_v1(
    target: u32,
    data: *const Request,
    count: usize,
    out: &mut u32,
) -> u32 {
    *out = 0;
    if count > 16 || (count != 0 && data.is_null()) {
        return INVALID;
    }
    // The host copies guest memory into a bounded native array before this call.
    let req = if count == 0 {
        &[]
    } else {
        unsafe { std::slice::from_raw_parts(data, count) }
    };
    match negotiate(target, req) {
        Ok(f) => {
            *out = f;
            0
        }
        Err(rc) => rc,
    }
}
