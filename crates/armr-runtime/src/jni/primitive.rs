//! A JNI primitive kind is not a width. The three historical C ABI tokens
//! stay 1/4/8; other kinds use their distinct JVM descriptor byte.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) enum Element {
    Boolean,
    Byte,
    Char,
    Short,
    Int,
    Long,
    Float,
    Double,
}
impl Element {
    pub(super) fn decode(tag: usize) -> Option<Self> {
        use Element::*;
        const BOOLEAN: usize = b'Z' as usize;
        const CHAR: usize = b'C' as usize;
        const SHORT: usize = b'S' as usize;
        const FLOAT: usize = b'F' as usize;
        const DOUBLE: usize = b'D' as usize;
        Some(match tag {
            1 => Byte,
            4 => Int,
            8 => Long,
            BOOLEAN => Boolean,
            CHAR => Char,
            SHORT => Short,
            FLOAT => Float,
            DOUBLE => Double,
            _ => return None,
        })
    }
    pub(super) fn width(self) -> usize {
        use Element::*;
        match self {
            Byte | Boolean => 1,
            Char | Short => 2,
            Int | Float => 4,
            Long | Double => 8,
        }
    }
    pub(super) fn signature(self) -> &'static str {
        use Element::*;
        match self {
            Boolean => "[Z",
            Byte => "[B",
            Char => "[C",
            Short => "[S",
            Int => "[I",
            Long => "[J",
            Float => "[F",
            Double => "[D",
        }
    }
    pub(super) fn normalize(self, bytes: &mut [u8]) {
        if self == Self::Boolean {
            for b in bytes {
                *b = u8::from(*b != 0);
            }
        }
    }
}
