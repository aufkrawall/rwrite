//! Reads Markdown as CommonMark describes it, with the tables, tasks and crossed out text of
//! GitHub.

use std::collections::HashMap;

use super::{
    Align, Block, DEEPEST, Item, Line, SpanStyle, decode_entities, entity_at, html, plain, push,
    safe_address, trim,
};

/// The addresses that a text defines at one place and uses at others, such as `[name]: https://…`.
type Definitions = HashMap<String, String>;

pub fn read(text: &str) -> Vec<Block> {
    let text = text.replace("\r\n", "\n").replace('\r', "\n");
    let mut lines: Vec<&str> = text.split('\n').collect();
    let mut blocks = Vec::new();
    // Data about the page, which many programs put at the start.
    if lines[0].trim_end() == "---"
        && lines.get(1).is_some_and(|line| line.contains(':'))
        && let Some(end) = lines[1..].iter().position(|line| line.trim_end() == "---")
    {
        blocks.push(Block::Code {
            language: "yaml".to_owned(),
            text: lines[1..=end].join("\n"),
        });
        lines.drain(..end + 2);
    }
    let reader = Reader {
        definitions: definitions(&lines),
    };
    reader.blocks(&lines, 0, &mut blocks);
    blocks
}

/// Text without blocks, on one line or several.
pub fn read_line(text: &str) -> Line {
    inline(text, &Definitions::new())
}

/// The columns before the text. A tab goes to the next multiple of 4.
fn indent(line: &str) -> usize {
    let mut columns = 0;
    for byte in line.bytes() {
        match byte {
            b' ' => columns += 1,
            b'\t' => columns += 4 - columns % 4,
            _ => break,
        }
    }
    columns
}

/// The line without `columns` of its indentation, or without all of it if there is less.
fn dedent(line: &str, columns: usize) -> String {
    let have = indent(line);
    let content = line.trim_start_matches([' ', '\t']);
    " ".repeat(have.saturating_sub(columns)) + content
}

fn is_blank(line: &str) -> bool {
    line.trim().is_empty()
}

/// The character, the length and what stands behind the start of code.
fn fence(line: &str) -> Option<(char, usize, &str)> {
    let content = line.trim_start();
    let mark = content
        .chars()
        .next()
        .filter(|char| matches!(char, '`' | '~'))?;
    let info = content.trim_start_matches(mark);
    let length = content.len() - info.len();
    let is_fence = 3 <= length && indent(line) < 4 && !(mark == '`' && info.contains('`'));
    is_fence.then_some((mark, length, info.trim()))
}

fn is_rule(line: &str) -> bool {
    let mut marks = line.chars().filter(|char| !char.is_whitespace());
    let Some(first) = marks.next().filter(|char| matches!(char, '-' | '*' | '_')) else {
        return false;
    };
    let mut count = 1;
    for mark in marks {
        if mark != first {
            return false;
        }
        count += 1;
    }
    3 <= count && indent(line) < 4
}

fn heading(line: &str) -> Option<(u8, &str)> {
    let content = line.trim();
    let text = content.trim_start_matches('#');
    let level = content.len() - text.len();
    let is_heading = (1..=6).contains(&level)
        && (text.is_empty() || text.starts_with([' ', '\t']))
        && indent(line) < 4;
    if !is_heading {
        return None;
    }
    // Marks at the end count only behind a space.
    let start = text.trim_end_matches('#');
    let text = if start.is_empty() || start.ends_with([' ', '\t']) {
        start
    } else {
        text
    };
    Some((level as u8, text.trim()))
}

/// What begins an item of a list.
#[derive(Clone, Copy)]
struct Mark {
    /// The point, or what stands behind the number.
    kind: char,
    number: Option<u32>,
    /// The columns before the text of the item.
    width: usize,
    is_empty: bool,
}

fn list_mark(line: &str) -> Option<Mark> {
    let before = indent(line);
    let content = line.trim_start();
    let digits = content.bytes().take_while(u8::is_ascii_digit).count();
    let (kind, number) = if digits == 0 {
        let kind = content
            .chars()
            .next()
            .filter(|c| matches!(c, '-' | '+' | '*'))?;
        (kind, None)
    } else {
        let kind = content[digits..].chars().next();
        let kind = kind.filter(|char| matches!(char, '.' | ')'))?;
        let number = content[..digits].parse().ok().filter(|_| digits < 10)?;
        (kind, Some(number))
    };
    let rest = &content[digits + 1..];
    let is_empty = is_blank(rest);
    if before > 3 || !is_empty && !rest.starts_with([' ', '\t']) || is_rule(line) {
        return None;
    }
    let spaces = indent(rest);
    // More than 4 belong to code in the item.
    let spaces = if is_empty || 4 < spaces { 1 } else { spaces };
    Some(Mark {
        kind,
        number,
        width: before + digits + 1 + spaces,
        is_empty,
    })
}

/// Where an element of HTML that stands on lines of its own ends.
enum HtmlEnd {
    Blank,
    With(String),
}

fn html_start(line: &str) -> Option<HtmlEnd> {
    let content = line.trim_start();
    if !content.starts_with('<') || 3 < indent(line) {
        return None;
    }
    if content.starts_with("<!--") {
        return Some(HtmlEnd::With("-->".to_owned()));
    }
    let name = content[1..].trim_start_matches('/');
    let end = name.find(|char: char| !char.is_ascii_alphanumeric());
    let name = name[..end.unwrap_or(name.len())].to_ascii_lowercase();
    if ["pre", "script", "style", "textarea"].contains(&name.as_str()) {
        return Some(HtmlEnd::With(format!("</{name}>")));
    }
    let is_picture = matches!(name.as_str(), "picture" | "source");
    (html::is_block(&name) || is_picture || content.starts_with("<!")).then_some(HtmlEnd::Blank)
}

