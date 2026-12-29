//! The text of a document as a list of small pieces.
//!
//! An edit changes one piece and then the start positions of the pieces behind it, so typing
//! costs the same at every place of a large file. Copies share their pieces until one of them
//! changes, which makes a copy for a background task almost free.
//!
//! Lines end with `\n`. Positions are byte offsets and always lie between two characters.

use std::{borrow::Cow, ops::Range, sync::Arc};

/// Pieces are cut to this size, and split when they grow beyond twice of it.
const PIECE: usize = 4096;
/// With more edits than this at once, building new pieces is faster than changing the old ones.
const MANY_EDITS: usize = 256;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
struct Start {
    byte: usize,
    line: usize,
}

/// A part of the text, and what is known about its lines.
#[derive(Clone)]
struct Piece {
    text: Arc<str>,
    breaks: u32,
    /// About how many columns are before the first line break, between two of them at most, and
    /// behind the last one. Without a line break, all of them are in `last`.
    first: u32,
    inner: u32,
    last: u32,
}

/// About how many columns a byte takes, so that the sum over a line fits its characters.
fn columns(byte: u8) -> u32 {
    match byte {
        b'\t' => 4,
        0x80..=0xBF => 0, // continues a character
        0xE3..=0xFF => 2, // begins one that is mostly wide, like those of Chinese
        _ => 1,
    }
}

impl From<&str> for Piece {
    fn from(text: &str) -> Self {
        let mut piece = Self {
            text: text.into(),
            breaks: 0,
            first: 0,
            inner: 0,
            last: 0,
        };
        for byte in text.bytes() {
            if byte == b'\n' {
                if piece.breaks == 0 {
                    piece.first = piece.last;
                } else {
                    piece.inner = piece.inner.max(piece.last);
                }
                piece.breaks += 1;
                piece.last = 0;
            } else {
                piece.last += columns(byte);
            }
        }
        piece
    }
}

impl std::ops::Deref for Piece {
    type Target = str;

    fn deref(&self) -> &str {
        &self.text
    }
}

#[derive(Clone)]
pub struct Buffer {
    /// Never empty. Only the piece of an empty buffer is empty.
    pieces: Vec<Piece>,
    /// Where each piece starts, and at last where the text ends.
    starts: Vec<Start>,
}

/// Replaces `range` with `text`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Edit {
    pub range: Range<usize>,
    pub text: String,
}

impl Edit {
    pub fn new(range: Range<usize>, text: impl Into<String>) -> Self {
        Self {
            range,
            text: text.into(),
        }
    }
}

impl Default for Buffer {
    fn default() -> Self {
        Self::from("")
    }
}

impl From<&str> for Buffer {
    fn from(text: &str) -> Self {
        let mut builder = Builder::default();
        builder.push(text);
        builder.finish()
    }
}

/// Collects a buffer from text that arrives in parts.
#[derive(Default)]
pub struct Builder {
    pieces: Vec<Piece>,
    open: String,
}

impl Builder {
    pub fn push(&mut self, mut text: &str) {
        while PIECE < self.open.len() + text.len() {
            let room = PIECE.saturating_sub(self.open.len());
            let (head, tail) = text.split_at(text.floor_char_boundary(room));
            self.open.push_str(head);
            text = tail;
            self.close();
        }
        self.open.push_str(text);
    }

    fn push_shared(&mut self, piece: &Piece) {
        // Small rests are merged, so that many edits do not leave many tiny pieces.
        if piece.len() < PIECE / 4 || (!self.open.is_empty() && self.open.len() < PIECE / 4) {
            self.push(piece);
        } else {
            self.close();
            self.pieces.push(piece.clone());
        }
    }

    fn close(&mut self) {
        if !self.open.is_empty() {
            self.pieces.push(self.open.as_str().into());
            self.open.clear();
        }
    }

    pub fn finish(mut self) -> Buffer {
        self.close();
        if self.pieces.is_empty() {
            self.pieces.push("".into());
        }
        self.pieces.shrink_to_fit();
        let mut buffer = Buffer {
            starts: Vec::with_capacity(self.pieces.len() + 1),
            pieces: self.pieces,
        };
        buffer.update_starts(0);
        buffer
    }
}

