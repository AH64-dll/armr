//! IntentFilter action metadata owned by Java object identity. No Android
//! broadcast registration/notification service is implied by local actions.
use super::{
    dispatch::{Call, Reply},
    payload::Store,
};
use armr_jni::text::JavaString;
use std::collections::HashMap;

#[derive(Default)]
pub(crate) struct Filters {
    actions: HashMap<u64, Vec<Vec<u8>>>,
}
impl Filters {
    pub(crate) fn discard(&mut self, identity: u64) {
        self.actions.remove(&identity);
    }
    fn values(&self, identity: u64) -> &[Vec<u8>] {
        self.actions.get(&identity).map_or(&[], Vec::as_slice)
    }
    fn add(&mut self, identity: u64, action: Vec<u8>) -> bool {
        if self.values(identity).contains(&action) {
            return true;
        }
        // Bounded bookkeeping; preserve the prior set if allocation fails.
        if self.values(identity).len() >= 4096
            || self
                .values(identity)
                .iter()
                .map(Vec::len)
                .sum::<usize>()
                .saturating_add(action.len())
                > 4 * 1024 * 1024
            || self.actions.try_reserve(1).is_err()
        {
            return false;
        }
        let actions = self.actions.entry(identity).or_default();
        if actions.try_reserve(1).is_err() {
            return false;
        }
        actions.push(action);
        true
    }
}

type Result<T> = std::result::Result<T, &'static str>;

pub(crate) fn add(
    store: &mut Store,
    locals: &super::locals::Locals,
    thread: u64,
    receiver: u64,
    action: u64,
) -> Result<Reply> {
    let call = Call {
        store,
        locals,
        thread,
        files: None,
        receiver,
        args: 0,
    };
    let id = call.object(receiver)?.identity;
    if action == 0 {
        return Ok(Reply::Throw(
            "java/lang/NullPointerException",
            "Null IntentFilter action",
        ));
    }
    let value = JavaString::from_storage(call.string(action)?)
        .map_err(|_| "invalid Java action text")?
        .modified_utf8();
    Ok(if store.intent_filters.add(id, value) {
        Reply::Bits(0)
    } else {
        Reply::Throw(
            "java/lang/OutOfMemoryError",
            "IntentFilter action storage unavailable",
        )
    })
}

pub(super) fn query(
    call: &Call<'_>,
    kind: u32,
    name: &str,
    sig: &str,
    arg: impl Fn(usize) -> Result<u64>,
) -> Result<Reply> {
    let actions = call
        .store
        .intent_filters
        .values(call.object(call.receiver)?.identity);
    Ok(match (kind, name, sig) {
        (1, "countActions", "()I") => Reply::Bits(actions.len() as u64),
        (3, "hasAction", "(Ljava/lang/String;)Z") => {
            let handle = arg(0)?;
            let present = handle != 0
                && actions.contains(
                    &JavaString::from_storage(call.string(handle)?)
                        .map_err(|_| "invalid Java action text")?
                        .modified_utf8(),
                );
            Reply::Bits(present.into())
        }
        (0, "getAction", "(I)Ljava/lang/String;") => actions.get(arg(0)? as u32 as usize).map_or(
            Reply::Throw(
                "java/lang/IndexOutOfBoundsException",
                "IntentFilter action index",
            ),
            |v| Reply::String(v.clone()),
        ),
        _ => Reply::Unmatched,
    })
}
