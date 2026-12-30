//! The editor of one document: cursors and commands here, drawing and input in `view.rs`.

mod commands;
mod folding;
mod layout;
mod marks;
mod minimap;
mod view;
mod words;

use std::{ops::Range, sync::Arc};

use crate::{
    syntax::{Highlighter, Language},
    text::{
        buffer::{Buffer, Edit},
        document::{Document, Kind, Selection},
        search::Searcher,
    },
};
use folding::Folds;
use marks::{Bookmarks, ChangedLines};
pub use view::{Extras, Look, View};

/// How a document is indented and what is done while typing.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Options {
    pub tab_width: usize,
    /// How many columns a level of indentation has.
    pub indent_width: usize,
    pub indent_with_tabs: bool,
    pub auto_indent: bool,
    pub auto_close: bool,
}

impl Default for Options {
    fn default() -> Self {
        Self {
            tab_width: 4,
            indent_width: 4,
            indent_with_tabs: false,
            auto_indent: true,
            auto_close: false,
        }
    }
}

#[derive(Default)]
pub struct Editor {
    pub document: Document,
    pub options: Options,
    pub read_only: bool,
    /// Typing replaces the next character.
    pub overwrite: bool,
    pub view: View,
    /// In order and without overlaps. Never empty, except in the default value.
    selections: Vec<Selection>,
    /// The selection that was made last.
    primary: usize,
    highlighter: Highlighter,
    folds: Folds,
    bookmarks: Bookmarks,
    changed_lines: ChangedLines,
}

/// The replacement of one selection.
struct Replacement {
    range: Range<usize>,
    text: String,
    /// What is selected afterwards, counted from the start of the new text. Without it, the
    /// cursor is behind the text.
    select: Option<(usize, usize)>,
}

impl Editor {
    pub fn new(buffer: Buffer) -> Self {
        Self {
            document: Document::new(buffer),
            selections: vec![Selection::default()],
            ..Self::default()
        }
    }

    pub fn buffer(&self) -> &Buffer {
        self.document.buffer()
    }

    pub fn selections(&self) -> &[Selection] {
        &self.selections
    }

    pub fn primary(&self) -> Selection {
        self.selections
            .get(self.primary)
            .copied()
            .unwrap_or_default()
    }

    /// The text of the primary selection.
    pub fn selected_text(&self) -> String {
        self.buffer().slice(self.primary().range()).into_owned()
    }

    pub fn language(&self) -> Option<&Arc<Language>> {
        self.highlighter.language()
    }

    pub fn set_language(&mut self, language: Option<Arc<Language>>) {
        self.highlighter.set_language(language);
    }

    /// Moves the cursor and shows it.
    pub fn select(&mut self, anchor: usize, head: usize) {
        self.set_selections(vec![Selection::new(anchor, head)], 0);
    }

    /// Sorts the selections and joins those that overlap.
    fn set_selections(&mut self, selections: Vec<Selection>, primary: usize) {
        let length = self.buffer().len();
        let wanted = selections.get(primary).copied().unwrap_or_default();
        let mut sorted = selections;
        for selection in &mut sorted {
            selection.anchor = self.buffer().floor(selection.anchor.min(length));
            selection.head = self.buffer().floor(selection.head.min(length));
        }
        sorted.sort_by_key(|selection| (selection.range().start, selection.range().end));
        let mut result: Vec<Selection> = Vec::with_capacity(sorted.len());
        for selection in sorted {
            if let Some(last) = result.last_mut() {
                let (a, b) = (last.range(), selection.range());
                let touches = b.start < a.end || b.start == a.end && (a.is_empty() || b.is_empty());
                if touches {
                    let range = a.start..a.end.max(b.end);
                    let backwards = selection.head < selection.anchor || last.head < last.anchor;
                    *last = if backwards {
                        Selection::new(range.end, range.start)
                    } else {
                        Selection::new(range.start, range.end)
                    };
                    continue;
                }
            }
            result.push(selection);
        }
        if result.is_empty() {
            result.push(Selection::default());
        }
        let head = wanted.head.min(length);
        self.primary = result
            .iter()
            .position(|s| s.head == head || s.range().contains(&head))
            .unwrap_or(result.len() - 1);
        self.selections = result;
        for selection in &self.selections {
            let line = self.document.buffer().line_at(selection.head);
            self.folds.reveal(line);
        }
        self.view.on_cursor_moved();
    }