fn count_lines(text: &str) -> usize {
    // Summing up bytes in blocks lets the compiler use vector instructions.
    text.as_bytes()
        .chunks(128)
        .map(|block| usize::from(block.iter().map(|b| u8::from(*b == b'\n')).sum::<u8>()))
        .sum()
}

impl Buffer {
    fn update_starts(&mut self, first: usize) {
        self.starts.truncate(first + 1);
        if self.starts.is_empty() {
            self.starts.push(Start::default());
        }
        let mut at = self.starts[first];
        for piece in &self.pieces[first..] {
            at.byte += piece.len();
            at.line += piece.breaks as usize;
            self.starts.push(at);
        }
    }

    pub fn len(&self) -> usize {
        self.starts[self.pieces.len()].byte
    }

    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    /// At least 1. A `\n` at the end starts another, empty line.
    pub fn line_count(&self) -> usize {
        self.starts[self.pieces.len()].line + 1
    }

    /// A position in the line that probably needs the most room.
    pub fn widest_line(&self) -> usize {
        let mut widest = (0, 0);
        let mut inside = None;
        let mut open = 0;
        for (index, piece) in self.pieces.iter().enumerate() {
            if piece.breaks == 0 {
                open += piece.last as usize;
                continue;
            }
            let start = self.starts[index].byte;
            let first = open + piece.first as usize;
            if widest.0 < first {
                (widest, inside) = ((first, start), None);
            }
            if widest.0 < piece.inner as usize {
                (widest, inside) = ((piece.inner as usize, start), Some(index));
            }
            open = piece.last as usize;
        }
        if widest.0 < open {
            return self.len();
        }
        let Some(index) = inside else { return widest.1 };
        // Between two line breaks of this piece.
        let mut at = widest.1;
        for line in self.pieces[index].split_inclusive('\n') {
            let width: u32 = line.trim_end_matches('\n').bytes().map(columns).sum();
            if at != widest.1 && width as usize == widest.0 {
                return at;
            }
            at += line.len();
        }
        widest.1
    }

    /// The piece that has the character behind `position`, or the last piece.
    fn piece_at(&self, position: usize) -> usize {
        let behind = self.starts.partition_point(|start| start.byte <= position);
        (behind - 1).min(self.pieces.len() - 1)
    }

    /// The line that `position` is in, starting with 0.
    pub fn line_at(&self, position: usize) -> usize {
        let piece = self.piece_at(position);
        let start = self.starts[piece];
        let inside = (position - start.byte).min(self.pieces[piece].len());
        start.line + count_lines(&self.pieces[piece][..inside])
    }

    pub fn line_start(&self, line: usize) -> usize {
        if line == 0 {
            return 0;
        }
        if self.line_count() <= line {
            return self.len();
        }
        // The piece with the line break before this line.
        let piece = self.starts.partition_point(|start| start.line < line) - 1;
        let start = self.starts[piece];
        let mut missing = line - start.line;
        let mut skipped = 0;
        let bytes = self.pieces[piece].as_bytes();
        for block in bytes.chunks(128) {
            let breaks = usize::from(block.iter().map(|b| u8::from(*b == b'\n')).sum::<u8>());
            if missing <= breaks {
                for (index, byte) in block.iter().enumerate() {
                    if *byte == b'\n' {
                        missing -= 1;
                        if missing == 0 {
                            return start.byte + skipped + index + 1;
                        }
                    }
                }
            }
            missing -= breaks;
            skipped += block.len();
        }
        self.len()
    }

    /// Without the line break.
    pub fn line_end(&self, line: usize) -> usize {
        if self.line_count() <= line + 1 {
            self.len()
        } else {
            self.line_start(line + 1) - 1
        }
    }

    pub fn line_range(&self, line: usize) -> Range<usize> {
        self.line_start(line)..self.line_end(line)
    }

