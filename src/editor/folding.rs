//! Hiding the inside of blocks.

use std::ops::Range;

use crate::text::{buffer::Buffer, document::LineChange};

/// How far the end of a block is searched.
const MAX_BLOCK: usize = 50_000;

/// The lines from `start + 1` to `end` are hidden.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Fold {
    start: usize,
    end: usize,
}

#[derive(Default)]
pub struct Folds {
    /// Sorted by their start. A fold can lie within another one.
    folds: Vec<Fold>,
    /// The hidden lines, without overlaps.
    hidden: Vec<Range<usize>>,
    /// Changes whenever other lines are hidden.
    version: u64,
}

/// Leading whitespace in columns, or `None` for an empty line.
fn indentation(line: &str, tab_width: usize) -> Option<usize> {
    let mut column = 0;
    for char in line.chars() {
        match char {
            ' ' => column += 1,
            '\t' => column += tab_width - column % tab_width,
            _ => return Some(column),
        }
    }
    None
}

/// The last line of the block that starts in `line`.
pub fn block_end(buffer: &Buffer, line: usize, tab_width: usize) -> Option<usize> {
    let text = buffer.line(line);
    let indent = indentation(&text, tab_width)?;
    let limit = buffer.line_count().min(line + MAX_BLOCK);
    let mut end = None;
    for next in line + 1..limit {
        let text = buffer.line(next);
        match indentation(&text, tab_width) {
            Some(column) if indent < column => end = Some(next),
            Some(_) => break,
            None => {}
        }
    }
    end
}

/// The same as whether [`block_end`] finds something, but only looks at the next lines.
pub fn starts_block(buffer: &Buffer, line: usize, tab_width: usize) -> bool {
    let Some(indent) = indentation(&buffer.line(line), tab_width) else {
        return false;
    };
    (line + 1..buffer.line_count().min(line + 20))
        .find_map(|next| indentation(&buffer.line(next), tab_width))
        .is_some_and(|column| indent < column)
}

impl Folds {
    pub fn version(&self) -> u64 {
        self.version
    }

    pub fn is_folded(&self, line: usize) -> bool {
        self.folds.iter().any(|fold| fold.start == line)
    }

    pub fn is_hidden(&self, line: usize) -> bool {
        self.hidden_range(line).is_some()
    }

    fn hidden_range(&self, line: usize) -> Option<&Range<usize>> {
        let index = self.hidden.partition_point(|range| range.end <= line);
        self.hidden.get(index).filter(|range| range.contains(&line))
    }

    /// The next visible line behind `line`. Can be behind the last line.
    pub fn next(&self, line: usize) -> usize {
        self.hidden_range(line + 1)
            .map_or(line + 1, |range| range.end)
    }

    pub fn previous(&self, line: usize) -> Option<usize> {
        let line = line.checked_sub(1)?;
        Some(self.visible(line))
    }

    /// `line` itself, or the line that hides it.
    pub fn visible(&self, line: usize) -> usize {
        self.hidden_range(line)
            .map_or(line, |range| range.start - 1)
    }

    /// How many visible lines are before `line`.
    pub fn visible_index(&self, line: usize) -> usize {
        let before = self
            .hidden
            .iter()
            .take_while(|range| range.start < line)
            .map(|range| range.end.min(line) - range.start);
        line - before.sum::<usize>()
    }

    /// The opposite of [`Self::visible_index`].
    pub fn line_at_index(&self, index: usize) -> usize {
        let mut line = index;
        for range in &self.hidden {
            if line < range.start {
                break;
            }
            line += range.len();
        }
        line
    }

    fn update_hidden(&mut self) {
        self.folds.sort_by_key(|fold| (fold.start, fold.end));
        self.folds.dedup();
        self.hidden.clear();
        self.version += 1;
        for fold in &self.folds {
            let range = fold.start + 1..fold.end + 1;
            match self.hidden.last_mut() {
                Some(last) if range.start <= last.end => last.end = last.end.max(range.end),
                _ => self.hidden.push(range),
            }
        }
    }

    pub fn fold(&mut self, start: usize, end: usize) {
        if start < end {
            self.folds.push(Fold { start, end });
            self.update_hidden();
        }
    }

    pub fn unfold(&mut self, line: usize) {
        self.folds.retain(|fold| fold.start != line);
        self.update_hidden();
    }

    /// Opens all blocks that hide `line`.
    pub fn reveal(&mut self, line: usize) {
        if self.is_hidden(line) {
            self.folds
                .retain(|fold| !(fold.start < line && line <= fold.end));
            self.update_hidden();
        }
    }

