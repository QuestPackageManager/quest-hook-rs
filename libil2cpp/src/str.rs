use std::fmt::{self, Debug, Display, Formatter};
use std::ops::Deref;
use std::string::FromUtf16Error;

use crate::{Gc, Il2CppString};

/// The contents of an [`Il2CppString`], which dereferences to this as a
/// `String` does to `str`
///
/// C# strings are UTF-16, but can contain any data, so this isn't guaranteed to
/// be valid: there can be surrogates which aren't part of a pair.
///
/// Lengths and positions are in code units, as in C#. Searching compares code
/// units too, like C#'s `StringComparison.Ordinal`, and takes a `&str`, a
/// `char` or another il2cpp string:
///
/// ```no_run
/// # fn f(name: &libil2cpp::Il2CppString) {
/// if name.starts_with("Cube") {
///     let name = name.strip_suffix("(Clone)").unwrap_or(name);
///     println!("{name}");
/// }
/// # }
/// ```
///
/// Methods which make a new string return it as an [`Il2CppString`]. This also
/// dereferences to `[u16]`, for everything a slice can do.
#[derive(PartialEq, Eq, PartialOrd, Ord, Hash)]
#[repr(transparent)]
pub struct Il2CppStr([u16]);

/// Text which can be searched for in an [`Il2CppStr`], or added to one
pub trait Il2CppStrPattern {
    /// The text's UTF-16 code units
    fn units(&self) -> impl Iterator<Item = u16> + Clone;
}

impl Il2CppStrPattern for char {
    fn units(&self) -> impl Iterator<Item = u16> + Clone {
        let mut buffer = [0; 2];
        let len = self.encode_utf16(&mut buffer).len();
        buffer.into_iter().take(len)
    }
}

impl Il2CppStrPattern for str {
    fn units(&self) -> impl Iterator<Item = u16> + Clone {
        self.encode_utf16()
    }
}

impl Il2CppStrPattern for String {
    fn units(&self) -> impl Iterator<Item = u16> + Clone {
        self.encode_utf16()
    }
}

impl Il2CppStrPattern for Il2CppStr {
    fn units(&self) -> impl Iterator<Item = u16> + Clone {
        self.0.iter().copied()
    }
}

impl Il2CppStrPattern for Il2CppString {
    fn units(&self) -> impl Iterator<Item = u16> + Clone {
        self.as_utf16().iter().copied()
    }
}

impl<P> Il2CppStrPattern for &P
where
    P: Il2CppStrPattern + ?Sized,
{
    fn units(&self) -> impl Iterator<Item = u16> + Clone {
        P::units(self)
    }
}

impl Il2CppStr {
    /// Treats code units as a string, which doesn't have to be valid
    pub fn new(units: &[u16]) -> &Self {
        // SAFETY: this is a `repr(transparent)` wrapper of `[u16]`
        unsafe { &*(std::ptr::from_ref(units) as *const Self) }
    }

    /// The string's code units
    pub fn as_slice(&self) -> &[u16] {
        &self.0
    }

    /// Converts the string to a Rust string, returning an error if it is
    /// invalid
    pub fn to_string(&self) -> Result<String, FromUtf16Error> {
        String::from_utf16(&self.0)
    }

    /// Converts the string to a Rust string, replacing any invalid data with
    /// the [replacement character
    /// (`U+FFFD`)](core::char::REPLACEMENT_CHARACTER)
    pub fn to_string_lossy(&self) -> String {
        String::from_utf16_lossy(&self.0)
    }

