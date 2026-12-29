//! Finding and replacing in a buffer.

use std::{borrow::Cow, ops::Range};

use super::{
    buffer::{Buffer, Edit},
    regex::{self, Captures, Regex, TooComplex, fold, is_word},
};

/// Lines are searched in blocks of at least this size.
const WINDOW: usize = 64 * 1024;

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Query {
    pub text: String,
    pub match_case: bool,
    pub whole_words: bool,
    pub regex: bool,
}

#[derive(Clone, Debug)]
enum Matcher {
    /// With the characters folded if the case does not matter.
    Literal {
        needle: String,
        match_case: bool,
    },
    Regex(Box<Regex>),
}

#[derive(Clone, Debug)]
pub struct Searcher {
    matcher: Matcher,
    whole_words: bool,
}

pub struct Matches {
    pub ranges: Vec<Range<usize>>,
    /// There are more, but the limit was reached.
    pub more: bool,
}

impl Searcher {
    pub fn new(query: &Query) -> Result<Self, regex::Error> {
        let matcher = if query.regex {
            Matcher::Regex(Box::new(Regex::new(&query.text, !query.match_case)?))
        } else {
            Matcher::Literal {
                needle: if query.match_case {
                    query.text.clone()
                } else {
                    query.text.chars().map(fold).collect()
                },
                match_case: query.match_case,
            }
        };
        Ok(Self {
            matcher,
            whole_words: query.whole_words,
        })
    }

    fn across_lines(&self) -> bool {
        match &self.matcher {
            Matcher::Literal { needle, .. } => needle.contains('\n'),
            Matcher::Regex(regex) => regex.across_lines(),
        }
    }

    /// The first match in `text` that starts at `from` or behind it.
    fn find_in(&self, text: &str, mut from: usize) -> Result<Option<Captures>, TooComplex> {
        loop {
            let captures = match &self.matcher {
                Matcher::Literal { needle, match_case } => {
                    let found = if *match_case {
                        text[from..]
                            .find(needle.as_str())
                            .map(|at| at..at + needle.len())
                    } else {
                        find_folded(&text[from..], needle)
                    };
                    found.map(|range| Captures::whole(range.start + from..range.end + from))
                }
                Matcher::Regex(regex) => regex.find(text, from)?,
            };
            let Some(captures) = captures else {
                return Ok(None);
            };
            let range = captures.range();
            if !self.whole_words || is_whole_word(text, &range) {
                return Ok(Some(captures));
            }
            from = next_char(text, range.start);
            if text.len() < from {
                return Ok(None);
            }
        }
    }

    /// Calls `found` for the matches within the lines of `range`, in order, until it returns
    /// `false`.
    fn each(
        &self,
        buffer: &Buffer,
        range: Range<usize>,
        mut found: impl FnMut(Captures, &str, usize) -> bool,
    ) -> Result<(), TooComplex> {
        let mut start = buffer.line_start(buffer.line_at(range.start));
        loop {
            let window = self.window(buffer, start);
            let text = buffer.slice(window.clone());
            let mut from = range.start.saturating_sub(start).min(text.len());
            while let Some(captures) = self.find_in(&text, from)? {
                let at = captures.range();
                if range.end < start + at.end {
                    return Ok(());
                }
                from = if at.is_empty() {
                    next_char(&text, at.end)
                } else {
                    at.end
                };
                // The start of the next line belongs to the next window.
                let is_next = at.start == text.len() && window.end < buffer.len();
                if !is_next && !found(captures, &text, start) {
                    return Ok(());
                }
                if text.len() < from {
                    break;
                }
            }
            if buffer.len() <= window.end || range.end <= window.end {
                return Ok(());
            }
            start = window.end;
        }
    }

    /// Whole lines, or everything if a match can have several lines.
    fn window(&self, buffer: &Buffer, start: usize) -> Range<usize> {
        if self.across_lines() || buffer.len() - start <= WINDOW {
            return start..buffer.len();
        }
        let line = buffer.line_at(start + WINDOW);
        start..buffer.line_start(line + 1).max(start + 1)
    }

    /// The first match that starts at `from` or behind it.
    pub fn next(&self, buffer: &Buffer, from: usize) -> Result<Option<Range<usize>>, TooComplex> {
        let mut result = None;
        self.each(buffer, from..buffer.len(), |captures, _, start| {
            result = Some(captures.shifted(start).range());
            false
        })?;
        Ok(result)
    }

    /// The last match that ends at `to` or before it.
    pub fn previous(&self, buffer: &Buffer, to: usize) -> Result<Option<Range<usize>>, TooComplex> {
        let mut end = to;
        loop {
            let start = if self.across_lines() {
                0
            } else {
                buffer.line_start(buffer.line_at(end.saturating_sub(WINDOW)))
            };
            let mut result = None;
            self.each(buffer, start..end, |captures, _, start| {
                result = Some(captures.shifted(start).range());
                true
            })?;
            if result.is_some() || start == 0 {
                return Ok(result);
            }
            end = start - 1;
        }
    }

    pub fn all(
        &self,
        buffer: &Buffer,
        range: Range<usize>,
        limit: usize,
    ) -> Result<Matches, TooComplex> {
        let mut ranges = Vec::new();
        let mut more = false;
        self.each(buffer, range, |captures, _, start| {
            more = limit <= ranges.len();
            if !more {
                ranges.push(captures.shifted(start).range());
            }
            !more
        })?;
        Ok(Matches { ranges, more })
    }

