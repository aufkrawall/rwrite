//! Splits a line into colored parts.

use std::ops::Range;

use super::{Kind, Language, Style};
use crate::text::regex::is_word;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Span {
    pub range: Range<usize>,
    pub style: Style,
}

/// What is still open at the start of a line.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct State {
    open: Open,
    /// How many nested comments are open, or how long the fence of a code block is.
    depth: u8,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum Open {
    #[default]
    Nothing,
    /// The number of the block comment.
    Block(u8),
    /// The number of the string.
    Quote(u8),
    /// Within `<` and `>`.
    Tag,
    /// Within a value in a tag, in `"` or `'`.
    TagValue(u8),
    /// Within a code block of Markdown that began with this character.
    Fence(u8),
}

struct Line<'a> {
    language: &'a Language,
    text: &'a str,
    at: usize,
    spans: &'a mut Vec<Span>,
}

impl Language {
    pub fn highlight(&self, text: &str, state: State, spans: &mut Vec<Span>) -> State {
        let mut line = Line {
            language: self,
            text,
            at: 0,
            spans,
        };
        match self.kind {
            Kind::Markup => line.markup(state),
            Kind::Markdown => line.markdown(state),
            Kind::Diff => {
                line.diff();
                State::default()
            }
            _ => line.code(state),
        }
    }
}