    pub fn line(&self, line: usize) -> Cow<'_, str> {
        self.slice(self.line_range(line))
    }

    /// Borrows the text if it lies within one piece.
    pub fn slice(&self, range: Range<usize>) -> Cow<'_, str> {
        let mut parts = self.parts(range.clone());
        let first = parts.next().unwrap_or("");
        if first.len() == range.len() {
            return Cow::Borrowed(first);
        }
        let mut text = String::with_capacity(range.len());
        text.push_str(first);
        text.extend(parts);
        Cow::Owned(text)
    }

    /// The text of `range` in parts, without copying it.
    pub fn parts(&self, range: Range<usize>) -> impl Iterator<Item = &str> {
        let first = self.piece_at(range.start);
        self.pieces[first..]
            .iter()
            .zip(&self.starts[first..])
            .take_while({
                let end = range.end;
                move |(_, start)| start.byte < end
            })
            .map(move |(piece, start)| {
                let from = range.start.saturating_sub(start.byte);
                let to = (range.end - start.byte).min(piece.len());
                &piece[from..to]
            })
    }

    pub fn char_after(&self, position: usize) -> Option<char> {
        let piece = self.piece_at(position);
        self.pieces[piece][position - self.starts[piece].byte..]
            .chars()
            .next()
    }

    pub fn char_before(&self, position: usize) -> Option<char> {
        let mut piece = self.piece_at(position);
        if self.starts[piece].byte == position {
            piece = piece.checked_sub(1)?;
        }
        self.pieces[piece][..position - self.starts[piece].byte]
            .chars()
            .next_back()
    }

    /// The closest valid position at or before `position`.
    pub fn floor(&self, position: usize) -> usize {
        let position = position.min(self.len());
        let piece = self.piece_at(position);
        let start = self.starts[piece].byte;
        start + self.pieces[piece].floor_char_boundary(position - start)
    }

    /// Applies edits that are in order and do not overlap. Their positions are those before
    /// all of the edits.
    pub fn apply(&mut self, edits: &[Edit]) {
        debug_assert!(edits.windows(2).all(|e| e[0].range.end <= e[1].range.start));
        let Some(first) = edits.first() else { return };
        if MANY_EDITS < edits.len() {
            self.rebuild(edits);
            return;
        }
        let first_piece = self.piece_at(first.range.start);
        // From the back, so that the positions of the remaining edits stay right. Edits that
        // touch the same piece are done together, because the first one may split it.
        let mut end = edits.len();
        while end != 0 {
            let mut start = end - 1;
            while start != 0
                && self.last_piece(&edits[start - 1]) == self.piece_at(edits[start].range.start)
            {
                start -= 1;
            }
            self.replace(&edits[start..end]);
            end = start;
        }
        self.update_starts(first_piece.min(self.pieces.len() - 1));
    }

    /// The last piece that an edit changes.
    fn last_piece(&self, edit: &Edit) -> usize {
        let first = self.piece_at(edit.range.start);
        if edit.range.is_empty() {
            first
        } else {
            self.piece_at(edit.range.end - 1).max(first)
        }
    }

    /// Leaves the start positions behind the first edit wrong. `edits` is not empty.
    fn replace(&mut self, edits: &[Edit]) {
        let (first, last) = (&edits[0], &edits[edits.len() - 1]);
        let from = self.piece_at(first.range.start);
        let to = self.last_piece(last);
        let mut builder = Builder::default();
        let mut done = self.starts[from].byte;
        let end = self.starts[to].byte + self.pieces[to].len();
        let parts = edits.iter().flat_map(|edit| {
            let kept = done..edit.range.start;
            done = edit.range.end;
            [self.slice(kept), Cow::Borrowed(edit.text.as_str())]
        });
        let mut text = String::with_capacity(2 * PIECE);
        text.extend(parts);
        text.push_str(&self.slice(done..end));
        if text.len() <= 2 * PIECE {
            builder.open = text;
        } else {
            builder.push(&text);
        }
        builder.close();
        if builder.pieces.is_empty() && to + 1 - from == self.pieces.len() {
            builder.pieces.push("".into());
        }
        self.pieces.splice(from..=to, builder.pieces);
    }

    fn rebuild(&mut self, edits: &[Edit]) {
        let mut builder = Builder::default();
        let mut done = 0;
        for edit in edits {
            self.copy(done..edit.range.start, &mut builder);
            builder.push(&edit.text);
            done = edit.range.end;
        }
        self.copy(done..self.len(), &mut builder);
        *self = builder.finish();
    }

    fn copy(&self, range: Range<usize>, target: &mut Builder) {
        if range.is_empty() {
            return;
        }
        let mut piece = self.piece_at(range.start);
        let mut at = range.start;
        while at < range.end {
            let start = self.starts[piece].byte;
            let text = &self.pieces[piece];
            let end = (start + text.len()).min(range.end);
            if at == start && end == start + text.len() {
                target.push_shared(text);
            } else {
                target.push(&text[at - start..end - start]);
            }
            at = end;
            piece += 1;
        }
    }
}

