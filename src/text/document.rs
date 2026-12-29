//! A text with its history.

use std::ops::Range;

use super::buffer::{Buffer, Edit};

/// `head` is the end that moves. Without a selected text, both are the same.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Selection {
    pub anchor: usize,
    pub head: usize,
}

impl Selection {
    pub fn caret(position: usize) -> Self {
        Self {
            anchor: position,
            head: position,
        }
    }

    pub fn new(anchor: usize, head: usize) -> Self {
        Self { anchor, head }
    }

    pub fn range(&self) -> Range<usize> {
        self.anchor.min(self.head)..self.anchor.max(self.head)
    }

    pub fn is_empty(&self) -> bool {
        self.anchor == self.head
    }
}

/// Which edits are undone together.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    /// Continues the last step if that was typing at the same place, too.
    Typing,
    /// The same for deleting single characters.
    Deleting,
    Other,
}

/// `removed` was at `position`, and now `inserted` is there.
struct Change {
    position: usize,
    removed: String,
    inserted: String,
}

struct Step {
    /// Each group was applied at once, with positions after the group.
    groups: Vec<Vec<Change>>,
    kind: Kind,
    before: Vec<Selection>,
    after: Vec<Selection>,
    /// The number of the text that this step leads to, see [`Document::state`].
    state: u64,
}

/// `removed` line breaks behind the start of `line` were replaced with `added` ones.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct LineChange {
    pub line: usize,
    pub removed: usize,
    pub added: usize,
}

#[derive(Default)]
pub struct Document {
    buffer: Buffer,
    done: Vec<Step>,
    undone: Vec<Step>,
    /// Changes with every edit. Never the same for different texts.
    version: u64,
    /// The same number means the same text, also after undoing.
    state: u64,
    last_state: u64,
    saved_state: Option<u64>,
    line_changes: Vec<LineChange>,
}

impl Document {
    pub fn new(buffer: Buffer) -> Self {
        Self {
            buffer,
            saved_state: Some(0),
            ..Self::default()
        }
    }

    pub fn buffer(&self) -> &Buffer {
        &self.buffer
    }

    pub fn version(&self) -> u64 {
        self.version
    }

    pub fn state(&self) -> u64 {
        self.state
    }

    pub fn is_modified(&self) -> bool {
        self.saved_state != Some(self.state)
    }

    /// `state` is that of the text that was written.
    pub fn set_saved(&mut self, state: u64) {
        self.saved_state = Some(state);
        // Typing after saving is a step of its own, so that undoing leads to the saved text.
        if let Some(step) = self.done.last_mut() {
            step.kind = Kind::Other;
        }
    }

    /// The text differs from the file, whatever is undone.
    pub fn set_never_saved(&mut self) {
        self.saved_state = None;
    }

    pub fn can_undo(&self) -> bool {
        !self.done.is_empty()
    }

    pub fn can_redo(&self) -> bool {
        !self.undone.is_empty()
    }

    /// In the order in which they happened, since the last call.
    pub fn take_line_changes(&mut self) -> Vec<LineChange> {
        std::mem::take(&mut self.line_changes)
    }

    /// `edits` are in order and do not overlap. Edits that change nothing are left out.
    pub fn edit(
        &mut self,
        edits: Vec<Edit>,
        kind: Kind,
        before: &[Selection],
        after: &[Selection],
    ) {
        let mut edits = edits;
        edits.retain(|edit| !(edit.range.is_empty() && edit.text.is_empty()));
        if edits.is_empty() {
            return;
        }
        self.undone.clear();
        let changes = self.apply(edits);
        self.last_state += 1;
        self.state = self.last_state;

        let continues = kind != Kind::Other
            && self.done.last().is_some_and(|step| {
                step.kind == kind && step.after == before && changes.len() == before.len()
            });
        if continues && let Some(step) = self.done.last_mut() {
            step.after = after.to_vec();
            step.state = self.state;
            let last = step.groups.last_mut().filter(|group| group.len() == 1);
            match (last.and_then(|group| group.first_mut()), changes.as_slice()) {
                (Some(old), [new])
                    if new.removed.is_empty()
                        && new.position == old.position + old.inserted.len() =>
                {
                    old.inserted.push_str(&new.inserted);
                }
                _ => step.groups.push(changes),
            }
            return;
        }
        self.done.push(Step {
            groups: vec![changes],
            kind,
            before: before.to_vec(),
            after: after.to_vec(),
            state: self.state,
        });
    }

    /// The next typing starts a new step.
    pub fn end_step(&mut self) {
        if let Some(step) = self.done.last_mut() {
            step.kind = Kind::Other;
        }
    }

