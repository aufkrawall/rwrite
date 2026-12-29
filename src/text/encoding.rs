//! Reading and writing text files in the encodings and with the line endings they have.

use std::io::{self, Read, Seek, Write};

use super::{
    buffer::{Buffer, Builder},
    code_pages,
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Encoding {
    Utf8,
    Utf8Bom,
    Utf16Le,
    Utf16Be,
    /// Without a mark at the beginning, as some programs write it.
    Utf16LeBare,
    Utf16BeBare,
    Single(CodePage),
}

/// An encoding with one byte per character whose first half is ASCII.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CodePage {
    Windows1250,
    Windows1251,
    Windows1252,
    Windows1253,
    Windows1254,
    Windows1257,
    Iso8859_1,
    Iso8859_2,
    Iso8859_15,
    Koi8R,
    Cp437,
    Cp850,
}

impl CodePage {
    fn upper_half(self) -> &'static str {
        match self {
            Self::Windows1250 => code_pages::WINDOWS1250,
            Self::Windows1251 => code_pages::WINDOWS1251,
            Self::Windows1252 => code_pages::WINDOWS1252,
            Self::Windows1253 => code_pages::WINDOWS1253,
            Self::Windows1254 => code_pages::WINDOWS1254,
            Self::Windows1257 => code_pages::WINDOWS1257,
            Self::Iso8859_1 => code_pages::ISO8859_1,
            Self::Iso8859_2 => code_pages::ISO8859_2,
            Self::Iso8859_15 => code_pages::ISO8859_15,
            Self::Koi8R => code_pages::KOI8R,
            Self::Cp437 => code_pages::CP437,
            Self::Cp850 => code_pages::CP850,
        }
    }

    fn table(self) -> [char; 256] {
        let mut table = std::array::from_fn(|byte| byte as u8 as char);
        for (slot, char) in table[128..].iter_mut().zip(self.upper_half().chars()) {
            *slot = char;
        }
        table
    }

    fn encode(self, char: char) -> Option<u8> {
        if char.is_ascii() {
            return Some(char as u8);
        }
        let index = self.upper_half().chars().position(|c| c == char)?;
        Some(128 + index as u8)
    }

    /// The code page of the system by its number.
    pub fn from_windows(number: u32) -> Option<Self> {
        Some(match number {
            1250 => Self::Windows1250,
            1251 => Self::Windows1251,
            1252 => Self::Windows1252,
            1253 => Self::Windows1253,
            1254 => Self::Windows1254,
            1257 => Self::Windows1257,
            _ => return None,
        })
    }
}

impl Encoding {
    pub const ALL: [Self; 18] = [
        Self::Utf8,
        Self::Utf8Bom,
        Self::Utf16Le,
        Self::Utf16Be,
        Self::Utf16LeBare,
        Self::Utf16BeBare,
        Self::Single(CodePage::Windows1252),
        Self::Single(CodePage::Iso8859_1),
        Self::Single(CodePage::Iso8859_15),
        Self::Single(CodePage::Windows1250),
        Self::Single(CodePage::Iso8859_2),
        Self::Single(CodePage::Windows1251),
        Self::Single(CodePage::Koi8R),
        Self::Single(CodePage::Windows1253),
        Self::Single(CodePage::Windows1254),
        Self::Single(CodePage::Windows1257),
        Self::Single(CodePage::Cp437),
        Self::Single(CodePage::Cp850),
    ];

