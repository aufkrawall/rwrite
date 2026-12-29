//! Moving over characters, words and brackets.

use std::ops::Range;

use unicode_segmentation::{GraphemeCursor, UnicodeSegmentation};

use crate::text::{buffer::Buffer, regex::is_word};

/// How much text around a position is looked at. Longer clusters do not exist in practice.
const NEAR: usize = 256;
/// How far the partner of a bracket is searched, in bytes.
const MAX_BRACKET_DISTANCE: usize = 1 << 20;

/// The position behind the next character, which can consist of several code points.
pub fn next_char(buffer: &Buffer, position: usize) -> usize {
    match buffer.char_after(position) {
        None => position,
        Some('\n') => position + 1,
        Some(char) => {
            let end = buffer.floor(position + char.len_utf8() + NEAR);
            let text = buffer.slice(position..end);
            position + text.graphemes(true).next().map_or(0, str::len)
        }
    }
}

pub fn previous_char(buffer: &Buffer, position: usize) -> usize {
    match buffer.char_before(position) {
        None => position,
        Some('\n') => position - 1,
        Some(char) => {
            let start = buffer.floor((position - char.len_utf8()).saturating_sub(NEAR));
            let text = buffer.slice(start..position);
            let mut cursor = GraphemeCursor::new(text.len(), text.len(), true);
            let found = cursor.prev_boundary(&text, 0).ok().flatten();
            start + found.unwrap_or(text.len() - char.len_utf8())
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Class {
    Space,
    LineBreak,
    Word,
    Sign,
}

fn class(char: char) -> Class {
    match char {
        '\n' => Class::LineBreak,
        _ if char.is_whitespace() => Class::Space,
        _ if is_word(char) => Class::Word,
        _ => Class::Sign,
    }
}

/// The start of the next word, or the end of the line.
pub fn next_word(buffer: &Buffer, mut position: usize) -> usize {
    let Some(first) = buffer.char_after(position).map(class) else {
        return position;
    };
    if first == Class::LineBreak {
        return position + 1;
    }
    let mut skip = |wanted: Class| {
        while let Some(char) = buffer.char_after(position).filter(|c| class(*c) == wanted) {
            position += char.len_utf8();
        }
        position
    };
    skip(first);
    skip(Class::Space)
}

/// The start of the word before, or the end of the line before.
pub fn previous_word(buffer: &Buffer, mut position: usize) -> usize {
    if buffer.char_before(position) == Some('\n') {
        return position - 1;
    }
    while let Some(char) = buffer
        .char_before(position)
        .filter(|c| class(*c) == Class::Space)
    {
        position -= char.len_utf8();
    }
    let Some(last) = buffer.char_before(position).map(class) else {
        return position;
    };
    if last == Class::LineBreak {
        return position;
    }
    while let Some(char) = buffer.char_before(position).filter(|c| class(*c) == last) {
        position -= char.len_utf8();
    }
    position
}

/// The word at a position, or whatever else is there.
pub fn word_at(buffer: &Buffer, position: usize) -> Range<usize> {
    let after = buffer.char_after(position).map(class);
    let before = buffer.char_before(position).map(class);
    // Behind a word, that word is meant.
    let wanted = match (before, after) {
        (Some(Class::Word), Some(class)) if class != Class::Word => Class::Word,
        (_, Some(class)) if class != Class::LineBreak => class,
        (Some(class), _) if class != Class::LineBreak => class,
        _ => return position..position,
    };
    let (mut start, mut end) = (position, position);
    while let Some(char) = buffer.char_before(start).filter(|c| class(*c) == wanted) {
        start -= char.len_utf8();
    }
    while let Some(char) = buffer.char_after(end).filter(|c| class(*c) == wanted) {
        end += char.len_utf8();
    }
    start..end
}

const BRACKETS: [(char, char); 3] = [('(', ')'), ('[', ']'), ('{', '}')];

pub fn closing(open: char) -> Option<char> {
    let pair = BRACKETS.iter().find(|pair| pair.0 == open);
    pair.map(|pair| pair.1)
}

pub fn is_closing(char: char) -> bool {
    BRACKETS.iter().any(|pair| pair.1 == char)
}

/// The bracket next to a position and its partner.
pub fn bracket_pair(buffer: &Buffer, position: usize) -> Option<(usize, usize)> {
    let is_bracket = |char: &char| BRACKETS.iter().any(|(a, b)| a == char || b == char);
    let at = if buffer
        .char_before(position)
        .as_ref()
        .is_some_and(is_bracket)
    {
        position - 1
    } else if buffer.char_after(position).as_ref().is_some_and(is_bracket) {
        position
    } else {
        return None;
    };
    let char = buffer.char_after(at)?;
    let mut depth = 0usize;
    if let Some(close) = closing(char) {
        let end = buffer.len().min(at + MAX_BRACKET_DISTANCE);
        let mut start = at;
        for part in buffer.parts(at..buffer.floor(end)) {
            // Brackets are ASCII, so bytes are enough.
            for (index, byte) in part.bytes().enumerate() {
                if byte == char as u8 {
                    depth += 1;
                } else if byte == close as u8 {
                    depth -= 1;
                    if depth == 0 {
                        return Some((at, start + index));
                    }
                }
            }
            start += part.len();
        }
    } else {
        let open = BRACKETS.iter().find(|pair| pair.1 == char)?.0;
        let start = buffer.floor(at.saturating_sub(MAX_BRACKET_DISTANCE));
        let parts: Vec<&str> = buffer.parts(start..at + 1).collect();
        let mut end = at + 1;
        for part in parts.iter().rev() {
            for (index, byte) in part.bytes().enumerate().rev() {
                if byte == char as u8 {
                    depth += 1;
                } else if byte == open as u8 {
                    depth -= 1;
                    if depth == 0 {
                        return Some((at, end - part.len() + index));
                    }
                }
            }
            end -= part.len();
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn characters_of_several_code_points_are_one_step() {
        let text = "ae\u{301}👨‍👩‍👧\nx";
        let buffer = Buffer::from(text);
        let mut forward = vec![0];
        while *forward.last().expect("not empty") < text.len() {
            forward.push(next_char(&buffer, forward[forward.len() - 1]));
        }
        let line = text.find('\n').expect("there");
        assert_eq!(forward, [0, 1, 4, line, line + 1, line + 2]);
        let mut backward = vec![text.len()];
        while *backward.last().expect("not empty") != 0 {
            backward.push(previous_char(&buffer, backward[backward.len() - 1]));
        }
        backward.reverse();
        assert_eq!(backward, forward);
    }

    #[test]
    fn words() {
        let buffer = Buffer::from("foo.bar  baz\n  x");
        let mut stops = vec![0];
        while stops[stops.len() - 1] != buffer.len() {
            stops.push(next_word(&buffer, stops[stops.len() - 1]));
        }
        assert_eq!(stops, [0, 3, 4, 9, 12, 13, 15, 16]);
        assert_eq!(previous_word(&buffer, 16), 15);
        assert_eq!(previous_word(&buffer, 15), 13);
        assert_eq!(previous_word(&buffer, 13), 12);
        assert_eq!(previous_word(&buffer, 12), 9);
        assert_eq!(previous_word(&buffer, 9), 4);
        assert_eq!(word_at(&buffer, 1), 0..3);
        assert_eq!(word_at(&buffer, 3), 0..3);
        assert_eq!(word_at(&buffer, 8), 7..9);
        assert_eq!(word_at(&buffer, 12), 9..12);
    }

    #[test]
    fn brackets() {
        let text = format!("a(b[c]({})d) }}", "x".repeat(20_000));
        let buffer = Buffer::from(text.as_str());
        let last = text.rfind(')').expect("there");
        assert_eq!(bracket_pair(&buffer, 1), Some((1, last)));
        assert_eq!(bracket_pair(&buffer, last + 1), Some((last, 1)));
        assert_eq!(bracket_pair(&buffer, 3), Some((3, 5)));
        assert_eq!(bracket_pair(&buffer, 0), None);
        assert_eq!(bracket_pair(&buffer, text.len()), None, "no partner");
    }
}
