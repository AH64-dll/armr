//! Bounded backwards scan for the instruction that supplied an indirect
//! branch target or the first argument. Used only on fault paths.
use super::{instruction, Report};
use std::fmt::Write;

fn detail(w: u32) -> String {
    let dest = w & 31;
    let base = (w >> 5) & 31;
    match w {
        _ if w & 0xffe0_ffe0 == 0xaa00_03e0 => format!("move-x{dest}-from-x{}", (w >> 16) & 31),
        _ if w & 0xffc0_0000 == 0xf940_0000 => format!("load-x{dest}-from-x{base}"),
        _ if w & 0xffc0_0000 == 0xf900_0000 => format!("store-x{dest}-to-x{base}"),
        _ if w & 0xff00_0000 == 0x9100_0000 => {
            let imm = ((w >> 10) & 4095) << (((w >> 22) & 1) * 12);
            format!("add-x{dest}-from-x{base}-immediate{imm}")
        }
        _ if w & 0xff00_0000 == 0xd100_0000 => format!("sub-x{dest}-from-x{base}"),
        _ => instruction(w).into(),
    }
}
fn call_target(pc: u64, w: u32) -> u64 {
    let displacement = ((w << 6) as i32 >> 4) as i64;
    pc.wrapping_add_signed(displacement)
}
impl Report<'_> {
    fn opcode(&self, lr: u64, distance: u64) -> Option<u32> {
        self.module(lr.checked_sub(distance)?, true)
            .map(u32::from_le_bytes)
    }
    pub(super) fn branch(&self, lr: u64) -> String {
        if lr < 4 {
            return "return-address-invalid".into();
        }
        let Some(w) = self.opcode(lr, 4) else {
            return "link-predecessor-unavailable".into();
        };
        if w & 0xffff_fc1f != 0xd63f_0000 {
            return format!("link-predecessor-{}", instruction(w));
        }
        let source = (w >> 5) & 31;
        let previous = self
            .opcode(lr, 8)
            .map(detail)
            .unwrap_or_else(|| "unavailable".into());
        let value = self.regs.x.get(source as usize).copied().unwrap_or(0);
        format!(
            "blr-x{source}-live-{}-previous-{previous}-producer-{}",
            self.classify(value, true),
            self.producer(lr, source)
        )
    }
    pub(super) fn producer(&self, lr: u64, mut target: u32) -> String {
        if lr < 8 {
            return "return-address-invalid".into();
        }
        let mut chain = String::new();
        for back in (8..=80).step_by(4) {
            let Some(w) = self.opcode(lr, back) else {
                return "code-unavailable".into();
            };
            if w & 31 == target {
                let origin = match w {
                    _ if w & 0xffe0_ffe0 == 0xaa00_03e0 => {
                        target = (w >> 16) & 31;
                        let _ = write!(chain, "move-x{target}<-");
                        if target == 31 {
                            return chain + "zero-register";
                        }
                        continue;
                    }
                    _ if w & 0xffc0_0000 == 0xf940_0000 => {
                        let base = ((w >> 5) & 31) as usize;
                        let offset = u64::from((w >> 10) & 4095) * 8;
                        let value = self.regs.x.get(base).copied().unwrap_or(self.regs.sp);
                        let _ = write!(
                            chain,
                            "load-unsigned-from-x{base}-offset{offset}-back{back}"
                        );
                        let Some(field) = value.checked_add(offset).and_then(|a| {
                            self.word(a)
                                .or_else(|| self.module(a, false).map(u64::from_le_bytes))
                        }) else {
                            return chain + "-address-invalid";
                        };
                        return format!(
                            "{chain}-base-{}-current-field-{}",
                            self.classify(value, true),
                            if field == 0 { "null" } else { "nonnull" }
                        );
                    }
                    _ if w & 0xffe0_0000 == 0xf840_0000 => "load-indexed-field",
                    _ if w & 0xff00_0000 == 0x9100_0000 => "add-immediate",
                    _ if w & 0xff00_0000 == 0xd100_0000 => "sub-immediate",
                    _ if w & 0x9f00_0000 == 0x1000_0000 => "address-immediate",
                    _ if w & 0xff00_0000 == 0x5800_0000 => "load-literal",
                    _ if w & 0x7f80_0000 == 0x5280_0000 => "move-immediate",
                    _ => "",
                };
                if !origin.is_empty() {
                    return chain + origin;
                }
            }
            if target <= 17 && w & 0xfc00_0000 == 0x9400_0000 {
                let function = call_target(lr - back, w);
                return if target == 0 {
                    format!("{chain}function-return-target{function:#x}")
                } else {
                    format!("{chain}call-clobbered-x{target}-after-target{function:#x}")
                };
            }
            if target <= 17 && w & 0xffff_fc1f == 0xd63f_0000 {
                return chain + "indirect-function-return";
            }
        }
        if chain.is_empty() {
            "unclassified".into()
        } else {
            chain + "origin-unclassified"
        }
    }
}
#[test]
fn signed_branch_and_shifted_immediate() {
    assert_eq!(call_target(0x1000, 0x97ff_ffff), 0xffc);
    assert_eq!(call_target(0x1000, 0x9400_0003), 0x100c);
    assert_eq!(detail(0x9140_0420), "add-x0-from-x1-immediate4096");
}