    pub fn name(self) -> &'static str {
        match self {
            Self::Utf8 => "UTF-8",
            Self::Utf8Bom => "UTF-8 BOM",
            Self::Utf16Le => "UTF-16 LE",
            Self::Utf16Be => "UTF-16 BE",
            Self::Utf16LeBare => "UTF-16 LE (no BOM)",
            Self::Utf16BeBare => "UTF-16 BE (no BOM)",
            Self::Single(page) => match page {
                CodePage::Windows1250 => "Windows-1250",
                CodePage::Windows1251 => "Windows-1251",
                CodePage::Windows1252 => "Windows-1252",
                CodePage::Windows1253 => "Windows-1253",
                CodePage::Windows1254 => "Windows-1254",
                CodePage::Windows1257 => "Windows-1257",
                CodePage::Iso8859_1 => "ISO 8859-1",
                CodePage::Iso8859_2 => "ISO 8859-2",
                CodePage::Iso8859_15 => "ISO 8859-15",
                CodePage::Koi8R => "KOI8-R",
                CodePage::Cp437 => "CP 437",
                CodePage::Cp850 => "CP 850",
            },
        }
    }

    pub fn from_name(name: &str) -> Option<Self> {
        Self::ALL
            .into_iter()
            .find(|encoding| encoding.name().eq_ignore_ascii_case(name))
    }

    fn mark(self) -> &'static [u8] {
        match self {
            Self::Utf8Bom => &[0xEF, 0xBB, 0xBF],
            Self::Utf16Le => &[0xFF, 0xFE],
            Self::Utf16Be => &[0xFE, 0xFF],
            Self::Utf8 | Self::Utf16LeBare | Self::Utf16BeBare | Self::Single(_) => &[],
        }
    }

    /// The same encoding with or without a mark, as the file has it. An empty file keeps the one
    /// that is wanted.
    fn as_in(self, start: &[u8]) -> Self {
        let pairs = [
            (Self::Utf8Bom, Self::Utf8),
            (Self::Utf16Le, Self::Utf16LeBare),
            (Self::Utf16Be, Self::Utf16BeBare),
        ];
        let pair = pairs.iter().find(|(a, b)| self == *a || self == *b);
        match pair {
            Some((marked, _)) if start.starts_with(marked.mark()) => *marked,
            Some((_, bare)) if !start.is_empty() => *bare,
            _ => self,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LineEnding {
    CrLf,
    Lf,
    Cr,
}

impl LineEnding {
    pub const ALL: [Self; 3] = [Self::CrLf, Self::Lf, Self::Cr];

    pub fn name(self) -> &'static str {
        match self {
            Self::CrLf => "CRLF",
            Self::Lf => "LF",
            Self::Cr => "CR",
        }
    }

    pub fn from_name(name: &str) -> Option<Self> {
        Self::ALL
            .into_iter()
            .find(|ending| ending.name().eq_ignore_ascii_case(name))
    }

    pub fn text(self) -> &'static str {
        match self {
            Self::CrLf => "\r\n",
            Self::Lf => "\n",
            Self::Cr => "\r",
        }
    }
}

pub struct Loaded {
    pub buffer: Buffer,
    pub encoding: Encoding,
    /// The most frequent one. `None` if the file has only one line.
    pub line_ending: Option<LineEnding>,
    /// The file has different line endings. Saving makes them equal.
    pub mixed_endings: bool,
    /// The file has bytes that are not valid in its encoding, and saving would lose them.
    pub lossy: bool,
    /// The file has zero bytes, so it is probably not a text.
    pub binary: bool,
}

/// Turns all line endings into `\n` and counts them.
#[derive(Default)]
struct Lines {
    builder: Builder,
    crlf: usize,
    lf: usize,
    cr: usize,
    /// The last part ended with `\r`, and a `\n` may follow.
    open_cr: bool,
    binary: bool,
}

impl Lines {
    fn push(&mut self, mut text: &str) {
        if text.is_empty() {
            return;
        }
        if self.open_cr {
            self.open_cr = false;
            if let Some(rest) = text.strip_prefix('\n') {
                self.crlf += 1;
                text = rest;
            } else {
                self.cr += 1;
            }
            self.builder.push("\n");
        }
        self.binary |= text.as_bytes().contains(&0);
        while let Some(at) = text.find('\r') {
            let (head, tail) = text.split_at(at);
            self.push_plain(head);
            text = &tail[1..];
            if text.is_empty() {
                self.open_cr = true;
                return;
            }
            if let Some(rest) = text.strip_prefix('\n') {
                self.crlf += 1;
                text = rest;
            } else {
                self.cr += 1;
            }
            self.builder.push("\n");
        }
        self.push_plain(text);
    }

    fn push_plain(&mut self, text: &str) {
        self.lf += text.bytes().filter(|b| *b == b'\n').count();
        self.builder.push(text);
    }

    fn finish(mut self, encoding: Encoding, lossy: bool) -> Loaded {
        if self.open_cr {
            self.cr += 1;
            self.builder.push("\n");
        }
        let counts = [
            (self.crlf, LineEnding::CrLf),
            (self.lf, LineEnding::Lf),
            (self.cr, LineEnding::Cr),
        ];
        let used = counts.iter().filter(|(count, _)| *count != 0).count();
        let most = counts.iter().max_by_key(|(count, _)| *count);
        Loaded {
            buffer: self.builder.finish(),
            encoding,
            line_ending: most.filter(|(count, _)| *count != 0).map(|(_, e)| *e),
            mixed_endings: 1 < used,
            lossy,
            binary: self.binary,
        }
    }
}

const BLOCK: usize = 1 << 20;