/// Whether a line begins something else within a paragraph.
fn interrupts(line: &str) -> bool {
    let is_item = |mark: Mark| !mark.is_empty && mark.number.is_none_or(|number| number == 1);
    indent(line) < 4
        && (line.trim_start().starts_with('>')
            || heading(line).is_some()
            || fence(line).is_some()
            || is_rule(line)
            || list_mark(line).is_some_and(is_item)
            || html_start(line).is_some())
}

/// The name and the address of a line such as `[name]: https://example.org "Title"`.
fn definition(line: &str) -> Option<(String, String)> {
    let content = line.trim_start().strip_prefix('[')?;
    let end = content.find("]:")?;
    let label = &content[..end];
    if 3 < indent(line) || is_blank(label) || label.starts_with('^') || label.contains('[') {
        return None;
    }
    let (address, rest) = target(content[end + 2..].trim())?;
    let rest = rest.trim();
    let is_title = rest.is_empty()
        || 1 < rest.len() && rest.starts_with(['"', '\'', '(']) && rest.ends_with(['"', '\'', ')']);
    is_title.then(|| (label_key(label), address))
}

fn label_key(label: &str) -> String {
    let words: Vec<&str> = label.split_whitespace().collect();
    words.join(" ").to_lowercase()
}

fn definitions(lines: &[&str]) -> Definitions {
    let mut found = Definitions::new();
    let mut open: Option<(char, usize)> = None;
    for line in lines {
        match (fence(line), open) {
            (Some((mark, length, "")), Some((opened, least))) if mark == opened => {
                if least <= length {
                    open = None;
                }
            }
            (Some((mark, length, _)), None) => open = Some((mark, length)),
            (_, None) => {
                if let Some((label, address)) = definition(line.trim_start_matches(['>', ' '])) {
                    found.entry(label).or_insert(address);
                }
            }
            _ => {}
        }
    }
    found
}

/// The cells of a row.
fn cells(line: &str) -> Vec<String> {
    let line = line.trim();
    let line = line.strip_prefix('|').unwrap_or(line);
    let mut cells = vec![String::new()];
    let mut is_marked = false;
    for char in line.chars() {
        let last = cells.last_mut().expect("never empty");
        if char == '|' && !is_marked {
            cells.push(String::new());
        } else {
            if char == '|' {
                last.pop(); // the `\` was only for the table
            }
            last.push(char);
        }
        is_marked = char == '\\' && !is_marked;
    }
    if 1 < cells.len() && cells.last().is_some_and(|cell| is_blank(cell)) {
        cells.pop();
    }
    cells
}

/// The line below the heading of a table.
fn alignments(line: &str) -> Option<Vec<Align>> {
    if !line.contains('-') || !line.contains(['|', ':']) || 3 < indent(line) {
        return None;
    }
    cells(line)
        .iter()
        .map(|cell| {
            let cell = cell.trim();
            let inside = cell.strip_prefix(':').unwrap_or(cell);
            let inside = inside.strip_suffix(':').unwrap_or(inside);
            let is_line = !inside.is_empty() && inside.bytes().all(|byte| byte == b'-');
            is_line.then_some(match (cell.starts_with(':'), cell.ends_with(':')) {
                (true, true) => Align::Center,
                (false, true) => Align::Right,
                _ => Align::Left,
            })
        })
        .collect()
}

struct Reader {
    definitions: Definitions,
}

impl Reader {
    fn line(&self, text: &str) -> Line {
        inline(text, &self.definitions)
    }

    fn blocks(&self, lines: &[&str], depth: usize, blocks: &mut Vec<Block>) {
        if DEEPEST < depth {
            let line = self.line(&lines.join("\n"));
            if !line.is_empty() {
                blocks.push(Block::Paragraph(line));
            }
            return;
        }
        let mut at = 0;
        while at < lines.len() {
            let line = lines[at];
            if is_blank(line) {
                at += 1;
            } else if 4 <= indent(line) {
                let is_part = |line: &&&str| is_blank(line) || 4 <= indent(line);
                let count = lines[at..].iter().take_while(is_part).count();
                let code: Vec<String> = lines[at..at + count]
                    .iter()
                    .map(|line| dedent(line, 4))
                    .collect();
                blocks.push(Block::Code {
                    language: String::new(),
                    text: code.join("\n").trim_end().to_owned(),
                });
                at += count;
            } else if let Some((mark, length, info)) = fence(line) {
                let is_end = |line: &&str| {
                    fence(line).is_some_and(|(other, count, info)| {
                        other == mark && length <= count && info.is_empty()
                    })
                };
                let inside = &lines[at + 1..];
                let count = inside.iter().position(is_end).unwrap_or(inside.len());
                let code: Vec<String> = inside[..count]
                    .iter()
                    .map(|code| {
                        // Tabs in code stay, unless the whole code is indented.
                        if indent(line) == 0 {
                            (*code).to_owned()
                        } else {
                            dedent(code, indent(line))
                        }
                    })
                    .collect();
                let language = info.split([' ', ',', '{']).next().unwrap_or_default();
                blocks.push(Block::Code {
                    language: decode_entities(language),
                    text: code.join("\n"),
                });
                at += count + 2;
            } else if let Some((level, text)) = heading(line) {
                blocks.push(Block::Heading(level, self.line(text)));
                at += 1;
            } else if is_rule(line) {
                blocks.push(Block::Rule);
                at += 1;
            } else if line.trim_start().starts_with('>') {
                at += self.quote(&lines[at..], depth, blocks);
            } else if let Some(mark) = list_mark(line) {
                at += self.list(&lines[at..], mark, depth, blocks);
            } else if let Some(end) = html_start(line) {
                let count = match end {
                    HtmlEnd::Blank => lines[at..].iter().position(|line| is_blank(line)),
                    HtmlEnd::With(end) => lines[at..]
                        .iter()
                        .position(|line| line.to_ascii_lowercase().contains(&end))
                        .map(|last| last + 1),
                };
                let count = count.unwrap_or(lines.len() - at);
                blocks.extend(html::read(&lines[at..at + count].join("\n")));
                at += count;
            } else if definition(line).is_some() {
                at += 1;
            } else if let Some(count) = self.table(&lines[at..], blocks) {
                at += count;
            } else {
                at += self.paragraph(&lines[at..], blocks);
            }
        }
    }