    fn apply(&mut self, edits: Vec<Edit>) -> Vec<Change> {
        let mut changes = Vec::with_capacity(edits.len());
        let mut shift = 0isize;
        let mut line_shift = 0isize;
        for edit in &edits {
            let removed = self.buffer.slice(edit.range.clone()).into_owned();
            let line_change = LineChange {
                line: self
                    .buffer
                    .line_at(edit.range.start)
                    .wrapping_add_signed(line_shift),
                removed: count(&removed),
                added: count(&edit.text),
            };
            line_shift += line_change.added as isize - line_change.removed as isize;
            self.line_changes.push(line_change);
            changes.push(Change {
                position: edit.range.start.wrapping_add_signed(shift),
                removed,
                inserted: edit.text.clone(),
            });
            shift += edit.text.len() as isize - edit.range.len() as isize;
        }
        self.buffer.apply(&edits);
        self.version += 1;
        changes
    }

    /// The selection from before the step.
    pub fn undo(&mut self) -> Option<Vec<Selection>> {
        let step = self.done.pop()?;
        for group in step.groups.iter().rev() {
            let edits = group.iter().map(|change| {
                let end = change.position + change.inserted.len();
                Edit::new(change.position..end, change.removed.clone())
            });
            self.apply(edits.collect());
        }
        self.state = self.done.last().map_or(0, |step| step.state);
        let selections = step.before.clone();
        self.undone.push(step);
        Some(selections)
    }

    /// The selection from after the step.
    pub fn redo(&mut self) -> Option<Vec<Selection>> {
        let mut step = self.undone.pop()?;
        for group in &step.groups {
            let mut shift = 0isize;
            let mut edits = Vec::with_capacity(group.len());
            for change in group {
                let start = change.position.wrapping_add_signed(-shift);
                edits.push(Edit::new(
                    start..start + change.removed.len(),
                    change.inserted.clone(),
                ));
                shift += change.inserted.len() as isize - change.removed.len() as isize;
            }
            self.apply(edits);
        }
        self.state = step.state;
        step.kind = Kind::Other;
        let selections = step.after.clone();
        self.done.push(step);
        Some(selections)
    }
}

fn count(text: &str) -> usize {
    text.bytes().filter(|b| *b == b'\n').count()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn caret(position: usize) -> Vec<Selection> {
        vec![Selection::caret(position)]
    }

    fn type_text(document: &mut Document, mut at: usize, text: &str) {
        for char in text.chars() {
            let edit = Edit::new(at..at, char);
            let next = at + char.len_utf8();
            document.edit(vec![edit], Kind::Typing, &caret(at), &caret(next));
            at = next;
        }
    }

    #[test]
    fn typing_is_undone_at_once_and_redone() {
        let mut document = Document::new("ab".into());
        type_text(&mut document, 1, "xyz");
        assert_eq!(document.buffer().to_string(), "axyzb");
        assert_eq!(document.undo(), Some(caret(1)));
        assert_eq!(document.buffer().to_string(), "ab");
        assert!(!document.is_modified());
        assert_eq!(document.undo(), None);
        assert_eq!(document.redo(), Some(caret(4)));
        assert_eq!(document.buffer().to_string(), "axyzb");
        // Typing somewhere else is a new step.
        type_text(&mut document, 0, "1");
        type_text(&mut document, 5, "2");
        assert_eq!(document.buffer().to_string(), "1axyz2b");
        document.undo();
        assert_eq!(document.buffer().to_string(), "1axyzb");
    }

    #[test]
    fn several_edits_at_once() {
        let mut document = Document::new("one two one\ntwo".into());
        let edits = vec![
            Edit::new(0..3, "1\n1"),
            Edit::new(4..7, ""),
            Edit::new(8..11, "three"),
            Edit::new(12..12, "x"),
        ];
        let before = [Selection::new(0, 3)];
        document.edit(edits, Kind::Other, &before, &caret(1));
        assert_eq!(document.buffer().to_string(), "1\n1  three\nxtwo");
        let changes = document.take_line_changes();
        assert_eq!(
            changes[0],
            LineChange {
                line: 0,
                removed: 0,
                added: 1
            }
        );
        assert_eq!(changes[3].line, 2, "counted after the edits before it");
        assert_eq!(document.undo(), Some(before.to_vec()));
        assert_eq!(document.buffer().to_string(), "one two one\ntwo");
        document.redo();
        assert_eq!(document.buffer().to_string(), "1\n1  three\nxtwo");
    }

    #[test]
    fn knows_whether_the_saved_text_is_back() {
        let mut document = Document::new("".into());
        type_text(&mut document, 0, "a");
        assert!(document.is_modified());
        document.set_saved(document.state());
        type_text(&mut document, 1, "b");
        assert!(document.is_modified());
        document.undo();
        assert!(!document.is_modified(), "undoing stops at the saved text");
        document.undo();
        assert!(document.is_modified());
        // A new edit must not be taken for the saved one.
        type_text(&mut document, 0, "c");
        assert!(document.is_modified());
    }
}
