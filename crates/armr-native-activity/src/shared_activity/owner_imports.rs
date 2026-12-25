//! One distinct primary-only media/input RX import domain. Worker runtime
//! recognizes neither this trap nor its name table, so cannot invoke host GL.
use crate::Media;
use armr_bionic::imports::Imports;
use armr_memory::{AddressSpace, MappingKey, Permissions};
use std::collections::BTreeSet;
const BASE: u64 = 0x2100_0000;
pub(super) const TRAP: u32 = 0xfec0;
const SVC: u32 = 0xd4000001 | (TRAP << 5);
const RET: u32 = 0xd65f03c0;
pub(super) struct OwnerImports {
    names: Vec<&'static str>,
    media: Vec<&'static str>,
    key: Option<MappingKey>,
}
impl OwnerImports {
    pub(super) fn new(media: &impl Media, imports: &Imports) -> Result<Self, String> {
        let mut names = armr_input::guest::IMPORTS.to_vec();
        let media_names = media.imports().to_vec();
        names.extend_from_slice(&media_names);
        if names.is_empty()
            || names.len() > 256
            || names
                .iter()
                .any(|n| n.is_empty() || imports.resolve(n.as_bytes()).is_some())
            || names.iter().collect::<BTreeSet<_>>().len() != names.len()
        {
            return Err("duplicate or invalid primary media import".into());
        }
        Ok(Self {
            names,
            media: media_names,
            key: None,
        })
    }
    fn len(&self) -> usize {
        self.names.len() * 8
    }
    pub(super) fn resolve(&self, name: &[u8]) -> Option<u64> {
        self.names
            .iter()
            .position(|n| n.as_bytes() == name)
            .map(|i| BASE + 8 * i as u64)
    }
    pub(super) fn map(
        &mut self,
        m: &mut AddressSpace,
        media: &mut impl Media,
    ) -> Result<(), String> {
        if self.key.is_some() {
            return Err("already installed".into());
        }
        let code = [SVC.to_le_bytes(), RET.to_le_bytes()]
            .concat()
            .repeat(self.names.len());
        m.map(BASE, code.len(), Permissions::RX, &code)
            .map_err(super::err)?;
        self.key = Some(m.mapping_key(BASE, code.len()).map_err(super::err)?);
        let entries: Vec<_> = self
            .media
            .iter()
            .map(|n| (*n, self.resolve(n.as_bytes()).expect("mapped media")))
            .collect();
        media.bind_imports(&entries).map_err(super::err)
    }
    pub(super) fn check(&self, m: &AddressSpace, post_pc: u64) -> Option<&'static str> {
        let offset = post_pc.checked_sub(BASE + 4)?;
        if offset % 8 != 0
            || offset >= self.len() as u64
            || !self.key.as_ref()?.matches(m, BASE, self.len())
            || m.permissions(BASE, self.len()) != Ok(Permissions::RX)
            || m.instruction(post_pc - 4) != Ok(SVC)
            || m.instruction(post_pc) != Ok(RET)
        {
            return None;
        }
        self.names.get((offset / 8) as usize).copied()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Fault;
    use armr_bionic::imports::ImportBuilder;
    use armr_cpu::owned::Registers;
    struct M(&'static [&'static str], Vec<(&'static str, u64)>);
    impl Media for M {
        fn imports(&self) -> &'static [&'static str] {
            self.0
        }
        fn bind_imports(&mut self, entries: &[(&'static str, u64)]) -> Result<(), Fault> {
            self.1 = entries.to_vec();
            Ok(())
        }
        fn call(&mut self, _: &str, _: &mut Registers, _: &mut AddressSpace) -> Result<(), Fault> {
            Err(Fault::InvalidMedia)
        }
    }
    #[test]
    fn only_exact_immutable_owner_domain_accepts_media() {
        let mut b = ImportBuilder::new(0x2000_0000).unwrap();
        b.register("read").unwrap();
        let imports = b.seal().unwrap();
        assert!(OwnerImports::new(&M(&["read"], vec![]), &imports).is_err());
        assert!(OwnerImports::new(&M(&["ALooper_forThread"], vec![]), &imports).is_err());
        let mut media = M(&["glFixture"], vec![]);
        let mut table = OwnerImports::new(&media, &imports).unwrap();
        let mut m = AddressSpace::new(1 << 20, 8);
        table.map(&mut m, &mut media).unwrap();
        let a = table.resolve(b"glFixture").unwrap();
        assert_eq!(media.1, [("glFixture", a)]);
        assert_eq!(table.check(&m, a + 4), Some("glFixture"));
        assert_eq!(table.check(&m, a), None);
        assert_eq!(table.check(&m, a + 8), None);
        m.map(
            0x2300_0000,
            8,
            Permissions::RX,
            &[SVC.to_le_bytes(), RET.to_le_bytes()].concat(),
        )
        .unwrap();
        assert_eq!(table.check(&m, 0x2300_0004), None);
        let image = [SVC.to_le_bytes(), RET.to_le_bytes()]
            .concat()
            .repeat(table.names.len());
        m.unmap(BASE).unwrap();
        m.map(BASE, image.len(), Permissions::RX, &image).unwrap();
        assert_eq!(table.check(&m, a + 4), None);
    }
}