    /// Each of these returns how many lines it has read.
    fn quote(&self, lines: &[&str], depth: usize, blocks: &mut Vec<Block>) -> usize {
        let mut inside: Vec<&str> = Vec::new();
        for line in lines {
            let content = line.trim_start();
            if let Some(content) = content.strip_prefix('>').filter(|_| indent(line) < 4) {
                inside.push(content.strip_prefix(' ').unwrap_or(content));
            } else {
                // The mark may be missing within a paragraph.
                let goes_on = inside.last().is_some_and(|last| {
                    !is_blank(last) && fence(last).is_none() && heading(last).is_none()
                });
                if is_blank(line) || !goes_on || interrupts(line) {
                    break;
                }
                inside.push(content);
            }
        }
        let mut quoted = Vec::new();
        self.blocks(&inside, depth + 1, &mut quoted);
        blocks.push(Block::Quote(quoted));
        inside.len()
    }

    fn list(&self, lines: &[&str], first: Mark, depth: usize, blocks: &mut Vec<Block>) -> usize {
        let mut items = Vec::new();
        let mut at = 0;
        while let Some(line) = lines.get(at) {
            let same = |mark: &Mark| {
                mark.kind == first.kind && mark.number.is_some() == first.number.is_some()
            };
            let Some(mark) = list_mark(line).filter(same) else {
                break;
            };
            // The mark becomes spaces, which `dedent` takes away.
            let start = line.trim_start();
            let length = start.bytes().take_while(u8::is_ascii_digit).count() + 1;
            let mut inside = vec![if mark.is_empty {
                String::new()
            } else {
                let before = indent(line) + length;
                dedent(&(" ".repeat(before) + &start[length..]), mark.width)
            }];
            at += 1;
            let mut open = fence(&inside[0]).map(|(mark, length, _)| (mark, length));
            while let Some(line) = lines.get(at) {
                let last_is_blank = inside.last().is_some_and(|line| is_blank(line));
                if is_blank(line) {
                    if mark.is_empty && inside.len() == 1 {
                        break;
                    }
                    inside.push(String::new());
                } else if mark.width <= indent(line) {
                    let content = dedent(line, mark.width);
                    open = match (fence(&content), open) {
                        (Some((mark, length, _)), None) => Some((mark, length)),
                        (Some((mark, length, "")), Some(opened))
                            if mark == opened.0 && opened.1 <= length =>
                        {
                            None
                        }
                        (_, open) => open,
                    };
                    inside.push(content);
                } else if !last_is_blank
                    && open.is_none()
                    && !interrupts(line)
                    && list_mark(line).is_none()
                {
                    inside.push(line.trim_start().to_owned());
                } else {
                    break;
                }
                at += 1;
            }
            let task = [("[ ] ", false), ("[x] ", true), ("[X] ", true)]
                .into_iter()
                .find(|(mark, _)| inside[0].starts_with(mark));
            if let Some((mark, _)) = task {
                inside[0].drain(..mark.len());
            }
            let mut item = Item {
                done: task.map(|(_, done)| done),
                blocks: Vec::new(),
            };
            let inside: Vec<&str> = inside.iter().map(String::as_str).collect();
            self.blocks(&inside, depth + 1, &mut item.blocks);
            items.push(item);
            // The empty lines behind the item belong to nothing, and maybe the list goes on.
            while lines.get(at).is_some_and(|line| is_blank(line)) {
                at += 1;
            }
        }
        blocks.push(Block::List {
            start: first.number,
            items,
        });
        at
    }

    fn table(&self, lines: &[&str], blocks: &mut Vec<Block>) -> Option<usize> {
        let align = alignments(lines.get(1)?)?;
        let heading = cells(lines[0]);
        if !lines[0].contains('|') || heading.len() != align.len() {
            return None;
        }
        let count = lines[2..]
            .iter()
            .take_while(|line| !is_blank(line) && !interrupts(line))
            .count();
        let others = lines[2..2 + count].iter().map(|line| cells(line));
        let rows = std::iter::once(heading).chain(others).map(|mut row| {
            row.resize(align.len(), String::new());
            row.iter().map(|cell| self.line(cell.trim())).collect()
        });
        let rows = rows.collect();
        blocks.push(Block::Table { align, rows });
        Some(2 + count)
    }

    fn paragraph(&self, lines: &[&str], blocks: &mut Vec<Block>) -> usize {
        let mut count = 1;
        let mut level = None;
        while let Some(line) = lines.get(count) {
            let marks = line.trim();
            let is_underline = |mark: u8| !marks.is_empty() && marks.bytes().all(|b| b == mark);
            if indent(line) < 4 && (is_underline(b'=') || is_underline(b'-')) {
                level = Some(if is_underline(b'=') { 1 } else { 2 });
                break;
            }
            let is_table = || {
                lines
                    .get(count + 1)
                    .is_some_and(|next| alignments(next).is_some())
            };
            if is_blank(line) || interrupts(line) || line.contains('|') && is_table() {
                break;
            }
            count += 1;
        }
        let line = self.line(&lines[..count].join("\n"));
        match level {
            Some(level) => {
                blocks.push(Block::Heading(level, line));
                count + 1
            }
            None => {
                if !line.is_empty() {
                    blocks.push(Block::Paragraph(line));
                }
                count
            }
        }
    }
}

