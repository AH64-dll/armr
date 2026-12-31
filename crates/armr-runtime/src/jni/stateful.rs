//! Mutable, VM-locked resource dispatch. No JNI object, Java monitor, or
//! native address is shared between runtime instances.
use super::{
    arrays::{Arrays, Memory},
    dispatch::Reply,
    locals::Locals,
    members::Member,
    payload::Store,
};
use crate::{files::Files, heap::Heap};
pub(crate) struct Session<'a, M> {
    pub store: &'a mut Store,
    pub locals: &'a mut Locals,
    pub arrays: &'a mut Arrays,
    pub heap: &'a Heap,
    pub mem: &'a M,
    pub files: Option<&'a Files>,
    pub method: u64,
    pub receiver: u64,
    pub args: u64,
    pub thread: u64,
}
impl<M: Memory> Session<'_, M> {
    pub fn run(&mut self, m: &Member, kind: u32) -> Result<Reply, &'static str> {
        let (mem, args) = (self.mem, self.args);
        self.run_with_args(m, kind, |i| super::dispatch::argument(mem, args, i))
    }

    pub(crate) fn run_with_args(
        &mut self,
        m: &Member,
        kind: u32,
        arg: impl Fn(usize) -> Result<u64, &'static str>,
    ) -> Result<Reply, &'static str> {
        let class = super::reference::normalize(std::str::from_utf8(&m.class_name).unwrap_or(""));
        if super::audio_track::is_class(class) {
            return self.audio_model(m, kind, class, arg);
        }
        if super::direct::is_buffer(class) {
            return self.buffer(m, kind, class, arg);
        }
        self.asset(m, kind, arg)
    }
}
