//! Explicit scoped Context/AssetManager/InputStream methods. Class or method
//! token alone grants no authority. Bytes are the authenticated immutable
//! session asset catalog, never ambient host paths.
use super::{fault, Fault};
use armr_bionic::{Errno, Services};
use armr_jni::{
    abi::{method_signature, read_jvalues, read_varargs, ReadGuest},
    vm::{AssetError, AssetOp, AssetSession, Env, Ref, RefKind, ThreadKey, Vm},
};
pub(super) const NAME: &str = "android/content/res/AssetManager";
pub(super) const STREAM: &str = "java/io/InputStream";
pub(super) const DECLARING: &[&str] = &[
    "android/app/NativeActivity",
    "android/app/Activity",
    "android/view/ContextThemeWrapper",
    "android/content/ContextWrapper",
    "android/content/Context",
];
#[derive(Clone, Copy)]
enum Method {
    GetAssets,
    Open,
    Available,
    Read,
    ReadArray,
    ReadRegion,
    Close,
    Skip,
}
impl Method {
    const ALL: [Self; 8] = [
        Self::GetAssets,
        Self::Open,
        Self::Available,
        Self::Read,
        Self::ReadArray,
        Self::ReadRegion,
        Self::Close,
        Self::Skip,
    ];
    fn matches_class(self, c: &str) -> bool {
        match self {
            Self::GetAssets => DECLARING.contains(&c),
            Self::Open => c == NAME,
            _ => c == STREAM,
        }
    }
    fn name(self) -> &'static str {
        match self {
            Self::GetAssets => "getAssets",
            Self::Open => "open",
            Self::Available => "available",
            Self::Read | Self::ReadArray | Self::ReadRegion => "read",
            Self::Close => "close",
            Self::Skip => "skip",
        }
    }
    fn signature(self) -> &'static str {
        match self {
            Self::GetAssets => "()Landroid/content/res/AssetManager;",
            Self::Open => "(Ljava/lang/String;)Ljava/io/InputStream;",
            Self::Available | Self::Read => "()I",
            Self::ReadArray => "([B)I",
            Self::ReadRegion => "([BII)I",
            Self::Close => "()V",
            Self::Skip => "(J)J",
        }
    }
    fn base(self) -> u16 {
        match self {
            Self::GetAssets | Self::Open => 34,
            Self::Available | Self::Read | Self::ReadArray | Self::ReadRegion => 49,
            Self::Skip => 52,
            Self::Close => 61,
        }
    }
}
#[derive(Default)]
pub(super) struct Binding {
    methods: [Option<u64>; 8],
    manager: Option<Ref>,
    owner: Option<AssetSession>,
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
pub(super) struct Call {
    pub(super) slot: u16,
    pub(super) raw: [u64; 5],
}
impl Binding {
    pub(super) fn call(
        &mut self,
        vm: &mut Vm,
        caller: (ThreadKey, Env),
        activity: Option<Ref>,
        call: Call,
        mem: &impl ReadGuest,
        services: &Services<armr_platform::SystemClocks>,
    ) -> Result<Option<u64>, Fault> {
        let (t, e) = caller;
        let Call { slot, raw } = call;
        if slot == 33 {
            let cls = vm
                .class_name(t, e, Ref::from_raw(raw[0]))
                .map_err(|_| fault())?;
            if !Method::ALL.iter().any(|m| m.matches_class(cls)) {
                return Ok(None);
            }
            let name = field(mem, raw[1])?;
            let sig = field(mem, raw[2])?;
            let Some(method) = Method::ALL
                .into_iter()
                .find(|m| m.matches_class(cls) && m.name() == name && m.signature() == sig)
            else {
                vm.throw_new(t, e, "java/lang/NoSuchMethodError")
                    .map_err(|_| fault())?;
                return Ok(Some(0));
            };
            let item = &mut self.methods[method as usize];
            let id = if let Some(id) = *item {
                id
            } else {
                let id = armr_jni::methods::new_host_method_id().map_err(|_| fault())?;
                *item = Some(id);
                id
            };
            return Ok(Some(id));
        }
        let Some(method) = Method::ALL
            .into_iter()
            .find(|m| self.methods[*m as usize] == Some(raw[1]))
        else {
            return Ok(None);
        };
        let Some(variant) = slot.checked_sub(method.base()).filter(|v| *v < 3) else {
            return Err(Fault::Service("wrong typed asset Java method call"));
        };
        if vm.exception(t, e).map_err(|_| fault())?.is_some() {
            return Err(Fault::Service("asset Java call with pending exception"));
        }
        let receiver = Ref::from_raw(raw[0]);
        if matches!(method, Method::GetAssets) {
            let live = activity.ok_or(Fault::Ownership)?;
            if !vm
                .same(t, e, live, receiver)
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
                self.owner = Some(AssetSession::default());
                g
            };
            return vm
                .new_local(t, e, g)
                .map(|r| Some(r.raw()))
                .map_err(|_| fault());
        }
        activity.ok_or(Fault::Ownership)?;
        let owner = self.owner.as_ref().ok_or(Fault::Ownership)?;
        let sig = method_signature(method.signature(), false).map_err(|_| fault())?;
        let mut bits: [u64; 3] = raw[2..5].try_into().unwrap();
        if !sig.parameters.is_empty() && variant != 0 {
            let args = if variant == 1 {
                read_varargs(mem, raw[2], &sig)
            } else {
                read_jvalues(mem, raw[2], &sig)
            }
            .map_err(|_| Fault::Service("invalid typed asset Java arguments"))?;
            for (i, arg) in args.iter().enumerate() {
                bits[i] = arg.bits;
            }
        }
        if matches!(method, Method::Open) {
            self.check(vm, t, e, receiver)?;
            let name = Ref::from_raw(bits[0]);
            if name == Ref::NULL {
                vm.throw_new(t, e, "java/lang/NullPointerException")
                    .map_err(|_| fault())?;
                return Ok(Some(0));
            }
            // Decode UTF16 to scalar UTF8; invalid surrogates cannot become
            // paths. Native catalog rejects embedded NUL, traversal, absolute.
            let text = vm.string(t, e, name).map_err(|_| fault())?;
            let data = match String::from_utf16(text.units()) {
                Ok(n) => match services.read_bound_asset(n.as_bytes()) {
                    Ok(v) => v,
                    Err(Errno::ACCES) => None,
                    Err(_) => return Err(Fault::Service("asset catalog unavailable")),
                },
                Err(_) => None,
            };
            let Some(data) = data else {
                vm.throw_new(t, e, "java/io/FileNotFoundException")
                    .map_err(|_| fault())?;
                return Ok(Some(0));
            };
            return vm
                .new_asset_stream(caller, owner, data)
                .map(|r| Some(r.raw()))
                .map_err(|_| fault());
        }
        let op = match method {
            Method::Available => AssetOp::Available,
            Method::Read => AssetOp::Read,
            Method::ReadArray | Method::ReadRegion => AssetOp::ReadArray {
                target: Ref::from_raw(bits[0]),
                region: matches!(method, Method::ReadRegion)
                    .then_some((bits[1] as i32, bits[2] as i32)),
            },
            Method::Close => AssetOp::Close,
            Method::Skip => AssetOp::Skip(bits[0] as i64),
            _ => unreachable!(),
        };
        let result = match vm.asset_stream(caller, owner, receiver, op) {
            Ok(v) => v,
            Err(AssetError::Closed) => {
                vm.throw_new(t, e, "java/io/IOException")
                    .map_err(|_| fault())?;
                0
            }
            Err(AssetError::NullArray) => {
                vm.throw_new(t, e, "java/lang/NullPointerException")
                    .map_err(|_| fault())?;
                0
            }
            Err(AssetError::Bounds) => {
                vm.throw_new(t, e, "java/lang/IndexOutOfBoundsException")
                    .map_err(|_| fault())?;
                0
            }
            Err(AssetError::Ownership) => return Err(Fault::Ownership),
            Err(AssetError::Vm(_)) => return Err(fault()),
        };
        Ok(Some(if method.base() == 49 {
            result as u32 as u64
        } else {
            result as u64
        }))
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
        self.owner = None;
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
