//! Writes Markdown.

use super::{
    Align, Block, Item, Line, Span, SpanStyle, entity_at, is_web_address, markdown, push, trim,
};

pub fn markdown(blocks: &[Block]) -> String {
    let mut text = all(blocks);
    if !text.is_empty() {
        text.push('\n');
    }
    text
}

fn all(blocks: &[Block]) -> String {
    let mut parts: Vec<String> = Vec::new();
    // Lists that follow each other need different marks, or they are one list.
    let mut other_mark = false;
    for (index, block) in blocks.iter().enumerate() {
        other_mark = match (index.checked_sub(1).map(|before| &blocks[before]), block) {
            (Some(Block::List { start: a, .. }), Block::List { start: b, .. })
                if a.is_some() == b.is_some() =>
            {
                !other_mark
            }
            _ => false,
        };
        parts.push(one(block, other_mark));
    }
    parts.join("\n\n")
}

fn one(block: &Block, other_mark: bool) -> String {
    match block {
        Block::Heading(level, line) => {
            let marks = "#".repeat(usize::from(*level).clamp(1, 6));
            let text = write_line(line).replace("\\\n", " ");
            // A `#` at the end would be taken for a part of the mark.
            match text.strip_suffix('#') {
                Some(start) => format!("{marks} {start}\\#"),
                None => format!("{marks} {text}"),
            }
        }
        Block::Paragraph(line) => write_line(line),
        Block::Code { language, text } => {
            let fence = "`".repeat(longest_run(text, '`').max(2) + 1);
            let is_name = |char: &char| !char.is_whitespace() && *char != '`';
            let language: String = language.chars().take_while(is_name).collect();
            format!("{fence}{language}\n{text}\n{fence}")
        }
        Block::Quote(blocks) => indented(&all(blocks), "> ", "> "),
        Block::List { start, items } => list(*start, items, other_mark),
        Block::Table { align, rows } => table(align, rows),
        Block::Rule => "***".to_owned(),
    }
}

fn indented(text: &str, first: &str, others: &str) -> String {
    let mut result = String::new();
    for (index, line) in text.split('\n').enumerate() {
        if index != 0 {
            result.push('\n');
        }
        let start = if index == 0 { first } else { others };
        result.push_str(if line.is_empty() {
            start.trim_end()
        } else {
            start
        });
        result.push_str(line);
    }
    result
}

fn list(start: Option<u32>, items: &[Item], other_mark: bool) -> String {
    // Without empty lines between them, unless there are several paragraphs in one.
    let is_loose = items.iter().any(|item| {
        let mut others = item.blocks.iter().skip(1);
        others.any(|block| !matches!(block, Block::List { .. }))
    });
    let items: Vec<String> = (0..)
        .zip(items)
        .map(|(index, item)| {
            let mark = match (start, other_mark) {
                (Some(start), false) => format!("{}. ", start.saturating_add(index)),
                (Some(start), true) => format!("{}) ", start.saturating_add(index)),
                (None, false) => "- ".to_owned(),
                (None, true) => "* ".to_owned(),
            };
            let blocks = if is_loose {
                all(&item.blocks)
            } else {
                let blocks = item.blocks.iter().map(|block| one(block, false));
                blocks.collect::<Vec<_>>().join("\n")
            };
            let done = match item.done {
                Some(true) => "[x] ",
                Some(false) => "[ ] ",
                None => "",
            };
            indented(&(done.to_owned() + &blocks), &mark, &" ".repeat(mark.len()))
        })
        .collect();
    items.join(if is_loose { "\n\n" } else { "\n" })
}

fn table(align: &[Align], rows: &[Vec<Line>]) -> String {
    let row = |cells: Vec<String>| format!("| {} |", cells.join(" | "));
    let mut lines = Vec::new();
    for (index, cells) in rows.iter().enumerate() {
        let cells = cells.iter().map(|cell| {
            let text = write_line(cell).replace("\\\n", "<br>");
            text.replace('\n', " ").replace('|', "\\|")
        });
        lines.push(row(cells.collect()));
        if index == 0 {
            let marks = align.iter().map(|align| match align {
                Align::Left => "---",
                Align::Center => ":---:",
                Align::Right => "---:",
            });
            lines.push(row(marks.map(str::to_owned).collect()));
        }
    }
    lines.join("\n")
}