/// Without `encoding`, finds it out. `fallback` is for files that are not Unicode.
/// `progress` gets the number of bytes that were read, and stops the loading with `false`.
pub fn read(
    file: &mut (impl Read + Seek),
    encoding: Option<Encoding>,
    fallback: CodePage,
    mut progress: impl FnMut(usize) -> bool,
) -> io::Result<Loaded> {
    let mut block = vec![0; BLOCK];
    let mut size = fill(file, &mut block)?;
    let start = &block[..size];
    let encoding_found = encoding.map_or_else(|| detect(start), |wanted| wanted.as_in(start));
    let mut decoder = Decoder::new(encoding_found);
    let mark = encoding_found.mark();
    // With an encoding that was chosen by hand, a mark still is no part of the text.
    let mut skip = if block[..size].starts_with(mark) {
        mark.len()
    } else {
        0
    };
    let mut lines = Lines::default();
    let mut total = 0;
    let mut lossy = false;
    while size != 0 {
        let valid = decoder.decode(&block[skip..size], &mut lines);
        if !valid && encoding.is_none() && encoding_found == Encoding::Utf8 {
            file.rewind()?;
            return read(file, Some(Encoding::Single(fallback)), fallback, progress);
        }
        lossy |= !valid;
        skip = 0;
        total += size;
        if !progress(total) {
            return Err(io::ErrorKind::Interrupted.into());
        }
        size = fill(file, &mut block)?;
    }
    if !decoder.rest.is_empty() {
        if encoding.is_none() && encoding_found == Encoding::Utf8 {
            file.rewind()?;
            return read(file, Some(Encoding::Single(fallback)), fallback, progress);
        }
        lines.push("\u{FFFD}");
        lossy = true;
    }
    Ok(lines.finish(encoding_found, lossy))
}

/// Reads until the block is full or the file ends.
fn fill(file: &mut impl Read, block: &mut [u8]) -> io::Result<usize> {
    let mut size = 0;
    while size < block.len() {
        match file.read(&mut block[size..]) {
            Ok(0) => break,
            Ok(read) => size += read,
            Err(error) if error.kind() == io::ErrorKind::Interrupted => {}
            Err(error) => return Err(error),
        }
    }
    Ok(size)
}

fn detect(start: &[u8]) -> Encoding {
    for encoding in [Encoding::Utf8Bom, Encoding::Utf16Le, Encoding::Utf16Be] {
        if start.starts_with(encoding.mark()) {
            return encoding;
        }
    }
    // Text in UTF-16 without a mark: with Latin letters, every other byte is zero.
    let sample = &start[..start.len().min(4096) & !1];
    let zeros = |offset: usize| {
        sample[offset.min(sample.len())..]
            .iter()
            .step_by(2)
            .filter(|b| **b == 0)
            .count()
    };
    let (even, odd) = (zeros(0), zeros(1));
    let pairs = sample.len() / 2;
    if 2 <= pairs && even == 0 && pairs * 7 / 10 < odd {
        Encoding::Utf16LeBare
    } else if 2 <= pairs && odd == 0 && pairs * 7 / 10 < even {
        Encoding::Utf16BeBare
    } else {
        Encoding::Utf8
    }
}

/// Decodes blocks that may end within a character.
struct Decoder {
    encoding: Encoding,
    rest: Vec<u8>,
    table: Option<Box<[char; 256]>>,
    text: String,
}

impl Decoder {
    fn new(encoding: Encoding) -> Self {
        Self {
            encoding,
            rest: Vec::new(),
            table: match encoding {
                Encoding::Single(page) => Some(Box::new(page.table())),
                _ => None,
            },
            text: String::new(),
        }
    }

    /// Whether all bytes were valid.
    fn decode(&mut self, bytes: &[u8], lines: &mut Lines) -> bool {
        match self.encoding {
            Encoding::Utf8 | Encoding::Utf8Bom => self.decode_utf8(bytes, lines),
            Encoding::Utf16Le | Encoding::Utf16LeBare => {
                self.decode_utf16(bytes, lines, u16::from_le_bytes)
            }
            Encoding::Utf16Be | Encoding::Utf16BeBare => {
                self.decode_utf16(bytes, lines, u16::from_be_bytes)
            }
            Encoding::Single(_) => {
                if let Some(table) = &self.table {
                    self.text.clear();
                    self.text
                        .extend(bytes.iter().map(|b| table[usize::from(*b)]));
                    lines.push(&self.text);
                }
                true
            }
        }
    }

