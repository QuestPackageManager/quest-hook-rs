use std::convert::{Infallible, TryFrom};
use std::fmt;
use std::hash::{Hash, Hasher};
use std::ops::{Deref, DerefMut};
use std::str::FromStr;
use std::string::FromUtf16Error;

use crate::{Gc, Il2CppObject, WrapRaw, raw};

/// An il2cpp string
#[repr(transparent)]
pub struct Il2CppString(raw::Il2CppString);

impl Il2CppString {
    /// Creates a new string from a Rust string
    ///
    /// <https://github.com/QuestPackageManager/beatsaber-hook/blob/7632eb7bf2634dabbf3cade1df140e5d93f48845/src/stringw.cpp#L36-L42>
    pub fn new(s: impl AsRef<str>) -> Gc<Self> {
        let b = s.as_ref().as_bytes();
        let s = unsafe { raw::string_new_len(b.as_ptr().cast(), b.len() as _) };
        unsafe { Self::wrap_mut(s).into() }
    }

    /// Creates a new string from UTF-16 data, which can contain anything
    ///
    /// # Panics
    ///
    /// Panics if there are more than [`i32::MAX`] code units
    pub fn from_utf16(units: &[u16]) -> Gc<Self> {
        let len = i32::try_from(units.len()).expect("string is too long");
        // SAFETY: il2cpp copies the `len` code units
        unsafe { Self::wrap_mut(raw::string_new_utf16(units.as_ptr(), len)).into() }
    }

    /// Creates a new string of this one followed by `other`
    pub fn concat(&self, other: &Self) -> Gc<Self> {
        Self::from_utf16(&[self.as_utf16(), other.as_utf16()].concat())
    }

    /// Whether the string starts with `prefix`, comparing code units
    pub fn starts_with(&self, prefix: &str) -> bool {
        let mut units = self.as_utf16().iter().copied();
        prefix.encode_utf16().all(|unit| units.next() == Some(unit))
    }

    /// Whether the string ends with `suffix`, comparing code units
    pub fn ends_with(&self, suffix: &str) -> bool {
        let units = self.as_utf16();
        units
            .len()
            .checked_sub(suffix.encode_utf16().count())
            .is_some_and(|start| units[start..].iter().copied().eq(suffix.encode_utf16()))
    }

    /// Number of UTF-16 code units in the string, as C#'s `Length`
    pub fn len(&self) -> usize {
        self.as_utf16().len()
    }

    /// Whether the string is empty
    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    /// Converts the string to a Rust string, returning an error if its utf-16
    /// data is invalid
    ///
    /// <https://github.com/QuestPackageManager/beatsaber-hook/blob/7632eb7bf2634dabbf3cade1df140e5d93f48845/shared/stringw.hpp#L28-L31>
    pub fn to_string(&self) -> Result<String, FromUtf16Error> {
        String::from_utf16(self.as_utf16())
    }

    /// Converts the string to a Rust string, replacing any of its invalid data
    /// with the [replacement character
    /// (`U+FFFD`)](core::char::REPLACEMENT_CHARACTER)
    pub fn to_string_lossy(&self) -> String {
        String::from_utf16_lossy(self.as_utf16())
    }

    /// Returns the string's utf-16 data as a slice
    pub fn as_utf16(&self) -> &[u16] {
        let raw = self.raw();
        unsafe { raw.chars.as_slice(raw.length as _) }
    }

    /// Returns the string's utf-16 data as a mutable slice
    ///
    /// # Safety
    /// C# strings are immutable, and il2cpp shares them: writing to a literal
    /// or an interned string changes it everywhere it is used. Only write to a
    /// string which nothing else has seen, such as one just made with
    /// [`new`](Self::new)
    pub unsafe fn as_utf16_mut(&mut self) -> &mut [u16] {
        let raw = unsafe { self.raw_mut() };
        unsafe { raw.chars.as_mut_slice(raw.length as _) }
    }
}

unsafe impl WrapRaw for Il2CppString {
    type Raw = raw::Il2CppString;
}

impl AsRef<Il2CppObject> for Il2CppString {
    fn as_ref(&self) -> &Il2CppObject {
        unsafe { Il2CppObject::wrap(&self.raw().object) }
    }
}

impl AsMut<Il2CppObject> for Il2CppString {
    fn as_mut(&mut self) -> &mut Il2CppObject {
        unsafe { Il2CppObject::wrap_mut(&mut self.raw_mut().object) }
    }
}

impl Deref for Il2CppString {
    type Target = Il2CppObject;

    fn deref(&self) -> &Self::Target {
        self.as_ref()
    }
}

impl DerefMut for Il2CppString {
    fn deref_mut(&mut self) -> &mut Self::Target {
        self.as_mut()
    }
}