fn longest_run(text: &str, wanted: char) -> usize {
    let mut longest = 0;
    let mut run = 0;
    for char in text.chars() {
        run = if char == wanted { run + 1 } else { 0 };
        longest = longest.max(run);
    }
    longest
}

fn write_line(line: &Line) -> String {
    let line = tidy(line);
    let text = spans(&line, false);
    // The rules for `*` have many exceptions, such as for a word that is only partly bold. Where
    // they do not work, there are elements of HTML.
    if comparable(&markdown::read_line(&text)) == comparable(&line) {
        text
    } else {
        spans(&line, true)
    }
}

/// Moves spaces and line breaks out of styled parts, because `** a**` is not bold.
fn tidy(line: &Line) -> Line {
    let mut result = Line::new();
    let none = SpanStyle::default();
    for span in line {
        if span.style.code || span.style.image.is_some() {
            push(&mut result, &span.text.replace('\n', " "), &span.style);
            continue;
        }
        for (index, part) in span.text.split('\n').enumerate() {
            if index != 0 {
                push(&mut result, "\n", &none);
            }
            let inside = part.trim();
            let start = part.len() - part.trim_start().len();
            // A space within a link is a part of it.
            let outside = SpanStyle {
                link: None,
                ..none.clone()
            };
            push(&mut result, &part[..start], &outside);
            push(&mut result, inside, &span.style);
            if !inside.is_empty() {
                push(&mut result, &part[start + inside.len()..], &outside);
            }
        }
    }
    trim(&mut result);
    result
}

/// Without differences that nobody sees: an address in the text is a link by itself.
fn comparable(line: &Line) -> Line {
    let mut result = Line::new();
    for span in line {
        let mut style = span.style.clone();
        if style.link.as_ref() == Some(&span.text) {
            style.link = None;
        }
        push(&mut result, &span.text, &style);
    }
    result
}

fn spans(line: &Line, html: bool) -> String {
    let mut result = String::new();
    let mut index = 0;
    while index < line.len() {
        let link = &line[index].style.link;
        let count = line[index..]
            .iter()
            .take_while(|span| span.style.link == *link)
            .count();
        let group = &line[index..index + count];
        let next = line.get(index + count);
        index += count;
        match link {
            Some(address) => link_to(&mut result, address, group, next, html),
            None => {
                for (at, span) in group.iter().enumerate() {
                    styled(&mut result, span, group.get(at + 1).or(next), false, html);
                }
            }
        }
    }
    result
}

fn link_to(result: &mut String, address: &str, group: &[Span], next: Option<&Span>, html: bool) {
    if let [span] = group
        && span.text == address
        && is_web_address(address)
        && span.style.image.is_none()
        && !span.style.code
    {
        // The address alone is enough, if it is clear where it ends.
        let next = next.map_or("", |next| next.text.as_str());
        let behind = next.trim_start_matches(['.', ',', ';', ':', '!', '?', ')']);
        let is_end = behind.starts_with(|char: char| char.is_whitespace() || char == '>');
        let is_clear = !result.ends_with(char::is_alphanumeric)
            && (behind.is_empty() || is_end)
            && !address.contains('(')
            && address.ends_with(|char: char| char.is_alphanumeric() || char == '/')
            && !address.contains(['*', '_', '~', '\\', '`', '<', '[', ']', '&']);
        if is_clear && !(span.style.bold || span.style.italic || span.style.strike) {
            result.push_str(address);
            return;
        }
    }
    let mut inside = String::new();
    for (at, span) in group.iter().enumerate() {
        styled(&mut inside, span, group.get(at + 1), true, html);
    }
    result.push('[');
    result.push_str(&inside);
    result.push_str("](");
    result.push_str(&target(address));
    result.push(')');
}