/// An address at the start of a text, and what comes behind it.
fn target(text: &str) -> Option<(String, &str)> {
    const MOST_PARENTHESES: usize = 32;
    let mut address = String::new();
    let mut chars = text.char_indices().peekable();
    let in_brackets = text.starts_with('<');
    if in_brackets {
        chars.next();
    }
    let mut depth = 0;
    let mut end = text.len();
    let mut is_closed = !in_brackets;
    while let Some((at, char)) = chars.next() {
        match char {
            '\\' => {
                let next = chars.next_if(|(_, next)| next.is_ascii_punctuation());
                address.push(next.map_or('\\', |(_, next)| next));
                continue;
            }
            '\n' if in_brackets => return None,
            '>' if in_brackets => {
                (end, is_closed) = (at + 1, true);
                break;
            }
            _ if in_brackets => {}
            '(' if depth == MOST_PARENTHESES => return None,
            '(' => depth += 1,
            ')' if depth == 0 => {
                end = at;
                break;
            }
            ')' => depth -= 1,
            _ if char.is_whitespace() => {
                end = at;
                break;
            }
            _ => {}
        }
        address.push(char);
    }
    let is_valid = is_closed && depth == 0 && (in_brackets || end != 0);
    is_valid.then(|| (decode_entities(&address), &text[end..]))
}

/// The address in the parentheses behind `[text]`, and the length with both parentheses.
fn link_target(text: &str) -> Option<(String, usize)> {
    let inside = text.strip_prefix('(')?;
    let trimmed = inside.trim_start();
    if trimmed.starts_with(')') {
        return Some((String::new(), text.len() - trimmed.len() + 1));
    }
    let (address, rest) = target(trimmed)?;
    let rest = rest.trim_start();
    let rest = match rest.chars().next()? {
        ')' => rest,
        open @ ('"' | '\'' | '(') => {
            let close = if open == '(' { ')' } else { open };
            let mut is_marked = false;
            let end = rest[1..].find(|char| {
                let is_end = char == close && !is_marked;
                is_marked = char == '\\' && !is_marked;
                is_end
            })?;
            rest[1 + end + 1..].trim_start()
        }
        _ => return None,
    };
    let length = text.len() - rest.len() + 1;
    rest.starts_with(')').then_some((address, length))
}

/// A piece of a line. Marks for bold and so on are text until their other half is found.
struct Piece {
    text: String,
    style: SpanStyle,
    run: Option<Run>,
}

/// Several `*`, `_` or `~`.
struct Run {
    mark: char,
    /// How many are not used yet, and how many there were.
    left: usize,
    length: usize,
    opens: bool,
    closes: bool,
}

struct Bracket {
    piece: usize,
    /// Where its text begins.
    start: usize,
    is_image: bool,
    is_active: bool,
}

/// A style for the pieces between two numbers.
struct Range {
    from: usize,
    to: usize,
    kind: Kind,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Kind {
    Bold,
    Italic,
    Strike,
}

/// Elements that make sense within a line. Others are text, such as the `<T>` of a program.
const ELEMENTS: &[&str] = &[
    "a", "abbr", "b", "big", "br", "center", "cite", "code", "del", "details", "dfn", "div", "em",
    "font", "i", "img", "ins", "kbd", "mark", "p", "picture", "q", "s", "samp", "small", "source",
    "span", "strike", "strong", "sub", "summary", "sup", "tt", "u", "var", "wbr",
];

struct Inline<'a> {
    text: &'a str,
    at: usize,
    pieces: Vec<Piece>,
    ranges: Vec<Range>,
    links: Vec<(usize, usize, String)>,
    brackets: Vec<Bracket>,
    /// The style from elements of HTML, and what it was before each of them.
    style: SpanStyle,
    elements: Vec<(String, SpanStyle)>,
    /// Numbers of `` ` `` that do not come again.
    missing: Vec<usize>,
}

fn inline(text: &str, definitions: &Definitions) -> Line {
    let mut inline = Inline {
        text,
        at: 0,
        pieces: Vec::new(),
        ranges: Vec::new(),
        links: Vec::new(),
        brackets: Vec::new(),
        style: SpanStyle::default(),
        elements: Vec::new(),
        missing: Vec::new(),
    };
    while inline.at < text.len() {
        inline.step(definitions);
    }
    inline.pair(0);
    inline.finish()
}