    pub fn has_selection(&self) -> bool {
        self.selections
            .iter()
            .any(|selection| !selection.is_empty())
    }

    /// Back to one cursor. Returns whether there was something to do.
    pub fn simplify_selection(&mut self) -> bool {
        let primary = self.primary();
        if 1 < self.selections.len() {
            self.set_selections(vec![primary], 0);
            true
        } else if !primary.is_empty() {
            self.select(primary.head, primary.head);
            true
        } else {
            false
        }
    }

    /// Applies edits that do not come from the cursors. The selection stays at its text.
    pub fn edit(&mut self, edits: Vec<Edit>) {
        if self.read_only || edits.is_empty() {
            return;
        }
        let after: Vec<Selection> = self
            .selections
            .iter()
            .map(|selection| {
                let range = selection.range();
                let start = moved(&edits, range.start, selection.is_empty());
                let end = moved(&edits, range.end, true).max(start);
                if selection.head < selection.anchor {
                    Selection::new(end, start)
                } else {
                    Selection::new(start, end)
                }
            })
            .collect();
        self.apply(edits, Kind::Other, after);
    }

    fn apply(&mut self, edits: Vec<Edit>, kind: Kind, after: Vec<Selection>) {
        let before = std::mem::take(&mut self.selections);
        self.document.edit(edits, kind, &before, &after);
        self.follow_changes();
        self.set_selections(after, self.primary);
    }

    /// Tells everything that knows line numbers about the last edits.
    fn follow_changes(&mut self) {
        let changes = self.document.take_line_changes();
        self.highlighter.update(&changes);
        self.folds.update(&changes);
        self.bookmarks.update(&changes);
        self.changed_lines.update(&changes);
        self.view.on_edit();
    }

    /// Replaces something at each selection.
    fn replace(&mut self, kind: Kind, make: impl Fn(&Self, Selection) -> Replacement) {
        if self.read_only {
            return;
        }
        let replacements: Vec<Replacement> = self
            .selections
            .iter()
            .map(|selection| make(self, *selection))
            .collect();
        let mut edits: Vec<Edit> = Vec::with_capacity(replacements.len());
        let mut after = Vec::with_capacity(replacements.len());
        let mut shift = 0isize;
        for replacement in replacements {
            let mut range = replacement.range;
            if let Some(last) = edits.last() {
                // For example, two cursors in a word that is deleted.
                range.start = range.start.max(last.range.end);
                range.end = range.end.max(range.start);
            }
            let start = range.start.wrapping_add_signed(shift);
            let length = replacement.text.len();
            let (anchor, head) = replacement.select.unwrap_or((length, length));
            after.push(Selection::new(start + anchor, start + head));
            shift += length as isize - range.len() as isize;
            edits.push(Edit::new(range, replacement.text));
        }
        if edits
            .iter()
            .all(|e| e.range.is_empty() && e.text.is_empty())
        {
            return;
        }
        self.apply(edits, kind, after);
    }

    pub fn undo(&mut self) {
        if !self.read_only
            && let Some(selections) = self.document.undo()
        {
            self.follow_changes();
            self.set_selections(selections, 0);
        }
    }

    pub fn redo(&mut self) {
        if !self.read_only
            && let Some(selections) = self.document.redo()
        {
            self.follow_changes();
            self.set_selections(selections, 0);
        }
    }

    pub fn set_saved(&mut self, state: u64) {
        self.document.set_saved(state);
        self.changed_lines.set_saved();
    }

    /// Takes over the text of a file that has changed. Can be undone.
    pub fn reload(&mut self, text: &Buffer) {
        let old = self.buffer();
        // Only the part that differs, so that the cursor and the folds stay where they are.
        let (old_text, new_text) = (old.to_string(), text.to_string());
        let start = old_text
            .bytes()
            .zip(new_text.bytes())
            .take_while(|(a, b)| a == b)
            .count();
        let start = old_text
            .floor_char_boundary(start)
            .min(new_text.floor_char_boundary(start));
        let end = old_text[start..]
            .chars()
            .rev()
            .zip(new_text[start..].chars().rev())
            .take_while(|(a, b)| a == b)
            .map(|(char, _)| char.len_utf8())
            .sum::<usize>();
        let edit = Edit::new(
            start..old_text.len() - end,
            &new_text[start..new_text.len() - end],
        );
        let read_only = std::mem::take(&mut self.read_only);
        self.edit(vec![edit]);
        self.read_only = read_only;
        self.document.set_saved(self.document.state());
        self.changed_lines.clear();
    }