    fn decode_utf8(&mut self, mut bytes: &[u8], lines: &mut Lines) -> bool {
        let mut valid = true;
        // Complete the character that the last block began.
        while !self.rest.is_empty() {
            let Some((first, tail)) = bytes.split_first() else {
                return valid;
            };
            self.rest.push(*first);
            match str::from_utf8(&self.rest) {
                Ok(char) => {
                    lines.push(char);
                    self.rest.clear();
                    bytes = tail;
                }
                Err(error) if error.error_len().is_none() => bytes = tail,
                Err(_) => {
                    // The new byte does not belong to the character, so it stays.
                    lines.push("\u{FFFD}");
                    self.rest.clear();
                    valid = false;
                }
            }
        }
        loop {
            match str::from_utf8(bytes) {
                Ok(text) => {
                    lines.push(text);
                    return valid;
                }
                Err(error) => {
                    let (good, bad) = bytes.split_at(error.valid_up_to());
                    lines.push(str::from_utf8(good).unwrap_or_default());
                    let Some(length) = error.error_len() else {
                        self.rest.extend(bad);
                        return valid;
                    };
                    lines.push("\u{FFFD}");
                    valid = false;
                    bytes = &bad[length..];
                }
            }
        }
    }

    fn decode_utf16(&mut self, bytes: &[u8], lines: &mut Lines, unit: fn([u8; 2]) -> u16) -> bool {
        let mut all = std::mem::take(&mut self.rest);
        all.extend(bytes);
        let mut end = all.len() & !1;
        // A pair of surrogates must not be split.
        if 2 <= end && (0xD800..0xDC00).contains(&unit([all[end - 2], all[end - 1]])) {
            end -= 2;
        }
        let units = all[..end].as_chunks::<2>().0.iter().map(|pair| unit(*pair));
        let mut valid = true;
        self.text.clear();
        self.text.extend(char::decode_utf16(units).map(|result| {
            result.unwrap_or_else(|_| {
                valid = false;
                char::REPLACEMENT_CHARACTER
            })
        }));
        lines.push(&self.text);
        self.rest = all.split_off(end);
        valid
    }
}

/// The first character that `encoding` does not have.
pub fn first_unsupported(buffer: &Buffer, encoding: Encoding) -> Option<(usize, char)> {
    let Encoding::Single(page) = encoding else {
        return None;
    };
    let table = page.table();
    let mut position = 0;
    for part in buffer.parts(0..buffer.len()) {
        for (index, char) in part.char_indices() {
            if !char.is_ascii() && !table[128..].contains(&char) {
                return Some((position + index, char));
            }
        }
        position += part.len();
    }
    None
}