impl<'a> Line<'a> {
    fn rest(&self) -> &'a str {
        &self.text[self.at..]
    }

    fn before(&self) -> Option<char> {
        self.text[..self.at].chars().next_back()
    }

    fn add(&mut self, range: Range<usize>, style: Style) {
        if range.is_empty() {
            return;
        }
        if let Some(last) = self.spans.last_mut()
            && last.range.end == range.start
            && last.style == style
        {
            last.range.end = range.end;
            return;
        }
        self.spans.push(Span { range, style });
    }

    /// Colors the next `length` bytes and moves behind them.
    fn take(&mut self, length: usize, style: Style) {
        self.add(self.at..self.at + length, style);
        self.at += length;
    }

    fn take_rest(&mut self, style: Style) {
        self.take(self.rest().len(), style);
    }

    /// The length of the word that starts here.
    fn word(&self) -> usize {
        let rest = self.rest();
        let is_part = |char: char| self.language.is_word(char);
        rest.find(|char| !is_part(char)).unwrap_or(rest.len())
    }

    /// Whether `mark` is here. A mark that is a word must not be a part of a longer one.
    fn has(&self, mark: &str) -> bool {
        let rest = self.rest();
        let found = if self.language.ignore_case {
            rest.get(..mark.len())
                .is_some_and(|start| start.eq_ignore_ascii_case(mark))
        } else {
            rest.starts_with(mark)
        };
        found
            && (!mark.starts_with(is_word) || !self.before().is_some_and(is_word))
            && (!mark.ends_with(is_word) || !rest[mark.len()..].starts_with(is_word))
    }

    fn code(&mut self, state: State) -> State {
        let mut state = state;
        loop {
            match state.open {
                Open::Block(number) => match self.block(usize::from(number), state.depth) {
                    0 => state = State::default(),
                    depth => return State { depth, ..state },
                },
                Open::Quote(number) => {
                    if !self.quote(usize::from(number), self.at) {
                        return state;
                    }
                    state = State::default();
                }
                _ => {
                    if self.at == 0 {
                        self.line_start();
                    }
                    state = self.plain();
                    if state == State::default() {
                        return state;
                    }
                }
            }
        }
    }

    /// Keys and sections at the start of a line.
    fn line_start(&mut self) {
        let text = self.text;
        let indent = text.len() - text.trim_start().len();
        let content = text[indent..].trim_end();
        match self.language.kind {
            Kind::Ini => {
                let is_comment = |mark: &String| content.starts_with(mark.as_str());
                if self.language.comments.iter().any(is_comment) {
                    return;
                }
                if content.starts_with('[') {
                    let end = content.find(']').map_or(content.len(), |end| {
                        end + content[end..].bytes().take_while(|b| *b == b']').count()
                    });
                    self.at = indent;
                    self.take(end, Style::Heading);
                } else if let Some(end) = content.find(['=', ':']) {
                    self.at = indent;
                    self.take(content[..end].trim_end().len(), Style::Key);
                }
            }
            Kind::Keys if self.language.name == "YAML" => {
                let mut start = indent;
                while text[start..].starts_with("- ") {
                    start += 2;
                    start += text[start..].len() - text[start..].trim_start().len();
                }
                let content = &text[start..];
                if content.starts_with(['"', '\'', '#', '{', '[']) {
                    return;
                }
                let end = content
                    .find(": ")
                    .or_else(|| content.trim_end().strip_suffix(':').map(str::len));
                if let Some(end) = end {
                    self.at = start;
                    self.take(end, Style::Key);
                }
            }
            _ => {}
        }
    }

    /// Up to something that may go on in the next line, which is returned.
    fn plain(&mut self) -> State {
        let language = self.language;
        while let Some(char) = self.rest().chars().next() {
            if char.is_whitespace() {
                self.at += char.len_utf8();
                continue;
            }
            if self.comment() {
                break;
            }
            if let Some(number) = language.blocks.iter().position(|b| self.has(&b.open)) {
                self.take(language.blocks[number].open.len(), Style::Comment);
                return State {
                    open: Open::Block(number as u8),
                    depth: 1,
                };
            }
            if let Some(number) = language.quotes.iter().position(|q| self.has(&q.open)) {
                let start = self.at;
                if language.quotes[number].char && !self.is_char_literal() {
                    // A lifetime of Rust.
                    self.at += 1;
                    let length = self.word();
                    self.add(start..self.at + length, Style::Variable);
                    self.at += length;
                    continue;
                }
                self.take(language.quotes[number].open.len(), Style::String);
                if !self.quote(number, start) {
                    return State {
                        open: Open::Quote(number as u8),
                        depth: 0,
                    };
                }
                continue;
            }
            if self.preprocessor() || self.attribute() || self.variable() {
                continue;
            }
            if char.is_ascii_digit() {
                self.number();
            } else if language.is_word(char) {
                self.identifier();
            } else if language.kind == Kind::Css && (char == '#' || char == '.') {
                self.css_selector();
            } else {
                self.at += char.len_utf8();
            }
        }
        State::default()
    }

    fn comment(&mut self) -> bool {
        let is_here = |mark: &&String| {
            // In a shell, `$#` and `a#b` are no comments.
            let free = mark.as_str() != "#" && mark.as_str() != "%"
                || self
                    .before()
                    .is_none_or(|char| char.is_whitespace() || ";,(){}[]".contains(char));
            free && self.has(mark)
        };
        let found = self.language.comments.iter().find(is_here).is_some();
        if found {
            self.take_rest(Style::Comment);
        }
        found
    }

    /// How many comments are still open at the end of the line.
    fn block(&mut self, number: usize, depth: u8) -> u8 {
        let block = &self.language.blocks[number];
        let start = self.at;
        let mut depth = depth;
        while depth != 0 {
            let Some(char) = self.rest().chars().next() else {
                break;
            };
            if self.rest().starts_with(&block.close) {
                depth -= 1;
                self.at += block.close.len();
            } else if block.nested && self.rest().starts_with(&block.open) {
                depth = depth.saturating_add(1);
                self.at += block.open.len();
            } else {
                self.at += char.len_utf8();
            }
        }
        self.add(start..self.at, Style::Comment);
        depth
    }

    /// `'a'` and `'\n'`, but not `'a` alone.
    fn is_char_literal(&self) -> bool {
        let mut chars = self.rest().chars().skip(1);
        match chars.next() {
            Some('\\') => true,
            Some(_) => chars.next() == Some('\''),
            None => false,
        }
    }

    /// Whether the string ends in this line. `start` is where it began.
    fn quote(&mut self, number: usize, start: usize) -> bool {
        let quote = &self.language.quotes[number];
        let mut from = self.at;
        loop {
            let Some(char) = self.rest().chars().next() else {
                self.add(from..self.at, Style::String);
                return !quote.multiline;
            };
            if Some(char) == quote.escape {
                self.add(from..self.at, Style::String);
                let mut length = char.len_utf8();
                match self.rest()[length..].chars().next() {
                    Some(next) => length += next.len_utf8(),
                    None => {
                        // The line break is escaped, so the string goes on.
                        self.take(length, Style::Escape);
                        return false;
                    }
                }
                self.take(length, Style::Escape);
                from = self.at;
            } else if self.rest().starts_with(&quote.close) {
                self.at += quote.close.len();
                let is_key =
                    self.language.kind == Kind::Keys && self.rest().trim_start().starts_with(':');
                if is_key {
                    self.spans.retain(|span| span.range.start < start);
                    self.add(start..self.at, Style::Key);
                } else {
                    self.add(from..self.at, Style::String);
                }
                return true;
            } else {
                self.at += char.len_utf8();
            }
        }
    }

    fn preprocessor(&mut self) -> bool {
        let Some(mark) = &self.language.preprocessor else {
            return false;
        };
        if !self.rest().starts_with(mark.as_str()) || !self.text[..self.at].trim().is_empty() {
            return false;
        }
        let rest = &self.rest()[mark.len()..];
        let name = rest.trim_start();
        let word = name.find(|c| !is_word(c)).unwrap_or(name.len());
        self.take(
            mark.len() + rest.len() - name.len() + word,
            Style::Preprocessor,
        );
        // `#include <file>`
        let gap = self.rest().len() - self.rest().trim_start().len();
        if self.rest()[gap..].starts_with('<')
            && let Some(end) = self.rest().find('>')
        {
            self.at += gap;
            self.take(end + 1 - gap, Style::String);
        }
        true
    }

    fn attribute(&mut self) -> bool {
        for (open, close) in &self.language.attributes {
            if !self.rest().starts_with(open.as_str()) {
                continue;
            }
            let inside = &self.rest()[open.len()..];
            let length = if close.is_empty() {
                inside
                    .find(|c| !is_word(c) && c != '.')
                    .unwrap_or(inside.len())
            } else if open.len() == 1 && !inside.starts_with(|c: char| c.is_alphabetic()) {
                continue; // an index such as `[0]`
            } else {
                // The end of the attribute, which can have brackets of its own.
                let mut depth = 1;
                let end = inside.char_indices().find(|(_, char)| {
                    depth += i32::from(open.ends_with(*char)) - i32::from(close.starts_with(*char));
                    depth == 0
                });
                end.map_or(inside.len(), |(index, char)| index + char.len_utf8())
            };
            if length == 0 {
                continue;
            }
            self.take(open.len() + length, Style::Preprocessor);
            return true;
        }
        false
    }

    fn variable(&mut self) -> bool {
        let found = |mark: &&String| self.rest().starts_with(mark.as_str());
        let Some(mark) = self.language.variables.iter().find(found) else {
            return false;
        };
        let inside = &self.rest()[mark.len()..];
        let word = inside.find(|c| !is_word(c)).unwrap_or(inside.len());
        let mut length = mark.len() + word;
        let name = &self.rest()[..length];
        let style = if self.language.words.contains_key(&name.to_lowercase()) {
            Style::Constant
        } else {
            Style::Variable
        };
        if word == 0 {
            // `${name}` and `$(name)`, or a sign such as `$?`.
            let close = match inside.chars().next() {
                Some('{') => '}',
                Some('(') if self.language.tabs => ')',
                Some(char) if "?#@*!$-%".contains(char) && mark != "\\" => {
                    self.take(mark.len() + 1, style);
                    return true;
                }
                _ => return false,
            };
            length = inside
                .find(close)
                .map_or(self.rest().len(), |end| mark.len() + end + 1);
        } else if mark == "%" && inside[word..].starts_with('%') {
            length += 1;
        }
        self.take(length, style);
        true
    }

    fn number(&mut self) {
        let rest = self.rest().as_bytes();
        let hex = rest.len() > 1 && rest[0] == b'0' && matches!(rest[1], b'x' | b'X');
        let mut length = 1;
        while length < rest.len() {
            let byte = rest[length];
            let next_is_digit = rest.get(length + 1).is_some_and(u8::is_ascii_digit);
            let is_part = byte.is_ascii_alphanumeric()
                || byte == b'_'
                || byte == b'.' && next_is_digit
                || matches!(byte, b'+' | b'-')
                    && !hex
                    && matches!(rest[length - 1], b'e' | b'E')
                    && next_is_digit;
            if !is_part {
                break;
            }
            length += 1;
        }
        self.take(length, Style::Number);
    }

    fn identifier(&mut self) {
        let language = self.language;
        let mut length = self.word();
        let word = &self.rest()[..length];
        let style = if language.ignore_case || language.kind == Kind::Log {
            language.words.get(&word.to_lowercase())
        } else {
            language.words.get(word)
        };
        let after = self.rest()[length..].trim_start();
        let style = match (style, language.kind) {
            (Some(style), _) => Some(*style),
            (None, Kind::Css) => {
                let line = self.text.trim_end();
                if line.ends_with(['{', ',']) {
                    Some(Style::Tag)
                } else {
                    after.starts_with(':').then_some(Style::Key)
                }
            }
            (None, Kind::Plain) if after.starts_with('(') => Some(Style::Function),
            (None, Kind::Plain) if after.starts_with("!(") && language.name == "Rust" => {
                length += 1;
                Some(Style::Function)
            }
            _ => None,
        };
        match style {
            Some(style) => self.take(length, style),
            None => self.at += length.max(1),
        }
    }

    fn css_selector(&mut self) {
        self.at += 1;
        let length = self.word();
        self.at -= 1;
        let is_selector = self.text.trim_end().ends_with(['{', ',']);
        let style = if is_selector {
            Style::Tag
        } else {
            Style::Number
        };
        if length == 0 || self.rest().starts_with('.') && !is_selector {
            self.at += 1;
        } else {
            self.take(length + 1, style);
        }
    }

    fn markup(&mut self, state: State) -> State {
        let mut state = state;
        while let Some(char) = self.rest().chars().next() {
            match state.open {
                Open::Block(number) => match self.block(usize::from(number), state.depth) {
                    0 => state = State::default(),
                    depth => return State { depth, ..state },
                },
                Open::TagValue(mark) => {
                    let end = self.rest().find(char::from(mark));
                    let length = end.map_or(self.rest().len(), |end| end + 1);
                    self.take(length, Style::String);
                    if end.is_none() {
                        return state;
                    }
                    state.open = Open::Tag;
                }
                Open::Tag => match char {
                    '>' => {
                        self.take(1, Style::Tag);
                        state.open = Open::Nothing;
                    }
                    '"' | '\'' => {
                        self.take(1, Style::String);
                        state.open = Open::TagValue(char as u8);
                    }
                    '/' | '?' => self.take(1, Style::Tag),
                    _ if is_name(char) => {
                        let rest = self.rest();
                        let length = rest.find(|c| !is_name(c)).unwrap_or(rest.len());
                        self.take(length, Style::Key);
                    }
                    _ => self.at += char.len_utf8(),
                },
                _ => {
                    if self.rest().starts_with("<!--") {
                        self.take(4, Style::Comment);
                        state = State {
                            open: Open::Block(0),
                            depth: 1,
                        };
                    } else if char == '<' {
                        let name = self.rest()[1..].trim_start_matches(['/', '!', '?']);
                        let marks = self.rest().len() - name.len();
                        let length = name.find(|c| !is_name(c)).unwrap_or(name.len());
                        if length == 0 {
                            self.at += 1;
                        } else {
                            self.take(marks + length, Style::Tag);
                            state.open = Open::Tag;
                        }
                    } else if char == '&' {
                        let end = self.rest().find(';').filter(|end| *end < 12);
                        match end {
                            Some(end) => self.take(end + 1, Style::Escape),
                            None => self.at += 1,
                        }
                    } else {
                        self.at += char.len_utf8();
                    }
                }
            }
        }
        state
    }

    fn markdown(&mut self, state: State) -> State {
        let content = self.text.trim_start();
        let indent = self.text.len() - content.len();
        let fence = content.chars().next().filter(|c| "`~".contains(*c));
        let fence_length = content.chars().take_while(|c| Some(*c) == fence).count();
        if let Open::Fence(mark) = state.open {
            let closes = fence == Some(char::from(mark))
                && usize::from(state.depth) <= fence_length
                && content[fence_length..].trim().is_empty();
            self.take_rest(Style::Code);
            return if closes { State::default() } else { state };
        }
        if 3 <= fence_length
            && let Some(mark) = fence
        {
            self.take_rest(Style::Code);
            return State {
                open: Open::Fence(mark as u8),
                depth: fence_length.min(255) as u8,
            };
        }
        let hashes = content.bytes().take_while(|b| *b == b'#').count();
        if (1..=6).contains(&hashes) && content[hashes..].starts_with([' ', '\t']) {
            self.take_rest(Style::Heading);
            return State::default();
        }
        if content.starts_with('>') {
            self.at = indent;
            self.take(1, Style::Comment);
        } else {
            let digits = content.bytes().take_while(u8::is_ascii_digit).count();
            let mark = &content[digits..];
            let is_item = digits == 0 && ["- ", "* ", "+ "].iter().any(|m| mark.starts_with(m))
                || (1..=9).contains(&digits) && [". ", ") "].iter().any(|m| mark.starts_with(m));
            if is_item {
                self.at = indent;
                self.take(digits + 1, Style::Keyword);
            }
        }
        self.markdown_text();
        State::default()
    }

    fn markdown_text(&mut self) {
        while let Some(char) = self.rest().chars().next() {
            let rest = self.rest();
            let open = rest.chars().take_while(|c| *c == char).count();
            let word_before = self.before().is_some_and(is_word);
            match char {
                '\\' => self.at += rest.char_indices().nth(2).map_or(rest.len(), |(at, _)| at),
                '`' => {
                    let mark = &rest[..open];
                    match rest[open..].find(mark) {
                        Some(end) => self.take(end + 2 * open, Style::Code),
                        None => self.at += open,
                    }
                }
                '*' | '_' if open <= 3 && !(char == '_' && word_before) => {
                    let mark = &rest[..open];
                    let inside = &rest[open..];
                    let end = inside
                        .find(mark)
                        .filter(|end| *end != 0 && !inside.starts_with(' '))
                        .filter(|end| !inside[..*end].ends_with(' '));
                    match end {
                        Some(end) if open == 1 => self.take(end + 2, Style::Emphasis),
                        Some(end) => self.take(end + 2 * open, Style::Strong),
                        None => self.at += open,
                    }
                }
                '[' => {
                    let target = rest.find("](").and_then(|middle| {
                        let end = rest[middle..].find(')')?;
                        Some(middle + end + 1)
                    });
                    match target {
                        Some(end) => self.take(end, Style::Link),
                        None => self.at += 1,
                    }
                }
                'h' if !word_before
                    && (rest.starts_with("https://") || rest.starts_with("http://")) =>
                {
                    let end = rest
                        .find(|c: char| c.is_whitespace() || "<>\"')".contains(c))
                        .unwrap_or(rest.len());
                    self.take(end, Style::Link);
                }
                _ => self.at += char.len_utf8(),
            }
        }
    }

    fn diff(&mut self) {
        let heads = [
            "diff ",
            "index ",
            "+++",
            "---",
            "new file",
            "deleted file",
            "rename ",
        ];
        let style = if heads.iter().any(|head| self.text.starts_with(head)) {
            Style::Preprocessor
        } else {
            match self.text.bytes().next() {
                Some(b'@') => Style::Heading,
                Some(b'+' | b'>') => Style::Added,
                Some(b'-' | b'<') => Style::Removed,
                _ => return,
            }
        };
        self.take_rest(style);
    }
}