    pub fn go_to(&mut self, line: usize, column: usize) {
        let buffer = self.buffer();
        let range = buffer.line_range(line.saturating_sub(1).min(buffer.line_count() - 1));
        let text = buffer.slice(range.clone());
        let offset = text
            .char_indices()
            .nth(column.saturating_sub(1))
            .map_or(text.len(), |(index, _)| index);
        let position = range.start + offset;
        self.select(position, position);
        self.view.center_cursor();
    }

    /// Line and column of a position, starting with 1.
    pub fn line_and_column(&self, position: usize) -> (usize, usize) {
        let buffer = self.buffer();
        let line = buffer.line_at(position);
        let start = buffer.line_start(line);
        // A line can be endless, and this is shown all the time.
        let column = if position - start < 1 << 20 {
            buffer.slice(start..position).chars().count()
        } else {
            position - start
        };
        (line + 1, column + 1)
    }

    /// Selects the next match behind the selection, or before it.
    pub fn find(&mut self, searcher: &Searcher, backwards: bool) -> Found {
        let selection = self.primary().range();
        let buffer = self.document.buffer();
        let (first, second) = if backwards {
            (
                searcher.previous(buffer, selection.start),
                searcher.previous(buffer, buffer.len()),
            )
        } else {
            let mut from = selection.end;
            if selection.is_empty()
                && searcher.next(buffer, from).ok().flatten() == Some(from..from)
            {
                from = words::next_char(buffer, from); // do not find the same empty match again
            }
            (searcher.next(buffer, from), Ok(None))
        };
        let around = |found: &Result<Option<Range<usize>>, _>| matches!(found, Ok(None));
        let wrapped = around(&first);
        let found = match (first, backwards) {
            (Ok(None), true) => second,
            (Ok(None), false) => searcher.next(buffer, 0),
            (first, _) => first,
        };
        match found {
            Ok(Some(range)) => {
                self.select(range.start, range.end);
                self.view.center_cursor_if_hidden();
                if wrapped { Found::Wrapped } else { Found::Yes }
            }
            Ok(None) => Found::No,
            Err(_) => Found::TooComplex,
        }
    }

    /// Replaces the selection if it is a match, and goes to the next one.
    pub fn replace_next(&mut self, searcher: &Searcher, replacement: &str) -> Found {
        let selection = self.primary().range();
        let edits = searcher.replacements(self.buffer(), selection.clone(), replacement);
        if let Ok(edits) = edits
            && let [edit] = edits.as_slice()
            && edit.range == selection
        {
            let end = edit.range.start + edit.text.len();
            self.edit(edits);
            self.select(end, end);
        }
        self.find(searcher, false)
    }

    /// Returns how many were replaced. `range` is `None` for the whole text.
    pub fn replace_all(
        &mut self,
        searcher: &Searcher,
        replacement: &str,
        range: Option<Range<usize>>,
    ) -> Option<usize> {
        let range = range.unwrap_or(0..self.buffer().len());
        let edits = searcher
            .replacements(self.buffer(), range, replacement)
            .ok()?;
        let count = edits.len();
        self.edit(edits);
        Some(count)
    }

