//! Breaks lines into rows, and turns the text of a row into what is drawn.

/// A row never has more characters. Longer lines are broken even without word wrap, because
/// nothing can draw a line with millions of characters.
pub const MAX_ROW: usize = 2000;

/// A part of a line that is drawn next to each other.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Row {
    /// In bytes from the start of the line.
    pub start: usize,
    pub end: usize,
    /// How many columns of the line are before the row.
    pub column: usize,
    /// How far rows after the first one are moved to the right, in columns.
    pub indent: usize,
}

/// `max_width` is `None` without word wrap. `column_width` is the width of a space.
pub fn break_line(
    text: &str,
    tab_width: usize,
    max_width: Option<f32>,
    column_width: f32,
    mut char_width: impl FnMut(char) -> f32,
) -> Vec<Row> {
    let fits = text.len() <= MAX_ROW
        && max_width.is_none_or(|max| {
            // Most lines are short and simple.
            text.is_ascii() && !text.contains('\t') && text.len() as f32 * column_width <= max
        });
    if fits {
        return vec![Row {
            end: text.len(),
            ..Row::default()
        }];
    }
    let max_width = max_width.map_or(f32::INFINITY, |max| max.max(column_width * 8.0));
    // The rows after the first one start below the text, unless that leaves too little room.
    let leading: usize = text
        .chars()
        .take_while(|char| *char == ' ' || *char == '\t')
        .fold(0, |column, char| column + columns(char, column, tab_width));
    let indent = if (leading as f32) * column_width < max_width / 2.0 {
        leading
    } else {
        0
    };

    let mut rows = Vec::new();
    let mut row = Row::default();
    let mut x = 0.0;
    let mut count = 0;
    let mut column = 0;
    // Where the row can end, with the column there and the width up to there.
    let mut good: Option<(usize, usize, f32, usize)> = None;
    let mut before = ' ';
    for (index, char) in text.char_indices() {
        let columns = columns(char, column, tab_width);
        let width = if char == '\t' {
            columns as f32 * column_width
        } else {
            char_width(char)
        };
        if index != row.start && can_break(before, char) {
            good = Some((index, column, x, count));
        }
        let is_too_long = max_width < x + width && !char.is_whitespace() || MAX_ROW <= count;
        // A mark that belongs to the character before it has no width.
        if is_too_long && index != row.start && (width > 0.0 || MAX_ROW + 50 < count) {
            let (end, end_column, end_x, end_count) = good.unwrap_or((index, column, x, count));
            row.end = end;
            rows.push(row);
            row = Row {
                start: end,
                end,
                column: end_column,
                indent,
            };
            x = x - end_x + indent as f32 * column_width;
            count -= end_count;
            good = None;
        }
        x += width;
        count += 1;
        column += columns;
        before = char;
    }
    row.end = text.len();
    rows.push(row);
    rows
}

pub fn columns(char: char, column: usize, tab_width: usize) -> usize {
    if char == '\t' {
        tab_width - column % tab_width
    } else {
        1
    }
}

fn can_break(before: char, after: char) -> bool {
    if after.is_whitespace() {
        return false;
    }
    let is_ideograph = |char: char| matches!(u32::from(char), 0x2E80..=0x9FFF | 0xAC00..=0xD7AF | 0xF900..=0xFAFF | 0xFF00..=0xFF60 | 0x20000..=0x3FFFF);
    before.is_whitespace()
        || "-/,;|&".contains(before) && after.is_alphanumeric() && !after.is_ascii_digit()
        || is_ideograph(before)
        || is_ideograph(after)
}

/// The text of a row with tabs as spaces and visible signs for control characters.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Shown {
    pub text: String,
    /// The position in the row for each shown character, and at last the length of the row.
    /// Empty if both are the same, which they are for ASCII without tabs.
    map: Vec<u32>,
    /// The width of the hanging indentation, which is not a part of the text.
    pub indent: usize,
}

