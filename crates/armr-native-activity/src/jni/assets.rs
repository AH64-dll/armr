//! One native-backed Context method. Class or token alone grants no authority.
use super::{fault, Fault};
use armr_jni::{
    abi::ReadGuest,
    vm::{Env, Ref, RefKind, ThreadKey, Vm},
};
pub(super) const NAME: &str = "android/content/res/AssetManager";
pub(super) const DECLARING: &[&str] = &[
    "android/app/NativeActivity",
    "android/app/Activity",
    "android/view/ContextThemeWrapper",
    "android/content/ContextWrapper",
    "android/content/Context",
];
#[derive(Default)]
pub(super) struct Binding {
    method: Option<u64>,
    manager: Option<Ref>,
}
fn field(mem: &impl ReadGuest, addr: u64) -> Result<String, Fault> {
    if addr == 0 {
        return Err(fault());
    }
    let mut v = vec![];
    let mut b = [0];
    for i in 0..256 {
        if !mem.read(addr.checked_add(i).ok_or_else(fault)?, &mut b) {
            return Err(fault());
        }
        if b[0] == 0 {
            return String::from_utf8(v).map_err(|_| fault());
        }
        v.push(b[0]);
    }
    Err(fault())
}
impl Binding {
    pub(super) fn call(
        &mut self,
        vm: &mut Vm,
        caller: (ThreadKey, Env),
        activity: Option<Ref>,
        slot: u16,
        raw: [u64; 3],
        mem: &impl ReadGuest,
    ) -> Result<Option<u64>, Fault> {
        let (t, e) = caller;
        if slot == 33 {
            let cls = vm
                .class_name(t, e, Ref::from_raw(raw[0]))
                .map_err(|_| fault())?;
            if !DECLARING.contains(&cls) {
                return Ok(None);
            }
            if field(mem, raw[1])? != "getAssets"
                || field(mem, raw[2])? != "()Landroid/content/res/AssetManager;"
            {
                vm.throw_new(t, e, "java/lang/NoSuchMethodError")
                    .map_err(|_| fault())?;
                return Ok(Some(0));
            }
            let id = if let Some(id) = self.method {
                id
            } else {
                let id = armr_jni::methods::new_host_method_id().map_err(|_| fault())?;
                self.method = Some(id);
                id
            };
            return Ok(Some(id));
        }
        if !matches!(slot, 34..=36) || self.method != Some(raw[1]) {
            return Ok(None);
        }
        let live = activity.ok_or(Fault::Ownership)?;
        if !vm
            .same(t, e, live, Ref::from_raw(raw[0]))
            .map_err(|_| Fault::Ownership)?
        {
            return Err(Fault::Ownership);
        }
        let g = if let Some(g) = self.manager {
            g
        } else {
            let l = vm.create_instance(t, e, NAME).map_err(|_| fault())?;
            let g = vm.new_global(t, e, l);
            vm.delete(t, e, l, RefKind::Local).map_err(|_| fault())?;
            let g = g.map_err(|_| fault())?;
            self.manager = Some(g);
            g
        };
        vm.new_local(t, e, g)
            .map(|r| Some(r.raw()))
            .map_err(|_| fault())
    }
    pub(super) fn check(&self, vm: &Vm, t: ThreadKey, e: Env, obj: Ref) -> Result<(), Fault> {
        let g = self.manager.ok_or(Fault::Ownership)?;
        if obj == Ref::NULL
            || !vm.same(t, e, g, obj).map_err(|_| Fault::Ownership)?
            || vm.object_type(t, e, obj).map_err(|_| Fault::Ownership)? != NAME
        {
            return Err(Fault::Ownership);
        }
        Ok(())
    }
    pub(super) fn retire(&mut self, vm: &mut Vm, t: ThreadKey, e: Env) -> Result<(), Fault> {
        if let Some(g) = self.manager {
            vm.delete(t, e, g, RefKind::Global).map_err(|_| fault())?;
            self.manager = None
        }
        Ok(())
    }
    pub(super) fn borrowed(&self, r: u64) -> bool {
        self.manager.is_some_and(|g| g.raw() == r)
    }
}
