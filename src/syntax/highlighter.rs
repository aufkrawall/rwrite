//! Remembers the state at the start of each line, so that showing a line does not need the
//! text before it.

use std::{collections::HashMap, rc::Rc, sync::Arc};

use super::{Language, Span, State};
use crate::text::{buffer::Buffer, document::LineChange};

/// Longer lines stay without colors.
const MAX_LINE: usize = 20_000;
/// So many remembered lines are more than any window shows.
const MAX_CACHE: usize = 1000;

#[derive(Default)]
pub struct Highlighter {
    language: Option<Arc<Language>>,
    /// The state at the start of each line. Right for the lines before `valid`.
    states: Vec<State>,
    valid: usize,
    /// Behind this line, the old states are right again once one of them is confirmed.
    changed_until: usize,
    old_valid: usize,
    lines: HashMap<usize, Rc<[Span]>>,
}

impl Highlighter {
    pub fn language(&self) -> Option<&Arc<Language>> {
        self.language.as_ref()
    }

    pub fn set_language(&mut self, language: Option<Arc<Language>>) {
        *self = Self {
            language,
            ..Self::default()
        };
    }

    pub fn update(&mut self, changes: &[LineChange]) {
        const MANY: usize = 64;
        if self.language.is_none() || changes.is_empty() {
            return;
        }
        self.lines.clear();
        if MANY < changes.len() {
            let first = changes.iter().map(|change| change.line).min().unwrap_or(0);
            self.states.truncate(first + 1);
            self.valid = self.valid.min(first + 1);
            self.old_valid = self.valid;
            return;
        }
        for change in changes {
            let first = change.line + 1;
            if self.states.len() < first + change.removed {
                self.states.truncate(first);
                self.old_valid = self.old_valid.min(first);
            } else {
                let new = std::iter::repeat_n(State::default(), change.added);
                self.states.splice(first..first + change.removed, new);
                self.old_valid = (self.old_valid + change.added)
                    .saturating_sub(change.removed)
                    .max(first);
            }
            if first <= self.changed_until {
                // An older change further down has moved.
                self.changed_until =
                    (self.changed_until + change.added).saturating_sub(change.removed);
            }
            self.changed_until = self.changed_until.max(first + change.added);
            self.valid = self.valid.min(first);
        }
        self.old_valid = self.old_valid.min(self.states.len());
    }

    /// Makes the state of `line` known. Returns `false` if that takes longer than `time`, and
    /// goes on with the next call.
    pub fn prepare(&mut self, buffer: &Buffer, line: usize, time: std::time::Duration) -> bool {
        let Some(language) = self.language.clone() else {
            return true;
        };
        if self.states.is_empty() {
            self.states.push(State::default());
            self.valid = 1;
        }
        let start = std::time::Instant::now();
        let mut spans = Vec::new();
        let line = line.min(buffer.line_count() - 1);
        while self.valid <= line {
            let at = self.valid;
            spans.clear();
            let state = run(&language, buffer, at - 1, self.states[at - 1], &mut spans);
            if self.states.len() <= at {
                self.states.push(state);
            } else {
                let same = self.states[at] == state;
                self.states[at] = state;
                if same && self.changed_until <= at && at < self.old_valid {
                    self.valid = self.old_valid;
                    self.changed_until = 0;
                    continue;
                }
            }
            self.valid += 1;
            self.old_valid = self.old_valid.max(self.valid);
            if self.valid.is_multiple_of(64) && time < start.elapsed() {
                return false;
            }
        }
        true
    }

    /// Call [`Self::prepare`] before.
    pub fn line(&mut self, buffer: &Buffer, line: usize) -> Rc<[Span]> {
        if self.language.is_none() {
            return Rc::default();
        }
        if let Some(spans) = self.lines.get(&line) {
            return Rc::clone(spans);
        }
        let spans: Rc<[Span]> = self.spans(buffer, line).into();
        if line < self.valid {
            if MAX_CACHE < self.lines.len() {
                self.lines.clear();
            }
            self.lines.insert(line, Rc::clone(&spans));
        }
        spans
    }

    /// The same without remembering it, for lines that are not on the screen. Without
    /// [`Self::prepare`], it is a guess.
    pub fn spans(&self, buffer: &Buffer, line: usize) -> Vec<Span> {
        let mut spans = Vec::new();
        if let Some(language) = &self.language {
            let known = self.states[..self.valid].get(line);
            let state = known.copied().unwrap_or_default();
            run(language, buffer, line, state, &mut spans);
        }
        spans
    }
}

fn run(
    language: &Language,
    buffer: &Buffer,
    line: usize,
    state: State,
    spans: &mut Vec<Span>,
) -> State {
    let range = buffer.line_range(line);
    if MAX_LINE < range.len() {
        return state;
    }
    language.highlight(&buffer.slice(range), state, spans)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        syntax::Languages,
        text::{
            buffer::Edit,
            document::{Document, Kind},
        },
    };
    use std::time::Duration;

    const LONG: Duration = Duration::from_secs(10);

    fn check(highlighter: &mut Highlighter, document: &Document, line: usize) {
        let mut fresh = Highlighter::default();
        fresh.set_language(highlighter.language.clone());
        assert!(fresh.prepare(document.buffer(), line, LONG));
        assert!(highlighter.prepare(document.buffer(), line, LONG));
        let wrong = (0..=line).find(|line| highlighter.states[*line] != fresh.states[*line]);
        assert_eq!(
            wrong, None,
            "the first line with another state than after a new start"
        );
    }

    #[test]
    fn edits_lead_to_the_same_states_as_a_new_start() {
        let text = "a /* b\nc\n*/ d\ne\n\"x\ny\n".repeat(20);
        let mut document = Document::new(text.as_str().into());
        let mut highlighter = Highlighter::default();
        highlighter.set_language(Languages::load(None).by_name("C"));
        check(&mut highlighter, &document, 100);
        let line = |document: &Document, line| document.buffer().line_start(line);
        // Open a comment, close it, remove and add lines, and do several things at once.
        for step in 0..600 {
            let at = line(&document, step * 37 % 90);
            let later = line(&document, step * 37 % 90 + 3);
            let edits = match step % 6 {
                0 => vec![Edit::new(at..at, "/*")],
                1 => vec![Edit::new(at..at, "*/")],
                2 => vec![Edit::new(at..later, "")],
                3 => vec![Edit::new(at..at, "x\n/*\ny\n")],
                4 => vec![Edit::new(at..at, "*/\n"), Edit::new(later..later, "/*\n\n")],
                _ => vec![Edit::new(at..later, "\n\n\n\n*/")],
            };
            document.edit(edits, Kind::Other, &[], &[]);
            highlighter.update(&document.take_line_changes());
            let last = document.buffer().line_count() - 1;
            check(&mut highlighter, &document, [last, last / 2, 5][step % 3]);
        }
    }
}
