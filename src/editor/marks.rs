//! Lines that the user has bookmarked or changed.

use std::ops::Range;

use crate::text::document::LineChange;

#[derive(Default)]
pub struct Bookmarks(Vec<usize>);

impl Bookmarks {
    pub fn has(&self, line: usize) -> bool {
        self.0.binary_search(&line).is_ok()
    }

    pub fn toggle(&mut self, line: usize) {
        match self.0.binary_search(&line) {
            Ok(index) => {
                self.0.remove(index);
            }
            Err(index) => self.0.insert(index, line),
        }
    }

    pub fn clear(&mut self) {
        self.0.clear();
    }

    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    /// Goes on at the other end.
    pub fn next(&self, line: usize) -> Option<usize> {
        let next = self.0.iter().find(|mark| line < **mark);
        next.or(self.0.first()).copied()
    }

    pub fn previous(&self, line: usize) -> Option<usize> {
        let previous = self.0.iter().rev().find(|mark| **mark < line);
        previous.or(self.0.last()).copied()
    }

    pub fn update(&mut self, changes: &[LineChange]) {
        for change in changes {
            if change.added == change.removed {
                continue;
            }
            for mark in &mut self.0 {
                if change.line + change.removed < *mark {
                    *mark = *mark + change.added - change.removed;
                } else if change.line < *mark {
                    *mark = change.line;
                }
            }
            self.0.dedup();
        }
    }
}

/// Lines that differ from the file, and those that were saved since it was opened.
#[derive(Default)]
pub struct ChangedLines {
    /// In order and without overlaps. The truth value says whether they are saved.
    ranges: Vec<(Range<usize>, bool)>,
}

impl ChangedLines {
    /// Whether the line is saved, or `None` if it was not changed.
    pub fn state(&self, line: usize) -> Option<bool> {
        let index = self.ranges.partition_point(|(range, _)| range.end <= line);
        let (range, saved) = self.ranges.get(index)?;
        range.contains(&line).then_some(*saved)
    }

    pub fn set_saved(&mut self) {
        for (_, saved) in &mut self.ranges {
            *saved = true;
        }
    }

    pub fn clear(&mut self) {
        self.ranges.clear();
    }

    pub fn update(&mut self, changes: &[LineChange]) {
        const MANY: usize = 1000;
        if MANY < changes.len() {
            // One range is precise enough, and building each one would take long.
            let first = changes.iter().map(|change| change.line).min().unwrap_or(0);
            let last = changes.iter().map(|c| c.line + c.added).max().unwrap_or(0);
            self.ranges = vec![(first..last + 1, false)];
            return;
        }
        for change in changes {
            self.add(change);
        }
    }

    fn add(&mut self, change: &LineChange) {
        let old = change.line..change.line + change.removed + 1;
        let new = change.line..change.line + change.added + 1;
        let shifted = |line: usize| line + change.added - change.removed;
        let mut ranges = Vec::with_capacity(self.ranges.len() + 2);
        for (range, saved) in &self.ranges {
            if range.start < old.start {
                ranges.push((range.start..range.end.min(old.start), *saved));
            }
        }
        ranges.push((new, false));
        for (range, saved) in &self.ranges {
            if old.end < range.end {
                let start = range.start.max(old.end);
                ranges.push((shifted(start)..shifted(range.end), *saved));
            }
        }
        self.ranges.clear();
        for (range, saved) in ranges {
            match self.ranges.last_mut() {
                Some((last, same)) if last.end == range.start && *same == saved => {
                    last.end = range.end;
                }
                _ => self.ranges.push((range, saved)),
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn change(line: usize, removed: usize, added: usize) -> LineChange {
        LineChange {
            line,
            removed,
            added,
        }
    }

    #[test]
    fn changed_lines_move_and_grow() {
        let mut lines = ChangedLines::default();
        lines.update(&[change(5, 0, 0)]);
        lines.set_saved();
        lines.update(&[change(2, 0, 2), change(10, 1, 0)]);
        let states: Vec<_> = (0..12).map(|line| lines.state(line)).collect();
        let mut expected = [None; 12];
        expected[2..5].fill(Some(false));
        expected[7] = Some(true);
        expected[10] = Some(false);
        assert_eq!(states, expected);
        lines.update(&[change(0, 11, 0)]);
        assert_eq!(lines.ranges, [(0..1, false)]);
    }

    #[test]
    fn bookmarks_move_with_their_lines() {
        let mut marks = Bookmarks::default();
        for line in [8, 3, 5] {
            marks.toggle(line);
        }
        marks.update(&[change(1, 0, 2)]);
        assert_eq!(marks.0, [5, 7, 10]);
        assert_eq!((marks.next(10), marks.previous(5)), (Some(5), Some(10)));
        marks.update(&[change(4, 4, 0)]);
        assert_eq!(marks.0, [4, 6]);
        marks.toggle(4);
        assert!(!marks.has(4) && marks.has(6));
    }
}