    /// Edits that replace all matches within `range`. In a regular expression, `replacement`
    /// can name groups.
    pub fn replacements(
        &self,
        buffer: &Buffer,
        range: Range<usize>,
        replacement: &str,
    ) -> Result<Vec<Edit>, TooComplex> {
        let mut edits = Vec::new();
        self.each(buffer, range, |captures, text, start| {
            let new = match &self.matcher {
                Matcher::Literal { .. } => Cow::Borrowed(replacement),
                Matcher::Regex(_) => Cow::Owned(regex::expand(replacement, |group| {
                    captures.get(group).map_or("", |range| &text[range])
                })),
            };
            edits.push(Edit::new(captures.shifted(start).range(), new));
            true
        })?;
        Ok(edits)
    }
}

/// The position behind the character at `position`. Behind the end, it is more than the length.
fn next_char(text: &str, position: usize) -> usize {
    position + text[position..].chars().next().map_or(1, char::len_utf8)
}

fn is_whole_word(text: &str, range: &Range<usize>) -> bool {
    let before = text[..range.start].chars().next_back();
    let after = text[range.end..].chars().next();
    !before.is_some_and(is_word) && !after.is_some_and(is_word)
}

fn find_folded(text: &str, needle: &str) -> Option<Range<usize>> {
    let Some(first) = needle.chars().next() else {
        return Some(0..0);
    };
    let matches = |start: usize| {
        let mut rest = text[start..].chars();
        needle
            .chars()
            .all(|char| rest.next().is_some_and(|next| fold(next) == char))
            .then(|| start..text.len() - rest.as_str().len())
    };
    if first.is_ascii() {
        // Bytes are much faster to go through than characters. The Kelvin sign, whose lower
        // case is an ASCII letter, is not found this way.
        let byte = first as u8;
        return text
            .bytes()
            .enumerate()
            .filter(|(_, b)| b.to_ascii_lowercase() == byte)
            .find_map(|(start, _)| matches(start));
    }
    text.char_indices().find_map(|(start, _)| matches(start))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn searcher(text: &str, flags: &str) -> Searcher {
        Searcher::new(&Query {
            text: text.to_owned(),
            match_case: flags.contains('c'),
            whole_words: flags.contains('w'),
            regex: flags.contains('r'),
        })
        .expect("valid")
    }

    fn all(text: &str, pattern: &str, flags: &str) -> Vec<Range<usize>> {
        let buffer = Buffer::from(text);
        searcher(pattern, flags)
            .all(&buffer, 0..buffer.len(), 1000)
            .expect("simple")
            .ranges
    }

    #[test]
    fn options_change_what_is_found() {
        assert_eq!(all("Foo foo food", "foo", ""), [0..3, 4..7, 8..11]);
        assert_eq!(all("Foo foo food", "foo", "c"), [4..7, 8..11]);
        assert_eq!(all("Foo foo food", "foo", "w"), [0..3, 4..7]);
        assert_eq!(all("ÄÖ äö", "äö", ""), [0..4, 5..9]);
        assert_eq!(all("aaaa", "aa", ""), [0..2, 2..4]);
        assert_eq!(all("a.c abc a.c", "a.c", ""), [0..3, 8..11]);
        assert_eq!(all("a.c abc", "a.c", "r"), [0..3, 4..7]);
        assert_eq!(all("ab\nab\na", "b\na", ""), [1..4, 4..7]);
        assert_eq!(all("a\n\nb", "^", "r"), [0..0, 2..2, 3..3]);
        assert_eq!(all("ab", "x*", "r"), [0..0, 1..1, 2..2]);
    }

    #[test]
    fn long_texts_are_searched_in_parts_without_losing_matches() {
        let text = "some line with word\n".repeat(20_000);
        let buffer = Buffer::from(text.as_str());
        for (pattern, flags) in [("word", ""), ("word", "c"), ("w\\w+d$", "r"), ("^", "r")] {
            let found = searcher(pattern, flags)
                .all(&buffer, 0..buffer.len(), usize::MAX)
                .expect("simple");
            // The empty last line has a start, too.
            let expected = 20_000 + usize::from(pattern == "^");
            assert_eq!(found.ranges.len(), expected, "{pattern}");
            assert!(found.ranges.is_sorted_by_key(|range| range.start));
        }
    }

    #[test]
    fn forwards_and_backwards() {
        let mut text = "x".repeat(10);
        text.push_str(&"line\n".repeat(50_000));
        let buffer = Buffer::from(text.as_str());
        let x = searcher("x", "");
        assert_eq!(x.next(&buffer, 0), Ok(Some(0..1)));
        assert_eq!(x.next(&buffer, 5), Ok(Some(5..6)));
        assert_eq!(x.next(&buffer, 10), Ok(None));
        assert_eq!(x.previous(&buffer, buffer.len()), Ok(Some(9..10)));
        assert_eq!(x.previous(&buffer, 9), Ok(Some(8..9)));
        assert_eq!(x.previous(&buffer, 0), Ok(None));
    }

    #[test]
    fn replacing_fills_in_groups() {
        let mut buffer = Buffer::from("a=1\nb=2\n");
        let edits = searcher("(\\w)=(\\d)", "r")
            .replacements(&buffer, 0..buffer.len(), "$2=$1")
            .expect("simple");
        buffer.apply(&edits);
        assert_eq!(buffer.to_string(), "1=a\n2=b\n");
        // Without regular expressions, nothing is special.
        let edits = searcher("=", "")
            .replacements(&buffer, 0..3, "$1")
            .expect("simple");
        buffer.apply(&edits);
        assert_eq!(buffer.to_string(), "1$1a\n2=b\n");
    }
}