fn is_name(char: char) -> bool {
    is_word(char) || "-:.@".contains(char)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::syntax::Languages;
    use Style::*;

    fn check(language: &str, text: &str, expected: &[&[(&str, Style)]]) {
        let language = Languages::load(None).by_name(language).expect("known");
        let mut state = State::default();
        for (line, expected) in text.lines().zip(expected) {
            let mut spans = Vec::new();
            state = language.highlight(line, state, &mut spans);
            let found: Vec<(&str, Style)> = spans
                .iter()
                .map(|span| (&line[span.range.clone()], span.style))
                .collect();
            assert_eq!(found, *expected, "{}: {line}", language.name);
        }
    }

    #[test]
    fn code() {
        check(
            "Rust",
            "fn f<'a>(x: &'a str) { // c\nlet s = \"a\\nb\"; '\\'' 'x'\n/* a /* b */\nc */ 1.5e-3 0..2\n#[derive(A)] r#\"x\n\"# println!(x)",
            &[
                &[
                    ("fn", Keyword),
                    ("'a", Variable),
                    ("'a", Variable),
                    ("str", Type),
                    ("// c", Comment),
                ],
                &[
                    ("let", Keyword),
                    ("\"a", String),
                    ("\\n", Escape),
                    ("b\"", String),
                    ("'", String),
                    ("\\'", Escape),
                    ("'", String),
                    ("'x'", String),
                ],
                &[("/* a /* b */", Comment)],
                &[
                    ("c */", Comment),
                    ("1.5e-3", Number),
                    ("0", Number),
                    ("2", Number),
                ],
                &[("#[derive(A)]", Preprocessor), ("r#\"x", String)],
                &[("\"#", String), ("println!", Function)],
            ],
        );
        check(
            "C",
            "#include <a.h>\n  # define X\nchar c = 'a';\n\"a\\",
            &[
                &[("#include", Preprocessor), ("<a.h>", String)],
                &[("# define", Preprocessor)],
                &[("char", Type), ("'a'", String)],
                &[("\"a", String), ("\\", Escape)],
            ],
        );
        check(
            "Python",
            "def f(): # c\n\"\"\"a\nb\"\"\" @x",
            &[
                &[("def", Keyword), ("f", Function), ("# c", Comment)],
                &[("\"\"\"a", String)],
                &[("b\"\"\"", String), ("@x", Preprocessor)],
            ],
        );
    }

    #[test]
    fn scripts() {
        check(
            "Shell",
            "if [ $# -gt ${x} ]; then # c",
            &[&[
                ("if", Keyword),
                ("$#", Variable),
                ("${x}", Variable),
                ("then", Keyword),
                ("# c", Comment),
            ]],
        );
        check(
            "PowerShell",
            "If ($a -eq $True) { Get-Item }",
            &[&[
                ("If", Keyword),
                ("$a", Variable),
                ("-eq", Keyword),
                ("$True", Constant),
            ]],
        );
        check(
            "Batch",
            "REM text\necho %PATH% remote",
            &[
                &[("REM text", Comment)],
                &[("echo", Keyword), ("%PATH%", Variable)],
            ],
        );
    }

    #[test]
    fn data() {
        check(
            "JSON",
            "{\"a\\n\": \"b\", \"c\": true, 12}",
            &[&[
                ("\"a\\n\"", Key),
                ("\"b\"", String),
                ("\"c\"", Key),
                ("true", Constant),
                ("12", Number),
            ]],
        );
        check(
            "YAML",
            "- name: x # c\nlist:\n  - 'a: b'",
            &[
                &[("name", Key), ("# c", Comment)],
                &[("list", Key)],
                &[("'a: b'", String)],
            ],
        );
        check(
            "INI",
            "[a]\nkey = 1\n; x = y",
            &[
                &[("[a]", Heading)],
                &[("key", Key), ("1", Number)],
                &[("; x = y", Comment)],
            ],
        );
    }

    #[test]
    fn documents() {
        check(
            "HTML",
            "<a href=\"x\ny\">&amp;</a><!-- c\n-->",
            &[
                &[("<a", Tag), ("href", Key), ("\"x", String)],
                &[
                    ("y\"", String),
                    (">", Tag),
                    ("&amp;", Escape),
                    ("</a>", Tag),
                    ("<!-- c", Comment),
                ],
                &[("-->", Comment)],
            ],
        );
        check(
            "Markdown",
            "# Title\n- a **b** `c` [d](e)\n```rust\nx\n```\nsnake_case_name *i*",
            &[
                &[("# Title", Heading)],
                &[
                    ("-", Keyword),
                    ("**b**", Strong),
                    ("`c`", Code),
                    ("[d](e)", Link),
                ],
                &[("```rust", Code)],
                &[("x", Code)],
                &[("```", Code)],
                &[("*i*", Emphasis)],
            ],
        );
        check(
            "CSS",
            "a.b, #c {\n  color: #fff; margin: 0.5em;",
            &[
                &[("a.b", Tag), ("#c", Tag)],
                &[
                    ("color", Key),
                    ("#fff", Number),
                    ("margin", Key),
                    ("0.5em", Number),
                ],
            ],
        );
    }

    /// Whatever the text is, the parts must be in order and lie between characters.
    #[test]
    fn strange_texts_do_no_harm() {
        let pieces = [
            "\"", "'", "\\", "/*", "*/", "<", ">", "&", "`", "```", "#", "ä", "😀", "$", "${", "%",
            "[", "]", "(", " ", "1", "a", "r#\"", "<!--", "**", "_", "-", ":", "=", "@", "\u{0}",
        ];
        let languages = Languages::load(None);
        let mut seed = 7usize;
        for name in languages.names() {
            let language = languages.by_name(name).expect("listed");
            let mut state = State::default();
            for _ in 0..400 {
                let mut line = std::string::String::new();
                for _ in 0..seed % 12 {
                    seed = seed
                        .wrapping_mul(6_364_136_223_846_793_005)
                        .wrapping_add(1_442_695);
                    line.push_str(pieces[(seed >> 33) % pieces.len()]);
                }
                seed = seed.wrapping_add(1);
                let mut spans = Vec::new();
                state = language.highlight(&line, state, &mut spans);
                let mut end = 0;
                for span in spans {
                    assert!(end <= span.range.start, "{name}: {line}");
                    assert!(line.get(span.range.clone()).is_some(), "{name}: {line}");
                    end = span.range.end;
                }
            }
        }
    }
}