impl AsRef<[u16]> for Il2CppString {
    fn as_ref(&self) -> &[u16] {
        self.as_utf16()
    }
}

// TODO: Fix?
// impl<T> From<T> for Gc<Il2CppString>
// where
//     T: AsRef<str>,
// {
//     fn from(s: T) -> Self {
//         Il2CppString::new(s)
//     }
// }

impl FromStr for Gc<Il2CppString> {
    type Err = Infallible;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        Ok(Il2CppString::new(s))
    }
}

impl TryFrom<&Il2CppString> for String {
    type Error = FromUtf16Error;

    fn try_from(value: &Il2CppString) -> Result<Self, Self::Error> {
        value.to_string()
    }
}

impl<T> PartialEq<T> for Il2CppString
where
    T: AsRef<str>,
{
    fn eq(&self, other: &T) -> bool {
        self.as_utf16()
            .iter()
            .copied()
            .eq(other.as_ref().encode_utf16())
    }
}

/// Compares the contents, as C#'s `==` does
impl PartialEq for Il2CppString {
    fn eq(&self, other: &Self) -> bool {
        self.as_utf16() == other.as_utf16()
    }
}
impl Eq for Il2CppString {}

impl Hash for Il2CppString {
    fn hash<H: Hasher>(&self, state: &mut H) {
        self.as_utf16().hash(state);
    }
}

impl fmt::Debug for Il2CppString {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        fmt::Debug::fmt(&self.to_string_lossy(), f)
    }
}

impl fmt::Display for Il2CppString {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        fmt::Display::fmt(&self.to_string_lossy(), f)
    }
}

#[cfg(feature = "serde")]
mod serde {
    use crate::Gc;

    use super::Il2CppString;

    use std::fmt;

    use serde::de::{Deserialize, Deserializer, Error, Visitor};
    use serde::ser::{Serialize, Serializer};

    struct StringVisitor;

    impl Visitor<'_> for StringVisitor {
        type Value = Gc<Il2CppString>;

        fn expecting(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
            formatter.write_str("a string")
        }

        // Also called for borrowed and owned strings. The characters are copied
        // either way, and only a `&str` can't hold ones which were escaped
        fn visit_str<E: Error>(self, s: &str) -> Result<Self::Value, E> {
            Ok(Il2CppString::new(s))
        }
    }

    impl<'de> Deserialize<'de> for Gc<Il2CppString> {
        fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
        where
            D: Deserializer<'de>,
        {
            deserializer.deserialize_str(StringVisitor)
        }
    }

    impl Serialize for Il2CppString {
        fn serialize<S>(&self, serializer: S) -> Result<S::Ok, S::Error>
        where
            S: Serializer,
        {
            let s = self.to_string_lossy();
            <String as Serialize>::serialize(&s, serializer)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A string of up to 8 code units, as il2cpp lays it out
    #[repr(C, align(8))]
    struct FakeString([u8; 40]);

    impl FakeString {
        fn new(s: &str) -> Self {
            let mut data = [0; 40];
            let start = std::mem::offset_of!(raw::Il2CppString, chars);
            for (i, unit) in s.encode_utf16().enumerate() {
                data[start + 2 * i..][..2].copy_from_slice(&unit.to_ne_bytes());
            }
            let mut this = Self(data);
            // SAFETY: the buffer is aligned and larger than the header
            unsafe { &mut *this.0.as_mut_ptr().cast::<raw::Il2CppString>() }.length =
                s.encode_utf16().count() as _;
            this
        }

        fn get(&self) -> &Il2CppString {
            unsafe { Il2CppString::wrap(&*self.0.as_ptr().cast()) }
        }
    }

    #[test]
    fn compares_contents() {
        let (a, b, c) = (
            FakeString::new("h\u{e9}\u{1f3b5}"),
            FakeString::new("h\u{e9}\u{1f3b5}"),
            FakeString::new("h\u{e9}"),
        );
        assert_eq!(a.get(), b.get());
        assert_ne!(a.get(), c.get());
        assert_eq!(*a.get(), "h\u{e9}\u{1f3b5}");
        assert_ne!(*a.get(), "h\u{e9}");
        assert_ne!(*c.get(), "h\u{e9}\u{1f3b5}");
        assert_eq!(a.get().len(), 4);
    }

    #[test]
    fn matches_prefixes_and_suffixes() {
        let s = FakeString::new("h\u{e9}llo");
        let s = s.get();
        for (affix, prefix, suffix) in [
            ("", true, true),
            ("h\u{e9}", true, false),
            ("llo", false, true),
            ("h\u{e9}llo", true, true),
            ("h\u{e9}llo!", false, false),
        ] {
            assert_eq!(s.starts_with(affix), prefix, "{affix}");
            assert_eq!(s.ends_with(affix), suffix, "{affix}");
        }
    }
}
