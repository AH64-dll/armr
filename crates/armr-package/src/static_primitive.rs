//! Strict, bounded signatures and values for app-owned static native
//! primitive bridges. This vocabulary grants no library-load or call trust.

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StaticPrimitiveType {
    Int,
    Long,
    Void,
}

impl StaticPrimitiveType {
    /// DEX argument register words; `Void` is result-only.
    pub fn words(self) -> usize {
        match self {
            Self::Int => 1,
            Self::Long => 2,
            Self::Void => 0,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StaticPrimitiveSignature {
    pub params: Vec<StaticPrimitiveType>,
    pub result: StaticPrimitiveType,
}

impl StaticPrimitiveSignature {
    /// Number of DEX argument words, not result words.
    pub fn words(&self) -> usize {
        self.params.iter().map(|ty| ty.words()).sum()
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StaticPrimitiveValue {
    Int(i32),
    Long(i64),
}

impl StaticPrimitiveValue {
    pub fn kind(&self) -> StaticPrimitiveType {
        match self {
            Self::Int(_) => StaticPrimitiveType::Int,
            Self::Long(_) => StaticPrimitiveType::Long,
        }
    }
}

const MAX_ARGUMENT_WORDS: usize = 5;

/// Accepts only canonical `(I/J...)I|J|V` with at most five DEX argument
/// register words. `J` consumes two words; result words are not arguments.
/// Malformed, non-integer, and over-budget descriptors are refused.
pub fn static_primitive_signature(s: &str) -> Option<StaticPrimitiveSignature> {
    let bytes = s.as_bytes();
    if bytes.first() != Some(&b'(') {
        return None;
    }
    let (mut params, mut words, mut at) = (Vec::new(), 0usize, 1usize);
    loop {
        match *bytes.get(at)? {
            b')' => {
                at += 1;
                break;
            }
            b'I' => params.push(StaticPrimitiveType::Int),
            b'J' => params.push(StaticPrimitiveType::Long),
            _ => return None,
        }
        words = words.checked_add(params.last()?.words())?;
        if words > MAX_ARGUMENT_WORDS {
            return None;
        }
        at += 1;
    }
    let result = match *bytes.get(at)? {
        b'I' => StaticPrimitiveType::Int,
        b'J' => StaticPrimitiveType::Long,
        b'V' => StaticPrimitiveType::Void,
        _ => return None,
    };
    (bytes.len() == at + 1).then_some(StaticPrimitiveSignature { params, result })
}

#[cfg(test)]
mod tests {
    use super::*;
    use StaticPrimitiveType::{Int, Long, Void};

    #[test]
    fn parses_only_canonical_bounded_integer_descriptors() {
        let parsed = |s| static_primitive_signature(s);
        let sig = |params, result| Some(StaticPrimitiveSignature { params, result });
        assert_eq!(parsed("()V"), sig(vec![], Void));
        assert_eq!(parsed("()J"), sig(vec![], Long));
        assert_eq!(parsed("(I)I"), sig(vec![Int], Int));
        assert_eq!(parsed("(J)V"), sig(vec![Long], Void));
        assert_eq!(parsed("(J)J"), sig(vec![Long], Long));
        assert_eq!(parsed("(IJ)J"), sig(vec![Int, Long], Long));
        assert_eq!(parsed("(JIII)I"), sig(vec![Long, Int, Int, Int], Int));
        assert_eq!(parsed("(IIIII)V"), sig(vec![Int; 5], Void));
    }

    #[test]
    fn refuses_malformed_non_integer_and_over_budget_descriptors() {
        for descriptor in [
            "",
            "I",
            "()",
            "(I",
            "I)I",
            "()II",
            "(I)Ix",
            " ()I",
            "() V",
            "(I I)I",
            "(V)V",
            "(F)I",
            "(D)J",
            "(Z)I",
            "(B)I",
            "(C)I",
            "(S)I",
            "([I)I",
            "(Ljava/lang/String;)I",
            "(I)Ljava/lang/Object;",
            "(I)Z",
            "(I)F",
            "(I)D",
            "(JJJ)I",
            "(JJJ)V",
            "(IIIIII)V",
            "(JIIIII)V",
        ] {
            assert_eq!(
                static_primitive_signature(descriptor),
                None,
                "{descriptor:?}"
            );
        }
    }

    #[test]
    fn type_words_and_value_kinds_are_exact() {
        assert_eq!((Int.words(), Long.words(), Void.words()), (1, 2, 0));
        assert_eq!(StaticPrimitiveValue::Int(i32::MIN).kind(), Int);
        assert_eq!(StaticPrimitiveValue::Long(i64::MIN).kind(), Long);
    }
}
