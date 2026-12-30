//! Finding and replacing in a buffer.

use std::{borrow::Cow, ops::Range};

use super::{
    buffer::{Buffer, Edit},
    regex::{self, Captures, Regex, TooComplex, fold, is_word},
};

/// Lines are searched in blocks of at least this size.
const WINDOW: usize = 64 * 1024;

/// How the text of a query is meant.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Syntax {
    #[default]
    Plain,
    /// `*` is any text within a line and `?` one character. A backslash before them takes that
    /// meaning away.
    Wildcards,
    Regex,
}

impl Syntax {
    /// A query that finds exactly `text`.
    pub fn escape(self, text: &str) -> String {
        let mut result = String::new();
        let mut backslashes = 0;
        for char in text.chars() {
            match self {
                Self::Wildcards if matches!(char, '*' | '?') => {
                    result.extend(std::iter::repeat_n('\\', backslashes + 1));
                }
                Self::Regex if char.is_ascii_punctuation() && char != '_' => result.push('\\'),
                _ => {}
            }
            backslashes = if char == '\\' { backslashes + 1 } else { 0 };
            result.push(char);
        }
        result
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Query {
    pub text: String,
    pub match_case: bool,
    pub whole_words: bool,
    pub syntax: Syntax,
}

#[derive(Clone, Debug)]
enum Matcher {
    /// With the characters folded if the case does not matter.
    Literal {
        needle: String,
        match_case: bool,
    },
    Regex(Box<Regex>),
    Wildcards {
        regex: Box<Regex>,
        /// The pattern begins with `*`. Trying that at every position would take far too long
        /// in long lines, so the regular expression leaves it out.
        from_line_start: bool,
    },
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
        let matcher = match query.syntax {
            Syntax::Regex => Matcher::Regex(Box::new(Regex::new(&query.text, !query.match_case)?)),
            Syntax::Wildcards => {
                let (pattern, from_line_start) = wildcards(&query.text, query.whole_words);
                Matcher::Wildcards {
                    regex: Box::new(Regex::new(&pattern, !query.match_case)?),
                    from_line_start,
                }
            }
            Syntax::Plain => Matcher::Literal {
                needle: if query.match_case {
                    query.text.clone()
                } else {
                    query.text.chars().map(fold).collect()
                },
                match_case: query.match_case,
            },
        };
        Ok(Self {
            matcher,
            whole_words: query.whole_words,
        })
    }

    fn across_lines(&self) -> bool {
        match &self.matcher {
            Matcher::Literal { needle, .. } => needle.contains('\n'),
            Matcher::Regex(regex) | Matcher::Wildcards { regex, .. } => regex.across_lines(),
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
                Matcher::Wildcards {
                    regex,
                    from_line_start,
                } => regex.find(text, from)?.map(|captures| {
                    let mut range = captures.range();
                    if *from_line_start {
                        let before = &text[from..range.start];
                        range.start = from + before.rfind('\n').map_or(0, |at| at + 1);
                    }
                    Captures::whole(range)
                }),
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
                Matcher::Literal { .. } | Matcher::Wildcards { .. } => Cow::Borrowed(replacement),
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

/// A regular expression for a pattern with `*` and `?`, and whether a match also has everything
/// before it in its line.
///
/// `*` takes as little as possible, but at the end of the pattern the rest of the line. In whole
/// words, both stand only for characters of words, so that `foo*` finds the words that begin
/// with `foo`.
fn wildcards(pattern: &str, whole_words: bool) -> (String, bool) {
    let (any, some) = if whole_words {
        ("\\w", "\\w*")
    } else {
        (".", ".*?")
    };
    let mut regex = String::new();
    let mut from_line_start = false;
    let mut rest = pattern;
    while !rest.is_empty() {
        let is_first = rest.len() == pattern.len();
        let behind = rest.trim_start_matches(['*', '?']);
        let run = &rest[..rest.len() - behind.len()];
        if !run.is_empty() {
            rest = behind;
            let has_star = run.contains('*');
            let mut count = run.matches('?').count();
            if is_first && rest.is_empty() {
                // Otherwise `*` would find an empty text everywhere.
                count = count.max(1);
            }
            regex.push_str(&any.repeat(count));
            if has_star && rest.is_empty() {
                regex.push_str(any);
                regex.push('*');
            } else if has_star && is_first && !whole_words {
                from_line_start = true;
            } else if has_star {
                regex.push_str(some);
            }
            continue;
        }
        let behind = rest.trim_start_matches('\\');
        let backslashes = rest.len() - behind.len();
        rest = behind;
        // Only before a wildcard, a backslash is special.
        let is_special = 0 < backslashes && behind.starts_with(['*', '?']);
        let literal = if is_special {
            backslashes / 2
        } else {
            backslashes
        };
        regex.push_str(&"\\\\".repeat(literal));
        if backslashes == 0 || (is_special && backslashes % 2 == 1) {
            let mut chars = rest.chars();
            if let Some(char) = chars.next() {
                regex.push_str(&Syntax::Regex.escape(char.encode_utf8(&mut [0; 4])));
            }
            rest = chars.as_str();
        }
    }
    (regex, from_line_start)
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
#[expect(
    clippy::single_range_in_vec_init,
    reason = "lists of matches can have one entry"
)]
mod tests {
    use super::*;

    fn searcher(text: &str, flags: &str) -> Searcher {
        Searcher::new(&Query {
            text: text.to_owned(),
            match_case: flags.contains('c'),
            whole_words: flags.contains('w'),
            syntax: if flags.contains('r') {
                Syntax::Regex
            } else if flags.contains('*') {
                Syntax::Wildcards
            } else {
                Syntax::Plain
            },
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
    fn wildcards_stand_for_other_text() {
        assert_eq!(
            all("foo.bar foobar\nfoo\nbar", "foo*bar", "*"),
            [0..7, 8..14]
        );
        assert_eq!(all("FOO1BAR foo2bar", "foo?bar", "*"), [0..7, 8..15]);
        assert_eq!(all("FOO1BAR foo2bar", "foo?bar", "*c"), [8..15]);
        assert_eq!(all("foobar fööbar", "f??bar", "*"), [0..6, 7..15]);
        // At the ends, a star takes the rest of the line.
        assert_eq!(all("a foo b\nfoo\nc", "foo*", "*"), [2..7, 8..11]);
        assert_eq!(
            all("a foo b foo c\nx\nfoo", "*foo", "*"),
            [0..5, 5..11, 16..19]
        );
        assert_eq!(all("a foo b\nfoo", "*?foo", "*"), [0..5]);
        assert_eq!(all("ab\n\nc", "*", "*"), [0..2, 4..5]);
        assert_eq!(all("ab\n\nc", "*?*?", "*"), [0..2]);
        assert_eq!(all("abc", "?", "*"), [0..1, 1..2, 2..3]);
        // Everything else means itself.
        assert_eq!(all("a.(b)+ [c]$", ".(b)+ [?]$", "*"), [1..11]);
        assert_eq!(all("a.c abc", "a.c", "*"), [0..3]);
    }

    #[test]
    fn wildcards_in_whole_words_stay_in_the_word() {
        assert_eq!(
            all("foo food xfoo foo bar", "foo*", "*w"),
            [0..3, 4..8, 14..17]
        );
        assert_eq!(all("bar crowbar bars", "*bar", "*w"), [0..3, 4..11]);
        assert_eq!(all("foobarbar foo bar", "foo*bar", "*w"), [0..9]);
        assert_eq!(all("one two", "*", "*w"), [0..3, 4..7]);
        assert_eq!(all("one two four", "?o*", "*w"), [8..12]);
    }

    #[test]
    fn escaped_queries_find_the_text_itself() {
        assert_eq!(all("a* ab a?", "a\\*", "*"), [0..2]);
        assert_eq!(all(r"C:\foo C:foo", r"C:\foo", "*"), [0..6]);
        // A backslash and then anything.
        assert_eq!(all(r"a\bc", r"\\*", "*"), [1..4]);
        for text in [
            "a*b",
            "a?",
            r"\*",
            r"\\?x\",
            r"\\server\*",
            "(a|b)_c",
            "ä.*",
        ] {
            for (syntax, flags) in [
                (Syntax::Plain, "c"),
                (Syntax::Wildcards, "c*"),
                (Syntax::Regex, "cr"),
            ] {
                let found = all(&format!("x{text}y"), &syntax.escape(text), flags);
                assert_eq!(found, [1..1 + text.len()], "{text} as {syntax:?}");
            }
        }
    }

    #[test]
    fn a_star_at_the_beginning_is_fast_in_long_lines() {
        assert_eq!(all(&"x".repeat(1 << 20), "*foo", "*"), []);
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
        let edits = searcher("2*b", "*")
            .replacements(&buffer, 0..buffer.len(), "$0*")
            .expect("simple");
        buffer.apply(&edits);
        assert_eq!(buffer.to_string(), "1$1a\n$0*\n");
    }
}