    /// The characters of the string, with any invalid data replaced as by
    /// [`to_string_lossy`](Self::to_string_lossy). Use
    /// [`char::decode_utf16`] to handle it yourself
    pub fn chars(&self) -> impl Iterator<Item = char> + '_ {
        char::decode_utf16(self.0.iter().copied()).map(|c| c.unwrap_or(char::REPLACEMENT_CHARACTER))
    }

    /// Whether the string starts with `pattern`
    pub fn starts_with(&self, pattern: impl Il2CppStrPattern) -> bool {
        self.strip_prefix(pattern).is_some()
    }

    /// Whether the string ends with `pattern`
    pub fn ends_with(&self, pattern: impl Il2CppStrPattern) -> bool {
        self.strip_suffix(pattern).is_some()
    }

    /// Whether `pattern` is somewhere in the string
    pub fn contains(&self, pattern: impl Il2CppStrPattern) -> bool {
        self.find(pattern).is_some()
    }

    /// Position of the first occurrence of `pattern`
    pub fn find(&self, pattern: impl Il2CppStrPattern) -> Option<usize> {
        self.positions(&pattern).next()
    }

    /// Position of the last occurrence of `pattern`
    pub fn rfind(&self, pattern: impl Il2CppStrPattern) -> Option<usize> {
        self.positions(&pattern).next_back()
    }

    /// Every position `pattern` is at, including ones which overlap
    fn positions<P: Il2CppStrPattern>(
        &self,
        pattern: &P,
    ) -> impl DoubleEndedIterator<Item = usize> {
        let units = pattern.units();
        (0..=self.0.len()).filter(move |&i| starts_with(&self.0[i..], units.clone()).is_some())
    }

    /// The string without `prefix`, or `None` if it doesn't start with it
    pub fn strip_prefix(&self, prefix: impl Il2CppStrPattern) -> Option<&Self> {
        starts_with(&self.0, prefix.units()).map(Self::new)
    }

    /// The string without `suffix`, or `None` if it doesn't end with it
    pub fn strip_suffix(&self, suffix: impl Il2CppStrPattern) -> Option<&Self> {
        let start = self.0.len().checked_sub(suffix.units().count())?;
        let (rest, end) = self.0.split_at(start);
        end.iter()
            .copied()
            .eq(suffix.units())
            .then(|| Self::new(rest))
    }

    /// The parts of the string before and after the first occurrence of
    /// `separator`
    pub fn split_once(&self, separator: impl Il2CppStrPattern) -> Option<(&Self, &Self)> {
        let (before, rest) = self.0.split_at(self.find(&separator)?);
        let after = starts_with(rest, separator.units())?;
        Some((Self::new(before), Self::new(after)))
    }

    /// The parts of the string between occurrences of `separator`. That is all
    /// of it if `separator` is empty, as in C#
    pub fn split<'a, P>(&'a self, separator: P) -> impl Iterator<Item = &'a Self> + use<'a, P>
    where
        P: Il2CppStrPattern,
    {
        let is_empty = separator.units().next().is_none();
        let mut rest = Some(self);
        std::iter::from_fn(move || {
            let current = rest?;
            let split = (!is_empty).then(|| current.split_once(&separator));
            let (part, after) = match split.flatten() {
                Some((part, after)) => (part, Some(after)),
                None => (current, None),
            };
            rest = after;
            Some(part)
        })
    }

    /// Creates a new string with every occurrence of `from` replaced by `to`.
    /// Nothing is replaced if `from` is empty
    pub fn replace(
        &self,
        from: impl Il2CppStrPattern,
        to: impl Il2CppStrPattern,
    ) -> Gc<Il2CppString> {
        Il2CppString::from_utf16(&self.replaced(from, to))
    }

    fn replaced(&self, from: impl Il2CppStrPattern, to: impl Il2CppStrPattern) -> Vec<u16> {
        let mut replaced = Vec::with_capacity(self.len());
        for (i, part) in self.split(from).enumerate() {
            if i > 0 {
                replaced.extend(to.units());
            }
            replaced.extend_from_slice(part);
        }
        replaced
    }

    /// Creates a new string of this one followed by `other`
    pub fn concat(&self, other: impl Il2CppStrPattern) -> Gc<Il2CppString> {
        let units: Vec<u16> = self.units().chain(other.units()).collect();
        Il2CppString::from_utf16(&units)
    }

    /// Creates a new string with these contents
    pub fn to_il2cpp_string(&self) -> Gc<Il2CppString> {
        Il2CppString::from_utf16(self)
    }

    /// The string without the whitespace at its start and end
    pub fn trim(&self) -> &Self {
        self.trim_start().trim_end()
    }

    /// The string without the whitespace at its start
    pub fn trim_start(&self) -> &Self {
        let start = self.0.iter().position(|&unit| !is_whitespace(unit));
        Self::new(&self.0[start.unwrap_or(self.0.len())..])
    }

    /// The string without the whitespace at its end
    pub fn trim_end(&self) -> &Self {
        let end = self.0.iter().rposition(|&unit| !is_whitespace(unit));
        Self::new(&self.0[..end.map_or(0, |last| last + 1)])
    }

    /// Whether the strings are equal, treating ASCII letters as the same in
    /// upper and lower case
    pub fn eq_ignore_ascii_case(&self, other: impl Il2CppStrPattern) -> bool {
        let lower = |unit: u16| u8::try_from(unit).map_or(unit, |c| c.to_ascii_lowercase().into());
        let units = self.0.iter().copied().map(lower);
        units.eq(other.units().map(lower))
    }
}

/// What follows `prefix` in `units`, or `None` if they don't start with it
fn starts_with(units: &[u16], prefix: impl Iterator<Item = u16>) -> Option<&[u16]> {
    let mut rest = units;
    for unit in prefix {
        rest = rest.strip_prefix(&[unit])?;
    }
    Some(rest)
}

/// All whitespace takes up a single code unit, so surrogates never are
fn is_whitespace(unit: u16) -> bool {
    char::from_u32(unit.into()).is_some_and(char::is_whitespace)
}

impl Deref for Il2CppStr {
    type Target = [u16];

    fn deref(&self) -> &[u16] {
        &self.0
    }
}

impl AsRef<[u16]> for Il2CppStr {
    fn as_ref(&self) -> &[u16] {
        &self.0
    }
}

impl<'a> From<&'a [u16]> for &'a Il2CppStr {
    fn from(units: &'a [u16]) -> Self {
        Il2CppStr::new(units)
    }
}