impl<'a> Inline<'a> {
    fn rest(&self) -> &'a str {
        &self.text[self.at..]
    }

    fn before(&self) -> Option<char> {
        self.text[..self.at].chars().next_back()
    }

    fn add(&mut self, text: &str) {
        let count = self.pieces.len();
        // Not behind a bracket or a link, where something else begins.
        let is_new = self.brackets.last().is_some_and(|b| b.piece + 1 == count)
            || self.links.last().is_some_and(|link| link.1 == count);
        match self.pieces.last_mut() {
            Some(last) if !is_new && last.run.is_none() && last.style == self.style => {
                last.text.push_str(text);
            }
            _ => self.pieces.push(Piece {
                text: text.to_owned(),
                style: self.style.clone(),
                run: None,
            }),
        }
    }

    /// Something with a style of its own.
    fn add_styled(&mut self, text: String, change: impl FnOnce(&mut SpanStyle)) {
        let mut style = self.style.clone();
        change(&mut style);
        self.pieces.push(Piece {
            text,
            style,
            run: None,
        });
    }

    fn step(&mut self, definitions: &Definitions) {
        let rest = self.rest();
        let Some(char) = rest.chars().next() else {
            return;
        };
        match char {
            '\\' => {
                let next = rest[1..].chars().next();
                match next.filter(|next| next.is_ascii_punctuation() || *next == '\n') {
                    Some('\n') => self.line_break(1),
                    Some(next) => {
                        self.add(next.encode_utf8(&mut [0; 4]));
                        self.at += 2;
                    }
                    None => {
                        self.add("\\");
                        self.at += 1;
                    }
                }
            }
            '\n' => {
                let before = &self.text[..self.at];
                if before.ends_with("  ") {
                    self.line_break(0);
                } else {
                    self.add(" ");
                    self.at += 1;
                }
                self.skip_spaces();
            }
            '`' => self.code(),
            '*' | '_' | '~' => self.run(char),
            '!' if rest.starts_with("![") => self.open_bracket(true),
            '[' => self.open_bracket(false),
            ']' => self.close_bracket(definitions),
            '<' => {
                if !self.element() {
                    self.add("<");
                    self.at += 1;
                }
            }
            '&' => {
                let (text, length) = entity_at(rest).unwrap_or_else(|| ("&".to_owned(), 1));
                self.add(&text);
                self.at += length;
            }
            'h' | 'w' if self.address() => {}
            _ => {
                let is_special = |char: char| {
                    matches!(
                        char,
                        '\\' | '\n'
                            | '`'
                            | '*'
                            | '_'
                            | '~'
                            | '!'
                            | '['
                            | ']'
                            | '<'
                            | '&'
                            | 'h'
                            | 'w'
                    )
                };
                let first = char.len_utf8();
                let end = rest[first..].find(is_special);
                let end = end.map_or(rest.len(), |end| end + first);
                self.add(&rest[..end]);
                self.at += end;
            }
        }
    }

    fn skip_spaces(&mut self) {
        let rest = self.rest();
        self.at += rest.len() - rest.trim_start_matches([' ', '\t']).len();
    }

    /// `marks` stand before the end of the line.
    fn line_break(&mut self, marks: usize) {
        if let Some(last) = self.pieces.last_mut().filter(|last| !last.style.code) {
            last.text.truncate(last.text.trim_end_matches(' ').len());
        }
        self.pieces.push(Piece {
            text: "\n".to_owned(),
            style: SpanStyle::default(),
            run: None,
        });
        self.at += marks + 1;
        self.skip_spaces();
    }

    fn code(&mut self) {
        let rest = self.rest();
        let count = rest.bytes().take_while(|byte| *byte == b'`').count();
        let marks = &rest[..count];
        let inside = &rest[count..];
        let mut from = 0;
        while !self.missing.contains(&count) {
            let Some(start) = inside[from..].find('`') else {
                break;
            };
            let start = from + start;
            let length = inside[start..]
                .bytes()
                .take_while(|byte| *byte == b'`')
                .count();
            from = start + length;
            if length == count {
                let mut text = inside[..start].replace('\n', " ");
                if text.starts_with(' ') && text.ends_with(' ') && !text.trim().is_empty() {
                    text = text[1..text.len() - 1].to_owned();
                }
                self.add_styled(text, |style| style.code = true);
                self.at += count + from;
                return;
            }
        }
        self.missing.push(count);
        self.add(marks);
        self.at += count;
    }

    fn run(&mut self, mark: char) {
        let rest = self.rest();
        let length = rest.len() - rest.trim_start_matches(mark).len();
        let (before, after) = (self.before(), rest[length..].chars().next());
        let is_space = |char: Option<char>| char.is_none_or(char::is_whitespace);
        let is_sign = |char: Option<char>| {
            char.is_some_and(|char| {
                char.is_ascii_punctuation() || !char.is_ascii() && !char.is_alphanumeric()
            })
        };
        let left = !is_space(after) && (!is_sign(after) || is_space(before) || is_sign(before));
        let right = !is_space(before) && (!is_sign(before) || is_space(after) || is_sign(after));
        let (opens, closes) = match mark {
            '_' => (
                left && (!right || is_sign(before)),
                right && (!left || is_sign(after)),
            ),
            // One alone often means "about".
            '~' => (left && length == 2, right && length == 2),
            _ => (left, right),
        };
        self.pieces.push(Piece {
            text: String::new(),
            style: self.style.clone(),
            run: Some(Run {
                mark,
                left: length,
                length,
                opens,
                closes,
            }),
        });
        self.at += length;
    }

    /// Finds the marks that belong together, among the pieces from `from` on.
    fn pair(&mut self, from: usize) {
        let mut open: Vec<usize> = Vec::new();
        // Below these numbers in `open`, nothing fits to a mark of this kind. Without it, a text
        // of many marks would take very long.
        let mut nothing: HashMap<(char, bool, usize), usize> = HashMap::new();
        for index in from..self.pieces.len() {
            let Some(run) = &self.pieces[index].run else {
                continue;
            };
            let (mark, length, opens) = (run.mark, run.length, run.opens);
            let key = (mark, opens, length % 3);
            if run.closes {
                while 0 < self.left(index) {
                    let lowest = nothing.get(&key).copied().unwrap_or(0);
                    let fits = |place: &usize| {
                        let Some(other) = &self.pieces[open[*place]].run else {
                            return false;
                        };
                        let is_odd = (other.closes || opens)
                            && (other.length + length).is_multiple_of(3)
                            && !(other.length.is_multiple_of(3) && length.is_multiple_of(3));
                        other.mark == mark && (mark == '~' || !is_odd)
                    };
                    let Some(place) = (lowest.min(open.len())..open.len()).rev().find(fits) else {
                        nothing.insert(key, open.len());
                        break;
                    };
                    let opener = open[place];
                    let is_double = 2 <= self.left(opener) && 2 <= self.left(index);
                    let (used, kind) = match (mark, is_double) {
                        ('~', _) => (2, Kind::Strike),
                        (_, true) => (2, Kind::Bold),
                        _ => (1, Kind::Italic),
                    };
                    self.ranges.push(Range {
                        from: opener + 1,
                        to: index,
                        kind,
                    });
                    for piece in [opener, index] {
                        if let Some(run) = &mut self.pieces[piece].run {
                            run.left -= used;
                        }
                    }
                    open.truncate(if self.left(opener) == 0 {
                        place
                    } else {
                        place + 1
                    });
                    for lowest in nothing.values_mut() {
                        *lowest = (*lowest).min(open.len());
                    }
                }
            }
            if opens && 0 < self.left(index) {
                open.push(index);
            }
        }
        // What is left is text.
        for piece in &mut self.pieces[from..] {
            if let Some(run) = piece.run.take() {
                piece.text = String::from(run.mark).repeat(run.left);
            }
        }
    }

    fn left(&self, piece: usize) -> usize {
        self.pieces[piece].run.as_ref().map_or(0, |run| run.left)
    }

    fn open_bracket(&mut self, is_image: bool) {
        let text = if is_image { "![" } else { "[" };
        self.pieces.push(Piece {
            text: text.to_owned(),
            style: self.style.clone(),
            run: None,
        });
        self.at += text.len();
        self.brackets.push(Bracket {
            piece: self.pieces.len() - 1,
            start: self.at,
            is_image,
            is_active: true,
        });
    }

    fn close_bracket(&mut self, definitions: &Definitions) {
        let Some(bracket) = self.brackets.pop().filter(|bracket| bracket.is_active) else {
            self.add("]");
            self.at += 1;
            return;
        };
        let after = &self.rest()[1..];
        let found = link_target(after).or_else(|| {
            let label = &self.text[bracket.start..self.at];
            let inside = after.strip_prefix('[').and_then(|after| {
                let end = after.find(']')?;
                Some(&after[..end])
            });
            let (label, length) = match inside {
                Some("") => (label, 2),
                Some(other) => (other, other.len() + 2),
                None => (label, 0),
            };
            // A long text is no label, and looking it up again and again would take long.
            let is_label = !definitions.is_empty() && label.len() < 1000;
            let address = is_label
                .then(|| definitions.get(&label_key(label)))
                .flatten()?;
            Some((address.clone(), length))
        });
        let Some((address, length)) = found else {
            self.add("]");
            self.at += 1;
            return;
        };
        self.at += 1 + length;
        let first = bracket.piece + 1;
        self.pair(first);
        self.pieces[bracket.piece].text.clear();
        let address = safe_address(&address);
        if bracket.is_image {
            let texts = self.pieces.drain(first..).map(|piece| piece.text);
            let mut text: String = texts.collect::<String>().replace('\n', " ");
            if text.trim().is_empty() {
                "image".clone_into(&mut text);
            }
            self.ranges.retain(|range| range.to <= first);
            self.links.retain(|link| link.1 <= first);
            self.add_styled(text, |style| style.image = address);
            return;
        }
        if let Some(address) = address {
            // An address in the text of a link is not a link of its own.
            self.links.retain(|link| link.0 < first);
            self.links.push((first, self.pieces.len(), address));
        }
        // Links cannot lie within each other.
        for bracket in &mut self.brackets {
            bracket.is_active &= bracket.is_image;
        }
    }

    /// HTML, or an address in `<` and `>`.
    fn element(&mut self) -> bool {
        const LONGEST: usize = 4000;
        let rest = self.rest();
        let part = &rest[..rest.floor_char_boundary(LONGEST)];
        if part.starts_with("<!--") {
            let Some(end) = part.find("-->") else {
                return false;
            };
            self.at += end + 3;
            return true;
        }
        if let Some(end) = part.find('>') {
            let inside = &part[1..end];
            let is_word = !inside.contains(|char: char| char.is_whitespace() || char == '<');
            let is_mail = !inside.contains([':', '/', '"', '='])
                && inside.split_once('@').is_some_and(|(name, host)| {
                    !name.is_empty() && host.contains('.') && !host.starts_with('.')
                });
            if is_word && (super::is_web_address(inside) || is_mail) {
                let address = if is_mail {
                    format!("mailto:{inside}")
                } else {
                    inside.to_owned()
                };
                self.add_styled(inside.to_owned(), |style| style.link = Some(address));
                self.at += end + 1;
                return true;
            }
        }
        let Some(tag) = html::Tag::read(part) else {
            return false;
        };
        let name = tag.name.as_str();
        if !ELEMENTS.contains(&name) {
            return false;
        }
        self.at += tag.length;
        match name {
            "br" => {
                self.at -= 1; // `line_break` counts the end of a line
                self.line_break(0);
            }
            "img" => {
                let content = &part[..tag.length];
                for block in html::read(content) {
                    if let Block::Paragraph(line) = block {
                        for span in line {
                            let link = self.style.link.clone();
                            self.add_styled(span.text, |style| {
                                *style = SpanStyle { link, ..span.style };
                            });
                        }
                    }
                }
            }
            _ if tag.closing => {
                let place = self.elements.iter().rposition(|(other, _)| other == name);
                if let Some(place) = place {
                    self.style = self.elements[place].1.clone();
                    self.elements.truncate(place);
                }
            }
            _ if html_has_content(name) && self.elements.len() < DEEPEST => {
                let new = html::inline_style(name, tag.attributes, &self.style);
                let old = std::mem::replace(&mut self.style, new);
                self.elements.push((name.to_owned(), old));
            }
            _ => {}
        }
        true
    }

    /// An address without any marks.
    fn address(&mut self) -> bool {
        let rest = self.rest();
        let is_www = rest.starts_with("www.");
        if !(is_www || super::is_web_address(rest))
            || self.before().is_some_and(char::is_alphanumeric)
            || self.style.link.is_some()
        {
            return false;
        }
        let end = rest.find(|char: char| char.is_whitespace() || matches!(char, '<' | '>' | '`'));
        let mut address = &rest[..end.unwrap_or(rest.len())];
        // In a text, signs at the end mostly belong to the sentence.
        while let Some(last) = address.chars().next_back() {
            let is_open = |open: char, close: char| {
                address.matches(open).count() < address.matches(close).count()
            };
            let is_outside = match last {
                ')' => is_open('(', ')'),
                ']' => is_open('[', ']'),
                _ => "?!.,:;*_~'\"\\|".contains(last),
            };
            if !is_outside {
                break;
            }
            address = &address[..address.len() - last.len_utf8()];
        }
        // The text of a link ends at its bracket.
        if !self.brackets.is_empty()
            && let Some(end) = address.find(']')
        {
            address = &address[..end];
        }
        let shortest = if is_www { "www.a" } else { "http://a" };
        if address.len() < shortest.len() {
            return false;
        }
        let link = if is_www {
            format!("http://{address}")
        } else {
            address.to_owned()
        };
        self.add_styled(address.to_owned(), |style| style.link = Some(link));
        self.at += address.len();
        true
    }

    fn finish(self) -> Line {
        // How many ranges of each kind begin and end at a piece.
        let mut changes = vec![[0i32; 3]; self.pieces.len() + 1];
        for range in &self.ranges {
            let kind = range.kind as usize;
            changes[range.from][kind] += 1;
            changes[range.to.max(range.from)][kind] -= 1;
        }
        let mut depth = [0i32; 3];
        let mut links = self.links.iter().peekable();
        let mut line = Line::new();
        for (index, piece) in self.pieces.iter().enumerate() {
            for (depth, change) in depth.iter_mut().zip(&changes[index]) {
                *depth += change;
            }
            while links.next_if(|link| link.1 <= index).is_some() {}
            if piece.text == "\n" {
                push(&mut line, "\n", &SpanStyle::default());
                continue;
            }
            let mut style = piece.style.clone();
            style.bold |= 0 < depth[Kind::Bold as usize];
            style.italic |= 0 < depth[Kind::Italic as usize];
            style.strike |= 0 < depth[Kind::Strike as usize];
            if let Some((_, _, address)) = links.peek().filter(|link| link.0 <= index) {
                style.link = Some(address.clone());
            }
            push(&mut line, &piece.text, &style);
        }
        trim(&mut line);
        line
    }
}

