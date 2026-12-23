use std::fmt::{self, Debug, Display, Formatter};

/// A C# `char`: one UTF-16 code unit
///
/// This is not a Rust [`char`], which is twice as large and can't be a
/// surrogate. A code point outside of the basic multilingual plane takes two
/// of these.
#[repr(transparent)]
#[derive(Clone, Copy, Default, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Il2CppChar(pub u16);

crate::unsafe_impl_value_type!(in crate for Il2CppChar => System.Char);

/// The code unit is part of a surrogate pair, and has no [`char`] of its own
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
#[error("{0:#06x} is part of a surrogate pair")]
pub struct SurrogateError(u16);

/// The [`char`] needs more than one UTF-16 code unit
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
#[error("{0:?} takes more than one UTF-16 code unit")]
pub struct SupplementaryCharError(char);

impl From<u16> for Il2CppChar {
    fn from(unit: u16) -> Self {
        Self(unit)
    }
}

impl From<Il2CppChar> for u16 {
    fn from(c: Il2CppChar) -> Self {
        c.0
    }
}

impl TryFrom<char> for Il2CppChar {
    type Error = SupplementaryCharError;

    fn try_from(c: char) -> Result<Self, Self::Error> {
        u16::try_from(u32::from(c))
            .map(Self)
            .map_err(|_not_bmp| SupplementaryCharError(c))
    }
}

impl TryFrom<Il2CppChar> for char {
    type Error = SurrogateError;

    fn try_from(c: Il2CppChar) -> Result<Self, Self::Error> {
        Self::from_u32(u32::from(c.0)).ok_or(SurrogateError(c.0))
    }
}

impl PartialEq<char> for Il2CppChar {
    fn eq(&self, other: &char) -> bool {
        u32::from(self.0) == u32::from(*other)
    }
}

impl Debug for Il2CppChar {
    fn fmt(&self, f: &mut Formatter<'_>) -> fmt::Result {
        match char::try_from(*self) {
            Ok(c) => Debug::fmt(&c, f),
            Err(_) => write!(f, "'\\u{{{:x}}}'", self.0),
        }
    }
}

/// Half of a surrogate pair is shown as the
/// [replacement character](char::REPLACEMENT_CHARACTER)
impl Display for Il2CppChar {
    fn fmt(&self, f: &mut Formatter<'_>) -> fmt::Result {
        Display::fmt(
            &char::try_from(*self).unwrap_or(char::REPLACEMENT_CHARACTER),
            f,
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn is_as_large_as_a_csharp_char() {
        assert_eq!(size_of::<Il2CppChar>(), 2);
        assert_eq!(align_of::<Il2CppChar>(), 2);
    }

    #[test]
    fn converts_only_single_code_units() {
        let e = Il2CppChar::try_from('é').unwrap();
        assert_eq!(e, 'é');
        assert_eq!(char::try_from(e), Ok('é'));
        assert_eq!(
            Il2CppChar::try_from('🎵'),
            Err(SupplementaryCharError('🎵'))
        );
        assert_eq!(
            char::try_from(Il2CppChar(0xd83c)),
            Err(SurrogateError(0xd83c))
        );
    }

    #[test]
    fn formats_like_a_char() {
        assert_eq!(format!("{0} {0:?}", Il2CppChar(0x61)), "a 'a'");
        assert_eq!(
            format!("{0} {0:?}", Il2CppChar(0xd83c)),
            "\u{fffd} '\\u{d83c}'"
        );
    }
}