/// An address in the form that can stand in parentheses.
fn target(address: &str) -> String {
    let address = address.replace('<', "%3C").replace('>', "%3E");
    if address.contains(|char: char| char.is_whitespace() || matches!(char, '(' | ')' | '\\')) {
        format!("<{}>", address.replace('\\', "\\\\"))
    } else {
        address
    }
}

fn styled(result: &mut String, span: &Span, next: Option<&Span>, in_link: bool, html: bool) {
    let style = &span.style;
    let marks = [
        (style.bold, "**", "strong"),
        (style.italic, "*", "em"),
        (style.strike, "~~", "del"),
    ];
    let is_on = |mark: &&(bool, &str, &str)| mark.0;
    for (_, mark, name) in marks.iter().filter(is_on) {
        if html {
            result.push_str(&format!("<{name}>"));
        } else {
            result.push_str(mark);
        }
    }
    if let Some(address) = &style.image {
        result.push_str("![");
        escape(result, &span.text, None, true);
        result.push_str(&format!("]({})", target(address)));
    } else if style.code {
        let mark = "`".repeat(longest_run(&span.text, '`') + 1);
        let text = &span.text;
        let is_close = text.starts_with('`') || text.ends_with('`');
        let has_spaces = text.starts_with(' ') && text.ends_with(' ') && !text.trim().is_empty();
        let space = if is_close || has_spaces { " " } else { "" };
        result.push_str(&format!("{mark}{space}{text}{space}{mark}"));
    } else {
        escape(result, &span.text, next, in_link);
    }
    for (_, mark, name) in marks.iter().rev().filter(is_on) {
        if html {
            result.push_str(&format!("</{name}>"));
        } else {
            result.push_str(mark);
        }
    }
}