/// Characters that the encoding does not have become `?`. See [`first_unsupported`].
pub fn write(
    buffer: &Buffer,
    encoding: Encoding,
    line_ending: LineEnding,
    target: &mut impl Write,
) -> io::Result<()> {
    target.write_all(encoding.mark())?;
    let mut bytes = Vec::with_capacity(16 * 1024);
    let mut converted = String::new();
    for part in buffer.parts(0..buffer.len()) {
        let text = if line_ending == LineEnding::Lf {
            part
        } else {
            converted.clear();
            for (index, line) in part.split('\n').enumerate() {
                if index != 0 {
                    converted.push_str(line_ending.text());
                }
                converted.push_str(line);
            }
            &converted
        };
        bytes.clear();
        match encoding {
            Encoding::Utf8 | Encoding::Utf8Bom => {
                target.write_all(text.as_bytes())?;
                continue;
            }
            Encoding::Utf16Le | Encoding::Utf16LeBare => {
                bytes.extend(text.encode_utf16().flat_map(u16::to_le_bytes))
            }
            Encoding::Utf16Be | Encoding::Utf16BeBare => {
                bytes.extend(text.encode_utf16().flat_map(u16::to_be_bytes))
            }
            Encoding::Single(page) => {
                bytes.extend(text.chars().map(|c| page.encode(c).unwrap_or(b'?')));
            }
        }
        target.write_all(&bytes)?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Cursor;

    fn load(bytes: &[u8]) -> Loaded {
        read(&mut Cursor::new(bytes), None, CodePage::Windows1252, |_| {
            true
        })
        .expect("in memory")
    }

    fn save(loaded: &Loaded) -> Vec<u8> {
        let mut bytes = Vec::new();
        let ending = loaded.line_ending.unwrap_or(LineEnding::Lf);
        write(&loaded.buffer, loaded.encoding, ending, &mut bytes).expect("in memory");
        bytes
    }

    #[test]
    fn files_stay_the_same_when_they_are_saved_unchanged() {
        let utf16 = |text: &str, unit: fn(u16) -> [u8; 2]| -> Vec<u8> {
            text.encode_utf16().flat_map(unit).collect()
        };
        let all_bytes: Vec<u8> = (0..=255).filter(|b| !b"\r\n".contains(b)).collect();
        let cases: Vec<(Vec<u8>, Encoding)> = vec![
            (b"".to_vec(), Encoding::Utf8),
            (b"plain\r\ntext\r\n".to_vec(), Encoding::Utf8),
            (b"one\ntwo".to_vec(), Encoding::Utf8),
            (b"old\rmac\r".to_vec(), Encoding::Utf8),
            ("äöü € 😀\n".into(), Encoding::Utf8),
            (b"\xEF\xBB\xBFwith mark\r\n".to_vec(), Encoding::Utf8Bom),
            (
                utf16("\u{FEFF}ä😀\r\n", u16::to_le_bytes),
                Encoding::Utf16Le,
            ),
            (
                utf16("\u{FEFF}ä😀\r\n", u16::to_be_bytes),
                Encoding::Utf16Be,
            ),
            (
                b"gr\xFC\xDFe\r\n".to_vec(),
                Encoding::Single(CodePage::Windows1252),
            ),
            (all_bytes, Encoding::Single(CodePage::Windows1252)),
        ];
        for (bytes, encoding) in cases {
            let loaded = load(&bytes);
            assert_eq!(loaded.encoding, encoding, "{bytes:?}");
            assert!(!loaded.lossy && !loaded.mixed_endings);
            assert_eq!(save(&loaded), bytes);
        }
    }

    #[test]
    fn utf16_without_a_mark_is_found() {
        let bytes: Vec<u8> = "some words"
            .encode_utf16()
            .flat_map(u16::to_le_bytes)
            .collect();
        let loaded = load(&bytes);
        assert_eq!(loaded.encoding, Encoding::Utf16LeBare);
        assert_eq!(loaded.buffer.to_string(), "some words");
        assert_eq!(save(&loaded), bytes);
        // Also if `.editorconfig` or the user has chosen the encoding.
        let cursor = &mut Cursor::new(&bytes);
        let loaded = read(
            cursor,
            Some(Encoding::Utf16Le),
            CodePage::Windows1252,
            |_| true,
        );
        assert_eq!(save(&loaded.expect("in memory")), bytes);
    }

    #[test]
    fn characters_and_line_breaks_across_blocks() {
        for shift in 0..4 {
            let mut text = "x".repeat(BLOCK - shift);
            text.push_str("😀\r\nend\r\n");
            let loaded = load(text.as_bytes());
            assert_eq!(loaded.encoding, Encoding::Utf8);
            assert_eq!(loaded.buffer.line_count(), 3);
            assert_eq!(save(&loaded), text.as_bytes());

            let mut text = "x".repeat(BLOCK - shift);
            text.push_str("\r\nend");
            assert_eq!(save(&load(text.as_bytes())), text.as_bytes());
        }
        // A broken character at the very end is not UTF-8.
        let loaded = load(b"abc\xE2\x82");
        assert_eq!(loaded.encoding, Encoding::Single(CodePage::Windows1252));
    }

    #[test]
    fn mixed_line_endings_are_reported() {
        let loaded = load(b"a\r\nb\r\nc\nd\re");
        assert!(loaded.mixed_endings);
        assert_eq!(loaded.line_ending, Some(LineEnding::CrLf));
        assert_eq!(loaded.buffer.to_string(), "a\nb\nc\nd\ne");
    }

    #[test]
    fn a_wrong_choice_of_the_encoding_is_reported_as_lossy() {
        let bytes = &mut Cursor::new(b"a\xFFb\xE2\x82".as_slice());
        let loaded = read(bytes, Some(Encoding::Utf8), CodePage::Windows1252, |_| true);
        let loaded = loaded.expect("in memory");
        assert!(loaded.lossy);
        assert_eq!(loaded.buffer.to_string(), "a\u{FFFD}b\u{FFFD}");
    }

    #[test]
    fn unsupported_characters_are_found() {
        let buffer = Buffer::from("aä€日");
        let western = Encoding::Single(CodePage::Windows1252);
        assert_eq!(first_unsupported(&buffer, western), Some((6, '日')));
        assert_eq!(first_unsupported(&buffer, Encoding::Utf8), None);
    }

    #[test]
    fn code_pages_are_complete() {
        for encoding in Encoding::ALL {
            assert_eq!(Encoding::from_name(encoding.name()), Some(encoding));
            if let Encoding::Single(page) = encoding {
                assert_eq!(page.upper_half().chars().count(), 128, "{page:?}");
                for (byte, char) in page.table().into_iter().enumerate() {
                    assert_eq!(page.encode(char), Some(byte as u8), "{page:?}");
                }
            }
        }
    }
}