    pub fn clear(&mut self) {
        self.folds.clear();
        self.hidden.clear();
        self.version += 1;
    }

    /// Folds the outermost blocks and those in them.
    pub fn fold_all(&mut self, buffer: &Buffer, tab_width: usize) {
        self.folds.clear();
        // The lines whose blocks are still open, with their indentation.
        let mut open: Vec<(usize, usize)> = Vec::new();
        let mut last = 0;
        for line in 0..buffer.line_count() {
            let Some(indent) = indentation(&buffer.line(line), tab_width) else {
                continue;
            };
            while let Some((start, _)) = open.pop_if(|(_, column)| indent <= *column) {
                if start < last {
                    self.folds.push(Fold { start, end: last });
                }
            }
            open.push((line, indent));
            last = line;
        }
        for (start, _) in open {
            if start < last {
                self.folds.push(Fold { start, end: last });
            }
        }
        self.update_hidden();
    }

    /// Moves the folds with their lines. An edit within the hidden lines opens them.
    pub fn update(&mut self, changes: &[LineChange]) {
        if self.folds.is_empty() {
            return;
        }
        for change in changes {
            let last = change.line + change.removed;
            self.folds.retain_mut(|fold| {
                if fold.end < change.line {
                    return true;
                }
                if last < fold.start || last == fold.start && change.line < fold.start {
                    fold.start = fold.start + change.added - change.removed;
                    fold.end = fold.end + change.added - change.removed;
                    return true;
                }
                // Typing in the first line does not matter.
                change.line == fold.start && change.removed == 0 && change.added == 0
            });
        }
        self.update_hidden();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const TEXT: &str = "a {\n  b {\n    c\n\n    d\n  }\n  e\n}\nf";

    #[test]
    fn blocks_are_found_by_their_indentation() {
        let buffer = Buffer::from(TEXT);
        assert_eq!(block_end(&buffer, 0, 4), Some(6));
        assert_eq!(block_end(&buffer, 1, 4), Some(4));
        for line in [2, 3, 4, 6, 7, 8] {
            assert_eq!(block_end(&buffer, line, 4), None, "line {line}");
            assert!(!starts_block(&buffer, line, 4), "line {line}");
        }
        assert!(starts_block(&buffer, 0, 4));
    }

    #[test]
    fn moving_over_hidden_lines() {
        let mut folds = Folds::default();
        folds.fold(1, 4);
        folds.fold(6, 7);
        let visible: Vec<usize> = std::iter::successors(Some(0), |line| Some(folds.next(*line)))
            .take_while(|line| *line < 10)
            .collect();
        assert_eq!(visible, [0, 1, 5, 6, 8, 9]);
        for (index, line) in visible.iter().enumerate() {
            assert_eq!(folds.visible_index(*line), index);
            assert_eq!(folds.line_at_index(index), *line);
        }
        assert_eq!(folds.previous(5), Some(1));
        assert_eq!(folds.previous(8), Some(6));
        assert_eq!(folds.visible(3), 1);
        folds.reveal(3);
        assert!(!folds.is_folded(1) && folds.is_folded(6));
    }

    #[test]
    fn all_blocks_at_once() {
        let mut folds = Folds::default();
        folds.fold_all(&Buffer::from(TEXT), 4);
        assert!(folds.is_folded(0) && folds.is_folded(1));
        assert_eq!(folds.next(0), 7);
        folds.unfold(0);
        assert_eq!(folds.next(1), 5, "the inner block stays folded");
    }

    #[test]
    fn folds_move_with_their_lines() {
        let change = |line, removed, added| LineChange {
            line,
            removed,
            added,
        };
        let folded = |change| {
            let mut folds = Folds::default();
            folds.fold(5, 8);
            folds.update(&[change]);
            folds.folds.first().map(|fold| (fold.start, fold.end))
        };
        assert_eq!(folded(change(0, 0, 2)), Some((7, 10)));
        assert_eq!(folded(change(0, 2, 0)), Some((3, 6)));
        assert_eq!(folded(change(4, 1, 0)), Some((4, 7)));
        assert_eq!(folded(change(9, 1, 0)), Some((5, 8)));
        assert_eq!(folded(change(5, 0, 0)), Some((5, 8)));
        assert_eq!(folded(change(6, 0, 0)), None);
        assert_eq!(folded(change(3, 4, 0)), None);
    }
}