/// Adds text and puts `\` before characters that would mean something. It leaves out what is not
/// needed, so that the text stays readable.
fn escape(result: &mut String, text: &str, next: Option<&Span>, in_link: bool) {
    let mut before = result.chars().last();
    for (at, char) in text.char_indices() {
        let rest = &text[at + char.len_utf8()..];
        let after = rest.chars().next();
        let is_start = before.is_none_or(|char| char == '\n');
        let is_space = |char: Option<char>| char.is_none_or(char::is_whitespace);
        let is_word = |char: Option<char>| char.is_some_and(char::is_alphanumeric);
        let needs_mark = match char {
            '\n' => {
                result.push('\\'); // a line break on purpose
                false
            }
            '`' => true,
            '*' => is_start || !(is_space(before) && is_space(after)),
            '_' => !(is_word(before) && is_word(after)) && !(is_space(before) && is_space(after)),
            '~' => after == Some('~') || before == Some('~'),
            '[' => {
                in_link
                    || is_start
                        && ["[ ] ", "[x] ", "[X] "]
                            .iter()
                            .any(|t| text[at..].starts_with(t))
            }
            ']' => in_link || matches!(after, Some('(' | '[' | ':')) || after.is_none(),
            '<' => after.is_none_or(|c| c.is_ascii_alphabetic() || matches!(c, '/' | '!' | '?')),
            '&' => entity_at(&text[at..]).is_some(),
            '\\' => after.is_none_or(|char| char.is_ascii_punctuation() || char == '\n'),
            '!' => after.is_none() && next.is_some(),
            '#' | '>' | '=' => is_start,
            '-' | '+' => is_start && (is_space(after) || after == Some('-')),
            '.' | ')' => {
                // `1.` at the start of a line would begin a list.
                let line = result.rsplit('\n').next().unwrap_or_default();
                let is_number = !line.is_empty() && line.bytes().all(|b| b.is_ascii_digit());
                is_number && is_space(after)
            }
            _ => false,
        };
        if needs_mark {
            result.push('\\');
        }
        result.push(char);
        before = Some(char);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn text(text: &str) -> Span {
        Span {
            text: text.to_owned(),
            style: SpanStyle::default(),
        }
    }

    fn bold(text: &str) -> Span {
        Span {
            text: text.to_owned(),
            style: SpanStyle {
                bold: true,
                ..SpanStyle::default()
            },
        }
    }

    #[test]
    fn ordinary_text_stays_readable() {
        for same in [
            "snake_case_name, 2 * 3, a < b, [1], C# and ~5 %",
            "https://example.org/a-b/ (see there)",
            "AT&T, 50 % & more; it's \"fine\"!",
            "C:\\Users\\name",
            "-5 degrees, 3.5 and 2024 was fine",
        ] {
            assert_eq!(write_line(&vec![text(same)]), same);
        }
    }

    /// Whatever was in the text is the same after it was written and read.
    #[test]
    fn what_is_written_is_read_the_same() {
        let link = |text: &str, address: &str| Span {
            text: text.to_owned(),
            style: SpanStyle {
                link: Some(address.to_owned()),
                ..SpanStyle::default()
            },
        };
        let code = |text: &str| Span {
            text: text.to_owned(),
            style: SpanStyle {
                code: true,
                ..SpanStyle::default()
            },
        };
        let mut lines: Vec<Line> = [
            "# no heading",
            "- no point",
            "+ no point",
            "1. no number",
            "12) no number",
            "> no quote",
            "*no* **style** __at__ _all_ ~~here~~ `code`",
            "<b>no element</b>",
            "&amp; no &lt; entity",
            "[no](link)",
            "![no](image)",
            "back\\*slash\\",
            "a\nb",
            "a\n- b\n# c",
            "***",
            "---",
            "===",
            "[ ] no task",
            "a ** b",
            "<https://example.org>",
            "```",
            "~~~",
            "| a | b |",
            "\\",
            "*",
            "_a",
        ]
        .iter()
        .map(|line| vec![text(line)])
        .collect();
        lines.extend([
            vec![bold("half"), text("word")],
            vec![text("a"), bold("(b)"), text("c")],
            vec![bold("a."), text("b")],
            vec![text("!"), link("text", "https://example.org/a(b)c d")],
            vec![link("a [b] *c*", "#place"), text("!")],
            vec![
                link("https://example.org/a_b", "https://example.org/a_b"),
                text("."),
            ],
            vec![
                code("a`b"),
                text(" "),
                code("`"),
                text(" "),
                code(" x "),
                text("y"),
            ],
            vec![
                bold("a"),
                Span {
                    style: SpanStyle {
                        italic: true,
                        ..SpanStyle::default()
                    },
                    ..text("b")
                },
            ],
        ]);
        for line in lines {
            let written = write_line(&line);
            let blocks = markdown::read(&written);
            let [Block::Paragraph(read)] = &blocks[..] else {
                panic!("{written:?} became {blocks:?}");
            };
            assert_eq!(comparable(read), comparable(&line), "{written:?}");
            let blocks = [
                Block::List {
                    start: Some(3),
                    items: vec![Item {
                        done: Some(false),
                        blocks: vec![Block::Paragraph(line.clone())],
                    }],
                },
                Block::Quote(vec![Block::Paragraph(line.clone()), Block::Rule]),
                Block::Table {
                    align: vec![Align::Right, Align::Left],
                    rows: vec![vec![line.clone(), vec![text("|")]]],
                },
            ];
            let written = markdown(&blocks);
            assert_eq!(markdown::read(&written).len(), 3, "{written}");
            assert_eq!(super::markdown(&markdown::read(&written)), written);
        }
    }

    #[test]
    fn blocks_stay_apart() {
        let item = |blocks| Item { done: None, blocks };
        let paragraph = |line: &str| Block::Paragraph(vec![text(line)]);
        let code = Block::Code {
            language: "a".to_owned(),
            text: "```\n\n  x".to_owned(),
        };
        let points = Block::List {
            start: None,
            items: vec![
                item(vec![paragraph("a"), code.clone(), paragraph("b")]),
                item(vec![Block::Quote(vec![paragraph("c")])]),
            ],
        };
        let blocks = [
            points.clone(),
            points.clone(),
            points,
            code,
            Block::Heading(2, vec![text("C#")]),
            Block::Rule,
        ];
        assert_eq!(markdown::read(&markdown(&blocks)), blocks);
    }
}
