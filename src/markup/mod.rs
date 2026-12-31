//! Text with headings, lists, links and so on, independent of how it is written down.
//!
//! [`markdown::read`] and [`html::read`] make a list of [`Block`]s, [`write::markdown`] writes
//! them as Markdown, and the preview draws them.

pub mod html;
#[cfg_attr(not(test), expect(dead_code, reason = "the preview will read files"))]
pub mod markdown;
pub mod write;

/// How deep quotes, lists and elements may lie within each other. What is deeper is kept as text,
/// so that no input can use up the stack.
const DEEPEST: usize = 40;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Block {
    /// From 1 to 6.
    Heading(u8, Line),
    Paragraph(Line),
    Code {
        language: String,
        text: String,
    },
    Quote(Vec<Block>),
    List {
        /// The first number, or `None` for points.
        start: Option<u32>,
        items: Vec<Item>,
    },
    /// The first row is the heading.
    Table {
        align: Vec<Align>,
        rows: Vec<Vec<Line>>,
    },
    Rule,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Item {
    /// For lists of tasks.
    pub done: Option<bool>,
    pub blocks: Vec<Block>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Align {
    #[default]
    Left,
    Center,
    Right,
}

/// Text that flows. A `\n` in it is a line break that was made on purpose.
pub type Line = Vec<Span>;

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Span {
    pub text: String,
    pub style: SpanStyle,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct SpanStyle {
    pub bold: bool,
    pub italic: bool,
    pub strike: bool,
    pub code: bool,
    pub link: Option<String>,
    /// The text describes a picture with this address.
    pub image: Option<String>,
}

/// Adds text and joins it with what has the same style.
fn push(line: &mut Line, text: &str, style: &SpanStyle) {
    if text.is_empty() {
        return;
    }
    match line.last_mut() {
        Some(last) if last.style == *style && style.image.is_none() => last.text.push_str(text),
        _ => line.push(Span {
            text: text.to_owned(),
            style: style.clone(),
        }),
    }
}

/// Removes spaces and line breaks at both ends.
fn trim(line: &mut Line) {
    let is_free = |span: &Span| !span.style.code && span.style.image.is_none();
    while let Some(first) = line.first_mut().filter(|span| is_free(span)) {
        let length = first.text.trim_start().len();
        first.text.drain(..first.text.len() - length);
        if !first.text.is_empty() {
            break;
        }
        line.remove(0);
    }
    while let Some(last) = line.last_mut().filter(|span| is_free(span)) {
        last.text.truncate(last.text.trim_end().len());
        if !last.text.is_empty() {
            break;
        }
        line.pop();
    }
}

/// The text without its styles.
pub fn plain(line: &Line) -> String {
    line.iter().map(|span| span.text.as_str()).collect()
}

/// The character for the name between `&` and `;`.
fn entity(name: &str) -> Option<String> {
    if let Some(number) = name.strip_prefix('#') {
        let code = match number.strip_prefix(['x', 'X']) {
            Some(hex) => u32::from_str_radix(hex, 16).ok()?,
            None => number.parse().ok()?,
        };
        let char = char::from_u32(code).filter(|char| *char != '\0');
        return Some(char.unwrap_or('\u{FFFD}').to_string());
    }
    let char = match name {
        "amp" => '&',
        "lt" => '<',
        "gt" => '>',
        "quot" => '"',
        "apos" => '\'',
        "nbsp" => '\u{A0}',
        "shy" => '\u{AD}',
        "ensp" => '\u{2002}',
        "emsp" => '\u{2003}',
        "thinsp" => '\u{2009}',
        "ndash" => '–',
        "mdash" => '—',
        "hellip" => '…',
        "bull" => '•',
        "middot" => '·',
        "laquo" => '«',
        "raquo" => '»',
        "lsquo" => '‘',
        "rsquo" => '’',
        "sbquo" => '‚',
        "ldquo" => '“',
        "rdquo" => '”',
        "bdquo" => '„',
        "larr" => '←',
        "uarr" => '↑',
        "rarr" => '→',
        "darr" => '↓',
        "harr" => '↔',
        "rArr" => '⇒',
        "times" => '×',
        "divide" => '÷',
        "minus" => '−',
        "plusmn" => '±',
        "ne" => '≠',
        "le" => '≤',
        "ge" => '≥',
        "asymp" => '≈',
        "infin" => '∞',
        "radic" => '√',
        "sum" => '∑',
        "deg" => '°',
        "micro" => 'µ',
        "para" => '¶',
        "sect" => '§',
        "copy" => '©',
        "reg" => '®',
        "trade" => '™',
        "euro" => '€',
        "pound" => '£',
        "yen" => '¥',
        "cent" => '¢',
        "frac12" => '½',
        "frac14" => '¼',
        "frac34" => '¾',
        "sup1" => '¹',
        "sup2" => '²',
        "sup3" => '³',
        "check" => '✓',
        "iexcl" => '¡',
        "iquest" => '¿',
        "szlig" => 'ß',
        "Auml" => 'Ä',
        "Ouml" => 'Ö',
        "Uuml" => 'Ü',
        "auml" => 'ä',
        "ouml" => 'ö',
        "uuml" => 'ü',
        "euml" => 'ë',
        "iuml" => 'ï',
        "Agrave" => 'À',
        "agrave" => 'à',
        "aacute" => 'á',
        "acirc" => 'â',
        "atilde" => 'ã',
        "aring" => 'å',
        "aelig" => 'æ',
        "Ccedil" => 'Ç',
        "ccedil" => 'ç',
        "Eacute" => 'É',
        "egrave" => 'è',
        "eacute" => 'é',
        "ecirc" => 'ê',
        "igrave" => 'ì',
        "iacute" => 'í',
        "icirc" => 'î',
        "ntilde" => 'ñ',
        "ograve" => 'ò',
        "oacute" => 'ó',
        "ocirc" => 'ô',
        "otilde" => 'õ',
        "oslash" => 'ø',
        "ugrave" => 'ù',
        "uacute" => 'ú',
        "ucirc" => 'û',
        _ => return None,
    };
    Some(char.to_string())
}

/// The character at the start of `text`, which begins with `&`, and the length of its name.
fn entity_at(text: &str) -> Option<(String, usize)> {
    const LONGEST: usize = 12;
    let end = text.bytes().take(LONGEST).position(|byte| byte == b';')?;
    Some((entity(&text[1..end])?, end + 1))
}

fn decode_entities(text: &str) -> String {
    let mut result = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(start) = rest.find('&') {
        result.push_str(&rest[..start]);
        rest = &rest[start..];
        match entity_at(rest) {
            Some((char, length)) => {
                result.push_str(&char);
                rest = &rest[length..];
            }
            None => {
                result.push('&');
                rest = &rest[1..];
            }
        }
    }
    result.push_str(rest);
    result
}

fn has_scheme(address: &str, scheme: &str) -> bool {
    let start = address.get(..scheme.len());
    start.is_some_and(|start| start.eq_ignore_ascii_case(scheme))
}

pub fn is_web_address(address: &str) -> bool {
    has_scheme(address, "https://") || has_scheme(address, "http://")
}

/// The address of a link if it can be opened without any risk. `javascript:` and others that run
/// something are not kept.
fn safe_address(address: &str) -> Option<String> {
    let address: String = address.trim().replace(['\n', '\r', '\t'], "");
    let end = address.find([':', '/', '?', '#']);
    let has_other_scheme = end.is_some_and(|end| address[end..].starts_with(':'))
        && !is_web_address(&address)
        && !has_scheme(&address, "mailto:");
    (!address.is_empty() && !has_other_scheme).then_some(address)
}