impl<T> PartialEq<T> for Il2CppStr
where
    T: AsRef<str>,
{
    fn eq(&self, other: &T) -> bool {
        self.0.iter().copied().eq(other.as_ref().encode_utf16())
    }
}

impl Debug for Il2CppStr {
    fn fmt(&self, f: &mut Formatter<'_>) -> fmt::Result {
        Debug::fmt(&self.to_string_lossy(), f)
    }
}

/// Invalid data is replaced as by
/// [`to_string_lossy`](Il2CppStr::to_string_lossy)
impl Display for Il2CppStr {
    fn fmt(&self, f: &mut Formatter<'_>) -> fmt::Result {
        f.pad(&self.to_string_lossy())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn s(text: &str) -> &'static Il2CppStr {
        Il2CppStr::new(text.encode_utf16().collect::<Vec<_>>().leak())
    }

    /// `"a"`, half of a surrogate pair, `"b"`
    const INVALID: &[u16] = &[0x61, 0xd83c, 0x62];

    #[test]
    fn searches_like_str() {
        for text in [
            "",
            "h\u{e9}llo",
            "aaa",
            "\u{1f3b5}a\u{1f3b5}",
            "a,b,,c",
            ",a,",
        ] {
            for pattern in [
                "",
                "a",
                "aa",
                ",",
                "h\u{e9}",
                "llo",
                "\u{1f3b5}",
                "h\u{e9}llo!",
            ] {
                let utf16 = s(text);
                let units = |s: &str| s.encode_utf16().count();
                let context = format!("{text:?} {pattern:?}");
                assert_eq!(
                    utf16.starts_with(pattern),
                    text.starts_with(pattern),
                    "{context}"
                );
                assert_eq!(
                    utf16.ends_with(pattern),
                    text.ends_with(pattern),
                    "{context}"
                );
                assert_eq!(utf16.contains(pattern), text.contains(pattern), "{context}");
                let position = |i: usize| units(&text[..i]);
                assert_eq!(
                    utf16.find(pattern),
                    text.find(pattern).map(position),
                    "{context}"
                );
                assert_eq!(
                    utf16.rfind(pattern),
                    text.rfind(pattern).map(position),
                    "{context}"
                );
                let owned = |s: &Il2CppStr| s.to_string().unwrap();
                assert_eq!(
                    utf16.strip_prefix(pattern).map(owned).as_deref(),
                    text.strip_prefix(pattern),
                    "{context}"
                );
                assert_eq!(
                    utf16.strip_suffix(pattern).map(owned).as_deref(),
                    text.strip_suffix(pattern),
                    "{context}"
                );
                assert_eq!(
                    utf16.split_once(pattern).map(|(a, b)| (owned(a), owned(b))),
                    text.split_once(pattern).map(|(a, b)| (a.into(), b.into())),
                    "{context}"
                );
                if !pattern.is_empty() {
                    let parts: Vec<_> = utf16.split(pattern).map(owned).collect();
                    assert_eq!(parts, text.split(pattern).collect::<Vec<_>>(), "{context}");
                    let replaced = utf16.replaced(pattern, "\u{1f3b5}-");
                    assert_eq!(
                        *Il2CppStr::new(&replaced),
                        text.replace(pattern, "\u{1f3b5}-"),
                        "{context}"
                    );
                }
            }
        }
    }

    #[test]
    fn empty_separators_do_not_split() {
        assert_eq!(s("ab").split("").count(), 1);
        assert_eq!(*Il2CppStr::new(&s("ab").replaced("", "-")), "ab");
    }

    #[test]
    fn trims_like_str() {
        for text in ["", " ", " a b\n", "\u{3000}\u{1f3b5}\t", "a"] {
            assert_eq!(*s(text).trim(), text.trim());
            assert_eq!(*s(text).trim_start(), text.trim_start());
            assert_eq!(*s(text).trim_end(), text.trim_end());
        }
    }

    #[test]
    fn accepts_invalid_data() {
        let invalid = Il2CppStr::new(INVALID);
        assert!(invalid.to_string().is_err());
        assert_eq!(invalid.to_string_lossy(), "a\u{fffd}b");
        assert_eq!(format!("{invalid}"), "a\u{fffd}b");
        assert_eq!(invalid.chars().collect::<String>(), "a\u{fffd}b");
        assert_eq!(invalid.find('b'), Some(2));
        assert!(invalid.starts_with(Il2CppStr::new(&INVALID[..2])));
        // the real data is compared, not what it is shown as
        assert_ne!(*invalid, "a\u{fffd}b");
    }

    #[test]
    fn ignores_only_ascii_case() {
        assert!(s("aB\u{e9}").eq_ignore_ascii_case("Ab\u{e9}"));
        assert!(!s("\u{e9}").eq_ignore_ascii_case("\u{c9}"));
        assert!(!s("ab").eq_ignore_ascii_case("abc"));
    }
}