    pub fn has_bookmarks(&self) -> bool {
        !self.bookmarks.is_empty()
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Found {
    Yes,
    /// The search went on at the other end of the text.
    Wrapped,
    No,
    TooComplex,
}

/// Where a position is after the edits. If text is inserted right there, `behind` decides on
/// which side of it.
fn moved(edits: &[Edit], position: usize, behind: bool) -> usize {
    let mut shift = 0isize;
    for edit in edits {
        let range = &edit.range;
        if position < range.start || position == range.start && !range.is_empty() {
            break;
        }
        if range.end < position || range.end == position && (behind || !range.is_empty()) {
            shift += edit.text.len() as isize - range.len() as isize;
        } else if range.start < position {
            // Within the replaced text.
            let inside = (position - range.start).min(edit.text.len());
            return (range.start + edit.text.floor_char_boundary(inside))
                .wrapping_add_signed(shift);
        } else {
            break;
        }
    }
    position.wrapping_add_signed(shift)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::text::search::{Query, Syntax};

    /// `|` is a cursor, and `[` and `]` are a selection. The primary one is the last.
    pub fn editor(text: &str) -> Editor {
        let mut plain = String::new();
        let mut selections = Vec::new();
        let mut open = None;
        for char in text.chars() {
            match char {
                '|' => selections.push(Selection::caret(plain.len())),
                '⟦' => open = Some(plain.len()),
                '⟧' => {
                    let anchor = open.take().expect("opened before");
                    selections.push(Selection::new(anchor, plain.len()));
                }
                _ => plain.push(char),
            }
        }
        let mut editor = Editor::new(plain.as_str().into());
        let last = selections.len().saturating_sub(1);
        editor.set_selections(selections, last);
        editor
    }

    pub fn state(editor: &Editor) -> String {
        let mut text = editor.buffer().to_string();
        for selection in editor.selections().iter().rev() {
            if selection.is_empty() {
                text.insert(selection.head, '|');
            } else {
                text.insert(selection.range().end, '⟧');
                text.insert(selection.range().start, '⟦');
            }
        }
        text
    }

    #[test]
    fn selections_are_joined_when_they_meet() {
        let mut editor = editor("abcdef|");
        editor.set_selections(
            vec![
                Selection::new(4, 2),
                Selection::new(3, 5),
                Selection::caret(0),
            ],
            1,
        );
        assert_eq!(state(&editor), "|ab⟦cde⟧f");
        assert_eq!(editor.primary, 1);
        editor.set_selections(vec![Selection::new(0, 2), Selection::new(2, 4)], 0);
        assert_eq!(editor.selections().len(), 2, "neighbours stay apart");
    }

    #[test]
    fn the_selection_stays_at_its_text() {
        let mut editor = editor("one ⟦two⟧ three|");
        editor.edit(vec![
            Edit::new(0..3, "x"),
            Edit::new(4..4, "_"),
            Edit::new(7..7, "!"),
        ]);
        assert_eq!(state(&editor), "x ⟦_two!⟧ three|");
        editor.undo();
        assert_eq!(state(&editor), "one ⟦two⟧ three|");
    }

    #[test]
    fn finding_goes_around() {
        let searcher = Searcher::new(&Query {
            text: "a".into(),
            ..Query::default()
        })
        .expect("valid");
        let mut editor = editor("a |b a");
        assert_eq!(editor.find(&searcher, false), Found::Yes);
        assert_eq!(state(&editor), "a b ⟦a⟧");
        assert_eq!(editor.find(&searcher, false), Found::Wrapped);
        assert_eq!(state(&editor), "⟦a⟧ b a");
        assert_eq!(editor.find(&searcher, true), Found::Wrapped);
        assert_eq!(state(&editor), "a b ⟦a⟧");
        assert_eq!(editor.replace_next(&searcher, "aa"), Found::Wrapped);
        assert_eq!(state(&editor), "⟦a⟧ b aa");
        assert_eq!(editor.replace_all(&searcher, "x", None), Some(3));
        assert_eq!(editor.buffer().to_string(), "x b xx");
    }

    #[test]
    fn empty_matches_do_not_stop_the_search() {
        let searcher = Searcher::new(&Query {
            text: "^".into(),
            syntax: Syntax::Regex,
            ..Query::default()
        })
        .expect("valid");
        let mut editor = editor("|a\nb\nc");
        for expected in ["a\n|b\nc", "a\nb\n|c", "|a\nb\nc"] {
            editor.find(&searcher, false);
            assert_eq!(state(&editor), expected);
        }
    }

    #[test]
    fn reloading_keeps_the_cursor() {
        let mut editor = editor("one\ntwo\nth|ree");
        editor.reload(&"one\ntwo and more\nthree".into());
        assert_eq!(state(&editor), "one\ntwo and more\nth|ree");
        assert!(!editor.document.is_modified());
        editor.undo();
        assert_eq!(editor.buffer().to_string(), "one\ntwo\nthree");
        assert!(editor.document.is_modified());
    }

    #[test]
    fn going_to_a_line() {
        let mut editor = editor("ä1\nb23\nc|");
        editor.go_to(2, 3);
        assert_eq!(state(&editor), "ä1\nb2|3\nc");
        assert_eq!(editor.line_and_column(editor.primary().head), (2, 3));
        editor.go_to(99, 99);
        assert_eq!(state(&editor), "ä1\nb23\nc|");
    }
}