impl std::fmt::Display for Buffer {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        self.pieces.iter().try_for_each(|piece| f.write_str(piece))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn check(buffer: &Buffer, expected: &str) {
        assert_eq!(buffer.to_string(), expected);
        let width = |line: &str| line.bytes().map(columns).sum::<u32>();
        let widest = expected.split('\n').map(width).max();
        let found = buffer.line(buffer.line_at(buffer.widest_line()));
        assert_eq!(Some(width(&found)), widest);
        assert_eq!(buffer.len(), expected.len());
        let lines: Vec<&str> = expected.split('\n').collect();
        assert_eq!(buffer.line_count(), lines.len());
        let mut start = 0;
        for (index, line) in lines.iter().enumerate() {
            assert_eq!(buffer.line_start(index), start, "start of line {index}");
            assert_eq!(buffer.line(index), *line);
            assert_eq!(buffer.line_at(start), index);
            assert_eq!(buffer.line_at(start + line.len()), index);
            start += line.len() + 1;
        }
    }

    /// A small deterministic generator, so that a failure can be repeated.
    struct Random(u64);
    impl Random {
        fn below(&mut self, limit: usize) -> usize {
            self.0 ^= self.0 << 13;
            self.0 ^= self.0 >> 7;
            self.0 ^= self.0 << 17;
            (self.0 % limit.max(1) as u64) as usize
        }
    }

    #[test]
    fn empty_and_small_texts() {
        for text in ["", "\n", "a", "a\nb", "a\n\nb\n", "ä\n€\n😀"] {
            check(&Buffer::from(text), text);
        }
    }

    #[test]
    fn random_edits_give_the_same_as_a_string() {
        let mut random = Random(0x1234_5678_9ABC_DEF1);
        let samples = ["", "x", "\n", "äöü", "😀\n", "word word\n"];
        for round in 0..60 {
            let mut expected: String = (0..random.below(3000))
                .map(|_| samples[random.below(samples.len())])
                .collect();
            let mut buffer = Buffer::from(expected.as_str());
            for _ in 0..12 {
                let count = [1, 1, 3, 20, 400][random.below(5)];
                let mut positions: Vec<usize> = (0..count * 2)
                    .map(|_| expected.floor_char_boundary(random.below(expected.len() + 1)))
                    .collect();
                positions.sort_unstable();
                let edits: Vec<Edit> = positions
                    .chunks(2)
                    .map(|p| {
                        let text = samples[random.below(samples.len())];
                        Edit::new(p[0]..p[1], text.repeat(random.below(30)))
                    })
                    .collect();
                let old = buffer.clone();
                let before = expected.clone();
                buffer.apply(&edits);
                for edit in edits.iter().rev() {
                    expected.replace_range(edit.range.clone(), &edit.text);
                }
                assert_eq!(old.to_string(), before, "a copy must not change");
                assert_eq!(buffer.to_string(), expected, "round {round}");
            }
            check(&buffer, &expected);
        }
    }

    #[test]
    fn characters_and_slices_across_pieces() {
        let text = "aä€😀\n".repeat(3000);
        let buffer = Buffer::from(text.as_str());
        assert!(2 < buffer.pieces.len());
        let mut before = None;
        for (index, char) in text.char_indices() {
            assert_eq!(buffer.char_after(index), Some(char));
            assert_eq!(buffer.char_before(index), before);
            assert_eq!(buffer.floor(index + char.len_utf8() - 1), index);
            before = Some(char);
        }
        assert_eq!(buffer.char_after(text.len()), None);
        assert_eq!(buffer.slice(1..text.len() - 1), text[1..text.len() - 1]);
        assert_eq!(buffer.slice(3..3), "");
    }

    #[test]
    fn typing_does_not_leave_tiny_pieces() {
        let mut buffer = Buffer::default();
        for index in 0..20_000 {
            buffer.apply(&[Edit::new(index..index, "x")]);
        }
        assert!(buffer.pieces.len() < 12, "{} pieces", buffer.pieces.len());
    }
}