impl Shown {
    pub fn new(text: &str, row: &Row, tab_width: usize) -> Self {
        let indent = if row.start == 0 { 0 } else { row.indent };
        if text.bytes().all(|b| (0x20..0x7F).contains(&b)) {
            return Self {
                text: text.to_owned(),
                map: Vec::new(),
                indent,
            };
        }
        let mut shown = String::with_capacity(text.len() + 16);
        let mut map = Vec::with_capacity(text.len() + 16);
        let mut column = row.column;
        for (index, char) in text.char_indices() {
            let columns = columns(char, column, tab_width);
            column += columns;
            if char == '\t' {
                shown.extend(std::iter::repeat_n(' ', columns));
                map.extend(std::iter::repeat_n(index as u32, columns));
                continue;
            }
            shown.push(match char {
                '\0'..='\u{1F}' => char::from_u32(0x2400 + u32::from(char)).unwrap_or('?'),
                '\u{7F}' => '\u{2421}',
                '\u{80}'..='\u{9F}'
                | '\u{200B}'
                | '\u{202A}'..='\u{202E}'
                | '\u{2060}'
                | '\u{2066}'..='\u{2069}'
                | '\u{FEFF}' => '\u{FFFD}',
                _ => char,
            });
            map.push(index as u32);
        }
        map.push(text.len() as u32);
        Self {
            text: shown,
            map,
            indent,
        }
    }

    /// The number of the shown character at a position in the row.
    pub fn to_shown(&self, position: usize) -> usize {
        if self.map.is_empty() {
            position.min(self.text.len())
        } else {
            self.map.partition_point(|at| (*at as usize) < position)
        }
    }

    /// The position in the row of a shown character.
    pub fn to_text(&self, shown: usize) -> usize {
        if self.map.is_empty() {
            shown.min(self.text.len())
        } else {
            self.map[shown.min(self.map.len() - 1)] as usize
        }
    }

    /// The byte range in [`Self::text`] for a range in the row.
    pub fn byte(&self, position: usize) -> usize {
        if self.map.is_empty() {
            return position.min(self.text.len());
        }
        let index = self.to_shown(position);
        let found = self.text.char_indices().nth(index);
        found.map_or(self.text.len(), |(at, _)| at)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rows(text: &str, width: Option<f32>) -> Vec<&str> {
        let rows = break_line(text, 4, width, 1.0, |char| {
            if u32::from(char) > 0x2E80 { 2.0 } else { 1.0 }
        });
        assert_eq!(rows[0].start, 0);
        assert!(rows.windows(2).all(|pair| pair[0].end == pair[1].start));
        rows.iter().map(|row| &text[row.start..row.end]).collect()
    }

    #[test]
    fn lines_are_broken_between_words() {
        assert_eq!(rows("", Some(10.0)), [""]);
        assert_eq!(rows("short", Some(10.0)), ["short"]);
        assert_eq!(
            rows("some words to break", Some(10.0)),
            ["some words ", "to break"]
        );
        assert_eq!(
            rows("averyveryverylongword x", Some(10.0)),
            ["averyveryv", "erylongwor", "d x"]
        );
        assert_eq!(rows("日本語日本語", Some(8.0)), ["日本語日", "本語"]);
        assert_eq!(rows("some words to break", None), ["some words to break"]);
    }

    #[test]
    fn rows_after_the_first_keep_the_indentation() {
        let text = "  some words to break";
        let rows = break_line(text, 4, Some(12.0), 1.0, |_| 1.0);
        assert_eq!(rows[1].indent, 2);
        assert_eq!(&text[rows[1].start..rows[1].end], "to break");
        assert_eq!(rows[1].column, 13);
    }

    #[test]
    fn endless_lines_are_broken_even_without_word_wrap() {
        let text = "x".repeat(MAX_ROW * 2 + 1);
        let lengths: Vec<usize> = rows(&text, None).iter().map(|row| row.len()).collect();
        assert_eq!(lengths, [MAX_ROW, MAX_ROW, 1]);
    }

    #[test]
    fn shown_characters_and_positions_belong_together() {
        let shown = Shown::new("a\tä\u{1}b", &Row::default(), 4);
        assert_eq!(shown.text, "a   ä␁b");
        // The positions of a, tab, ä, the control character, b, and the end.
        for (position, index) in [(0, 0), (1, 1), (2, 4), (4, 5), (5, 6), (6, 7)] {
            assert_eq!(shown.to_shown(position), index);
            assert_eq!(shown.to_text(index), position);
        }
        assert_eq!(shown.to_text(3), 1, "within the tab");
        assert_eq!(shown.byte(4), 6);
        let row = Row {
            column: 2,
            ..Row::default()
        };
        assert_eq!(Shown::new("\tx", &row, 4).text, "  x");
        assert_eq!(Shown::new("plain", &row, 4).to_shown(3), 3);
    }
}
