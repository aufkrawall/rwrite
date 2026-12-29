//! The spell checker that is part of Windows.

#![expect(unsafe_code, reason = "COM objects have no safe interface")]

use std::ops::Range;

use windows::{
    Win32::{
        Foundation::S_OK,
        Globalization::{ISpellChecker, ISpellCheckerFactory, SpellCheckerFactory},
        System::Com::{CLSCTX_INPROC_SERVER, CoCreateInstance, CoTaskMemFree, IEnumString},
    },
    core::{HSTRING, PWSTR, Result},
};

use super::{
    dialogs::start_com,
    registry::{self, Root},
};

pub struct SpellChecker(ISpellChecker);

fn factory() -> Result<ISpellCheckerFactory> {
    start_com();
    // SAFETY: COM is ready on this thread.
    unsafe { CoCreateInstance(&SpellCheckerFactory, None, CLSCTX_INPROC_SERVER) }
}

fn strings(list: &IEnumString) -> Vec<String> {
    let mut result = Vec::new();
    loop {
        let mut item = [PWSTR::null()];
        let mut count = 0;
        // SAFETY: the method fills at most as many entries as the array has. Each string ends with
        // a zero, is copied, and is then freed once.
        unsafe {
            if list.Next(&mut item, Some(&mut count)) != S_OK || item[0].is_null() {
                return result;
            }
            result.push(String::from_utf16_lossy(item[0].as_wide()));
            CoTaskMemFree(Some(item[0].as_ptr().cast()));
        }
    }
}

/// All languages with a dictionary, such as `en-US`.
pub fn spelling_languages() -> Vec<String> {
    let list = || {
        // SAFETY: a method of a live object.
        unsafe { factory()?.SupportedLanguages() }
    };
    let mut languages = list().map(|list| strings(&list)).unwrap_or_default();
    languages.sort();
    languages
}

/// The languages that the user has set up in Windows, the preferred one first.
fn languages_of_user() -> Vec<String> {
    let key = r"Control Panel\International\User Profile";
    let bytes = registry::bytes(Root::User, key, "Languages").unwrap_or_default();
    let units: Vec<u16> = bytes
        .as_chunks::<2>()
        .0
        .iter()
        .map(|pair| u16::from_le_bytes(*pair))
        .collect();
    units
        .split(|unit| *unit == 0)
        .filter(|name| !name.is_empty())
        .map(String::from_utf16_lossy)
        .collect()
}

impl SpellChecker {
    /// One for each language that has a dictionary. Without languages, those of the user.
    pub fn start(languages: &[String]) -> Vec<Self> {
        let Ok(factory) = factory() else {
            return Vec::new();
        };
        let own;
        let languages = if languages.is_empty() {
            own = languages_of_user();
            &own
        } else {
            languages
        };
        languages
            .iter()
            .filter_map(|language| {
                let language = HSTRING::from(language);
                // SAFETY: methods of a live object; the string lives until the calls return.
                unsafe {
                    let is_supported = factory.IsSupported(&language).ok()?.as_bool();
                    is_supported.then(|| factory.CreateSpellChecker(&language).ok())?
                }
            })
            .map(Self)
            .collect()
    }

    /// The places of misspelled words.
    pub fn check(&self, text: &str) -> Vec<Range<usize>> {
        let mut result = Vec::new();
        // SAFETY: methods of live objects; the string lives until the call returns.
        unsafe {
            let Ok(errors) = self.0.Check(&HSTRING::from(text)) else {
                return result;
            };
            let mut error = None;
            while errors.Next(&mut error) == S_OK {
                let Some(error) = error.take() else { break };
                if let (Ok(start), Ok(length)) = (error.StartIndex(), error.Length()) {
                    result.push(start as usize..(start + length) as usize);
                }
            }
        }
        to_bytes(text, &mut result);
        result
    }

    pub fn suggestions(&self, word: &str) -> Vec<String> {
        // SAFETY: a method of a live object; the string lives until the call returns.
        let list = unsafe { self.0.Suggest(&HSTRING::from(word)) };
        list.map(|list| strings(&list)).unwrap_or_default()
    }

    /// To the dictionary of the user, which other programs use, too.
    pub fn add(&self, word: &str) {
        // SAFETY: a method of a live object; the string lives until the call returns.
        let _ = unsafe { self.0.Add(&HSTRING::from(word)) };
    }
}

/// Windows counts in units of UTF-16. The ranges are in order.
fn to_bytes(text: &str, ranges: &mut Vec<Range<usize>>) {
    let mut places = Vec::with_capacity(text.len() + 1);
    for (index, char) in text.char_indices() {
        places.extend(std::iter::repeat_n(index, char.len_utf16()));
    }
    places.push(text.len());
    ranges.retain_mut(|range| {
        let (Some(start), Some(end)) = (places.get(range.start), places.get(range.end)) else {
            return false;
        };
        *range = *start..*end;
        start < end
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn positions_are_translated() {
        let text = "a😀ä b";
        let mut ranges = vec![0..1, 1..3, 3..4, 5..6, 5..9];
        to_bytes(text, &mut ranges);
        let found: Vec<&str> = ranges.into_iter().map(|range| &text[range]).collect();
        assert_eq!(found, ["a", "😀", "ä", "b"]);
    }

    #[test]
    fn windows_finds_mistakes() {
        let languages = spelling_languages();
        if !languages.iter().any(|language| language == "en-US") {
            return; // not installed on every computer
        }
        let checkers = SpellChecker::start(&["en-US".to_owned()]);
        let text = "This is a tset, ä mistke.";
        let wrong = checkers[0].check(text);
        assert!(wrong.contains(&(10..14)), "{wrong:?}");
        assert!(!wrong.iter().any(|range| range.start == 0));
        assert!(
            checkers[0]
                .suggestions("mistke")
                .contains(&"mistake".to_owned())
        );
    }
}