fn html_has_content(name: &str) -> bool {
    !matches!(name, "wbr" | "source")
}

/// The name of a heading for links within the text, as GitHub makes it.
pub fn anchor(heading: &Line) -> String {
    plain(heading)
        .to_lowercase()
        .chars()
        .filter(|char| char.is_alphanumeric() || matches!(char, ' ' | '-' | '_'))
        .map(|char| if char == ' ' { '-' } else { char })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A short form of what was read, so that the tests are easy to read.
    fn show(blocks: &[Block]) -> String {
        let shown: Vec<String> = blocks.iter().map(show_one).collect();
        shown.join(" ")
    }

    fn show_line(line: &Line) -> String {
        let mut result = String::new();
        for span in line {
            let style = &span.style;
            let mut marks = String::new();
            for (is_on, mark) in [
                (style.bold, "b"),
                (style.italic, "i"),
                (style.strike, "s"),
                (style.code, "c"),
            ] {
                if is_on {
                    marks.push_str(mark);
                }
            }
            if let Some(link) = &style.link {
                marks += &format!("@{link}");
            }
            if let Some(image) = &style.image {
                marks += &format!("!{image}");
            }
            if marks.is_empty() {
                result.push_str(&span.text);
            } else {
                result += &format!("<{marks}:{}>", span.text);
            }
        }
        result
    }

    fn show_one(block: &Block) -> String {
        match block {
            Block::Heading(level, line) => format!("h{level}({})", show_line(line)),
            Block::Paragraph(line) => format!("p({})", show_line(line)),
            Block::Code { language, text } => format!("code[{language}]({text})"),
            Block::Quote(blocks) => format!("quote({})", show(blocks)),
            Block::List { start, items } => {
                let items: Vec<String> = items
                    .iter()
                    .map(|item| {
                        let done = item.done.map_or("", |done| if done { "x " } else { "o " });
                        format!("{done}{}", show(&item.blocks))
                    })
                    .collect();
                let start = start.map_or("-".to_owned(), |start| start.to_string());
                format!("list{start}({})", items.join(" | "))
            }
            Block::Table { align, rows } => {
                let rows: Vec<String> = rows
                    .iter()
                    .map(|row| row.iter().map(show_line).collect::<Vec<_>>().join(","))
                    .collect();
                format!("table{align:?}({})", rows.join(" / "))
            }
            Block::Rule => "rule".to_owned(),
        }
    }

    #[test]
    fn blocks_are_recognized() {
        for (text, expected) in [
            ("# A #\n## B#\n#no", "h1(A) h2(B#) p(#no)"),
            ("A\n===\nB\nC\n---\n", "h1(A) h2(B C)"),
            ("a\nb  \nc\\\nd", "p(a b\nc\nd)"),
            (
                "- a\n- b\n\n  c\n* d",
                "list-(p(a) | p(b) p(c)) list-(p(d))",
            ),
            (
                "3. a\n4. b\n   - c\n     d\ne",
                "list3(p(a) | p(b) list-(p(c d e)))",
            ),
            (
                "- [x] a\n- [ ] b\n- [c] d",
                "list-(x p(a) | o p(b) | p([c] d))",
            ),
            ("> a\nb\n> - c\n\nd", "quote(p(a b) list-(p(c))) p(d)"),
            ("> a\n\n> b", "quote(p(a)) quote(p(b))"),
            (
                "```rust,x y\n# a\n\n\tb\n```\nc",
                "code[rust](# a\n\n\tb) p(c)",
            ),
            ("~~~\n```\n~~~", "code[](```)"),
            ("```\nopen", "code[](open)"),
            ("    a\n\n      b\nc", "code[](a\n\n  b) p(c)"),
            (
                "- a\n\n      b\n- ```\n  c\n  ```",
                "list-(p(a) code[](b) | code[](c))",
            ),
            ("* * *\n---\n_ _", "rule rule p(_ _)"),
            ("a\n1. b\n2. c", "p(a) list1(p(b) | p(c))"),
            ("In\n1984. a", "p(In 1984. a)"),
            (
                "|a|b|\n|-|:-:|\n|1|2|3|\n|`x\\|y`|\n\nc",
                "table[Left, Center](a,b / 1,2 / <c:x|y>,) p(c)",
            ),
            ("a | b\n--- | ---:\nc | d", "table[Left, Right](a,b / c,d)"),
            ("a\n--- b", "p(a --- b)"),
            ("---\ntitle: a\n---\nb", "code[yaml](title: a) p(b)"),
            ("---\n\na", "rule p(a)"),
            (
                "<div align=center>\n<b>a</b>\n</div>\n\n*b*",
                "p(<b:a>) p(<i:b>)",
            ),
            ("<!-- a\n\nb -->\nc", "p(c)"),
            ("", ""),
        ] {
            assert_eq!(show(&read(text)), expected, "{text:?}");
        }
    }

    #[test]
    fn text_is_recognized() {
        for (text, expected) in [
            (
                "*a* _b_ **c** __d__ ***e***",
                "<i:a> <i:b> <b:c> <b:d> <bi:e>",
            ),
            ("**a *b* c**", "<b:a ><bi:b><b: c>"),
            ("*a **b***", "<i:a ><bi:b>"),
            ("**a*", "*<i:a>"),
            (
                "snake_case_name 2*3*4 a * b * c",
                "snake_case_name 2<i:3>4 a * b * c",
            ),
            ("~~a~~ ~5 ~6", "<s:a> ~5 ~6"),
            ("`a*b*` ``c`d`` `e", "<c:a*b*> <c:c`d> `e"),
            ("\\*a\\* \\a &lt;&unknown; &#228;", "*a* \\a <&unknown; ä"),
            (
                "[a *b*](https://x.org 'T')",
                "<@https://x.org:a ><i@https://x.org:b>",
            ),
            ("[a](<b c>) [d](e(f)g) [h]", "<@b c:a> <@e(f)g:d> [h]"),
            ("![a *b*](c.png)", "<!c.png:a b>"),
            ("[![a](b.png)](https://x.org)", "<@https://x.org!b.png:a>"),
            ("[a](javascript:x) [b](file:///c)", "a b"),
            (
                "[A][b c] [B  C][] [b c]\n\n[B c]: https://x.org \"T\"",
                "<@https://x.org:A> <@https://x.org:B  C> <@https://x.org:b c>",
            ),
            (
                "See https://x.org/a_b_(c), (www.y.org).",
                "See <@https://x.org/a_b_(c):https://x.org/a_b_(c)>, (<@http://www.y.org:www.y.org>).",
            ),
            (
                "<https://x.org> <a@b.org>",
                "<@https://x.org:https://x.org> <@mailto:a@b.org:a@b.org>",
            ),
            (
                "a<br>b <kbd>c</kbd> Vec<T> 1 < 2",
                "a\nb <c:c> Vec<T> 1 < 2",
            ),
            ("<b>a <i>b</b> c", "<b:a ><bi:b> c"),
            ("[a [b](c) d](e)", "[a <@c:b> d](e)"),
        ] {
            let blocks = read(text);
            let [Block::Paragraph(line)] = &blocks[..] else {
                panic!("{text:?}: {blocks:?}");
            };
            assert_eq!(show_line(line), expected, "{text:?}");
        }
        assert_eq!(anchor(&read_line("Known *gaps*, 1.0!")), "known-gaps-10");
    }

    /// Whatever is in a file, the program must neither end nor stand still.
    #[test]
    fn damaged_and_endless_texts_are_no_problem() {
        let start = std::time::Instant::now();
        for part in [
            "> ", "- ", "1. ", "*", "**a", "*a_", "_a ", "[", "]", "[a](", "![", "![a](b)", "`",
            "`a``", "<", "<a ", "<b>", "<!--", "|", "|-", "\\", "&", "https://", "~~", "~~a",
            "a\n", "  - a\n", "```\n", "ä*", "[a]: b\n", "(", "\"", "#", "=\n", "<div>\n",
        ] {
            let _ = read(&part.repeat(20_000));
            let _ = read(&format!("a\n{}", part.repeat(20_000)));
        }
        let text =
            "# ä *b*\n\n- [x] `c`\n  > d\n\n| e | f |\n|---|--:|\n| [g](h \"i\") | <b>j</b> |\n";
        for (index, _) in text.char_indices() {
            let _ = (read(&text[..index]), read(&text[index..]));
        }
        assert!(start.elapsed().as_secs() < 20, "{:?}", start.elapsed());
    }
}
