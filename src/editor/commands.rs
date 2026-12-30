//! What typing and the commands of the menus do with the text.

use std::{collections::HashSet, ops::RangeInclusive};

use super::{Editor, Replacement, folding, words};
use crate::{
    actions::Action,
    text::{
        buffer::Edit,
        document::{Kind, Selection},
        search::{Query, Searcher, Syntax},
    },
};

/// Finding all occurrences stops here, because each one becomes a cursor.
const MAX_CURSORS: usize = 10_000;

impl Editor {
    /// Runs a command that only concerns the text. Returns `false` for all others.
    pub fn run(&mut self, action: Action) -> bool {
        match action {
            Action::Undo => self.undo(),
            Action::Redo => self.redo(),
            Action::SelectAll => self.select_without_scrolling(0, self.buffer().len()),
            Action::AddNextOccurrence => self.add_next_occurrence(),
            Action::SelectOccurrences => self.select_occurrences(),
            Action::SelectLine => self.select_lines(),
            Action::DuplicateLines => self.duplicate(),
            Action::DeleteLines => self.delete_lines(),
            Action::MoveLinesUp => self.move_lines(true),
            Action::MoveLinesDown => self.move_lines(false),
            Action::JoinLines => self.join_lines(),
            Action::Indent => self.indent_lines(false),
            Action::Outdent => self.indent_lines(true),
            Action::ToggleComment => self.toggle_comment(),
            Action::SortLines => {
                self.change_lines(|lines| lines.sort_by_cached_key(|line| sort_key(line)))
            }
            Action::SortLinesDescending => self.change_lines(|lines| {
                lines.sort_by_cached_key(|line| std::cmp::Reverse(sort_key(line)));
            }),
            Action::RemoveDuplicateLines => self.change_lines(|lines| {
                let mut seen = HashSet::new();
                lines.retain(|line| seen.insert(line.clone()));
            }),
            Action::RemoveEmptyLines => {
                self.change_lines(|lines| lines.retain(|line| !line.trim().is_empty()));
            }
            Action::TrimTrailing => self.trim_trailing(),
            Action::Uppercase => self.change_case(|text| text.to_uppercase()),
            Action::Lowercase => self.change_case(|text| text.to_lowercase()),
            Action::Capitalize => self.change_case(capitalize),
            Action::TabsToSpaces => self.convert_indentation(false),
            Action::SpacesToTabs => self.convert_indentation(true),
            Action::GoToBracket => {
                let pair = words::bracket_pair(self.buffer(), self.primary().head);
                if let Some((_, partner)) = pair {
                    self.select(partner, partner);
                }
            }
            Action::ToggleBookmark => {
                let line = self.buffer().line_at(self.primary().head);
                self.bookmarks.toggle(line);
            }
            Action::NextBookmark | Action::PreviousBookmark => {
                let line = self.buffer().line_at(self.primary().head);
                let target = if action == Action::NextBookmark {
                    self.bookmarks.next(line)
                } else {
                    self.bookmarks.previous(line)
                };
                if let Some(line) = target {
                    let position = self.buffer().line_start(line);
                    self.select(position, position);
                    self.view.center_cursor_if_hidden();
                }
            }
            Action::ClearBookmarks => self.bookmarks.clear(),
            Action::ToggleFold => {
                let line = self.buffer().line_at(self.primary().head);
                self.toggle_fold(line);
            }
            Action::FoldAll => {
                self.folds
                    .fold_all(self.document.buffer(), self.options.tab_width);
                self.leave_folds();
            }
            Action::UnfoldAll => {
                self.folds.clear();
                self.view.on_edit();
            }
            _ => return false,
        }
        true
    }

    fn select_without_scrolling(&mut self, anchor: usize, head: usize) {
        self.select(anchor, head);
        self.view.stay();
    }

    /// Folds the block at `line` or the one around it.
    pub fn toggle_fold(&mut self, line: usize) {
        if self.folds.is_folded(line) {
            self.folds.unfold(line);
        } else {
            let buffer = self.document.buffer();
            let tab = self.options.tab_width;
            let start = (0..=line).rev().take(5000).find_map(|start| {
                let end = folding::block_end(buffer, start, tab)?;
                (start == line || line <= end).then_some((start, end))
            });
            if let Some((start, end)) = start {
                self.folds.fold(start, end);
                self.leave_folds();
            }
        }
        self.view.on_edit();
    }

    /// Moves cursors out of lines that are hidden now.
    fn leave_folds(&mut self) {
        let buffer = self.document.buffer();
        let moved: Vec<Selection> = self
            .selections
            .iter()
            .map(|selection| {
                let line = buffer.line_at(selection.head);
                if self.folds.is_hidden(line) {
                    Selection::caret(buffer.line_end(self.folds.visible(line)))
                } else {
                    *selection
                }
            })
            .collect();
        self.set_selections(moved, self.primary);
        self.view.on_edit();
    }

    fn indent_text(&self, columns: usize) -> String {
        if self.options.indent_with_tabs {
            let tab = self.options.tab_width;
            "\t".repeat(columns / tab) + &" ".repeat(columns % tab)
        } else {
            " ".repeat(columns)
        }
    }

    /// Whitespace at the start of a line, up to `limit`.
    fn leading(&self, line: usize, limit: usize) -> String {
        let start = self.buffer().line_start(line);
        let text = self.buffer().slice(start..limit.max(start));
        let end = text
            .find(|char| char != ' ' && char != '\t')
            .unwrap_or(text.len());
        text[..end].to_owned()
    }

    fn columns(&self, whitespace: &str) -> usize {
        let tab = self.options.tab_width;
        whitespace.chars().fold(0, |column, char| {
            if char == '\t' {
                column + tab - column % tab
            } else {
                column + 1
            }
        })
    }

    /// Text from the keyboard.
    pub fn type_text(&mut self, text: &str) {
        let mut chars = text.chars();
        let single = chars.next().filter(|_| chars.next().is_none());
        if self.options.auto_close
            && let Some(char) = single
            && self.type_pair(char)
        {
            return;
        }
        let closes = single.is_some_and(words::is_closing) && self.options.auto_indent;
        let overwrite = self.overwrite;
        self.replace(Kind::Typing, |editor, selection| {
            let mut range = selection.range();
            let buffer = editor.buffer();
            if overwrite && range.is_empty() && buffer.char_after(range.end) != Some('\n') {
                range.end = words::next_char(buffer, range.end);
            }
            let mut new = text.to_owned();
            if closes && selection.is_empty() {
                // A bracket that closes a block goes one level back.
                let line = buffer.line_at(range.start);
                let start = buffer.line_start(line);
                let before = buffer.slice(start..range.start);
                if !before.is_empty() && before.trim().is_empty() {
                    let column = editor.columns(&before);
                    let less = column.saturating_sub(editor.options.indent_width);
                    new.insert_str(0, &editor.indent_text(less));
                    range.start = start;
                }
            }
            Replacement {
                range,
                text: new,
                select: None,
            }
        });
    }

    /// Adds the closing bracket or quote, or types over it. Returns whether it did something.
    fn type_pair(&mut self, char: char) -> bool {
        let quote = "\"'`".contains(char);
        let close = if quote {
            Some(char)
        } else {
            words::closing(char)
        };
        let buffer = self.document.buffer();
        let all = |test: &dyn Fn(&Selection) -> bool| self.selections.iter().all(test);
        if (quote || words::is_closing(char))
            && all(&|s| s.is_empty() && buffer.char_after(s.head) == Some(char))
        {
            let moved = self
                .selections
                .iter()
                .map(|s| Selection::caret(s.head + char.len_utf8()));
            let moved = moved.collect();
            self.set_selections(moved, self.primary);
            return true;
        }
        let Some(close) = close else { return false };
        let is_free = |s: &Selection| {
            let after = buffer.char_after(s.head);
            let before = buffer.char_before(s.head);
            after.is_none_or(|c| c.is_whitespace() || words::is_closing(c) || ",;".contains(c))
                && !(quote && before.is_some_and(|c| c.is_alphanumeric() || c == char || c == '\\'))
        };
        if !all(&|s| !s.is_empty()) && !all(&is_free) {
            return false;
        }
        self.replace(Kind::Typing, |editor, selection| {
            let inside = editor.buffer().slice(selection.range());
            let start = char.len_utf8();
            Replacement {
                text: format!("{char}{inside}{close}"),
                select: Some((start, start + inside.len())),
                range: selection.range(),
            }
        });
        true
    }

    pub fn type_line_break(&mut self) {
        let indent_after = self.language().and_then(|language| language.indent_after);
        self.replace(Kind::Other, |editor, selection| {
            let range = selection.range();
            if !editor.options.auto_indent {
                return Replacement {
                    range,
                    text: "\n".into(),
                    select: None,
                };
            }
            let buffer = editor.buffer();
            let line = buffer.line_at(range.start);
            let leading = editor.leading(line, range.start);
            let start = buffer.line_start(line);
            let before = buffer.slice(start.max(range.start.saturating_sub(200))..range.start);
            let last = before.trim_end().chars().next_back();
            let open =
                last.filter(|char| words::closing(*char).is_some() || Some(*char) == indent_after);
            if open.is_none() || editor.language().is_none() {
                return Replacement {
                    range,
                    text: format!("\n{leading}"),
                    select: None,
                };
            }
            let more = editor.columns(&leading) + editor.options.indent_width;
            let mut text = format!("\n{}", editor.indent_text(more));
            let cursor = text.len();
            // Between two brackets, the closing one gets a line of its own.
            if open.and_then(words::closing) == buffer.char_after(range.end)
                && buffer.char_after(range.end).is_some()
            {
                text.push('\n');
                text.push_str(&leading);
            }
            Replacement {
                range,
                text,
                select: Some((cursor, cursor)),
            }
        });
        // Undoing should not remove several lines at once, but each line with its text.
        self.document.end_step();
    }

    pub fn backspace(&mut self, word: bool) {
        self.replace(Kind::Deleting, |editor, selection| {
            let mut range = selection.range();
            let buffer = editor.buffer();
            if range.is_empty() {
                range.start = if word {
                    words::previous_word(buffer, range.end)
                } else {
                    editor.before_backspace(range.end)
                };
                // An empty pair goes together.
                if editor.options.auto_close
                    && !word
                    && let (Some(open), Some(close)) =
                        (buffer.char_before(range.end), buffer.char_after(range.end))
                    && (words::closing(open) == Some(close)
                        || open == close && "\"'`".contains(open))
                {
                    range.end += close.len_utf8();
                }
            }
            Replacement {
                range,
                text: String::new(),
                select: None,
            }
        });
    }

    /// Spaces of an indentation are removed level by level.
    fn before_backspace(&self, position: usize) -> usize {
        let buffer = self.buffer();
        let start = buffer.line_start(buffer.line_at(position));
        let width = self.options.indent_width;
        if !self.options.indent_with_tabs && start < position && position - start <= 400 {
            let before = buffer.slice(start..position);
            if before.bytes().all(|b| b == b' ') {
                return start + (before.len() - 1) / width * width;
            }
        }
        words::previous_char(buffer, position)
    }

    pub fn delete(&mut self, word: bool) {
        self.replace(Kind::Deleting, |editor, selection| {
            let mut range = selection.range();
            if range.is_empty() {
                range.end = if word {
                    words::next_word(editor.buffer(), range.end)
                } else {
                    words::next_char(editor.buffer(), range.end)
                };
            }
            Replacement {
                range,
                text: String::new(),
                select: None,
            }
        });
    }

    /// The Tab key.
    pub fn type_tab(&mut self) {
        let several_lines = self.selections.iter().any(|selection| {
            let range = selection.range();
            self.buffer().line_at(range.start) != self.buffer().line_at(range.end)
        });
        if several_lines {
            self.indent_lines(false);
            return;
        }
        self.replace(Kind::Typing, |editor, selection| {
            let range = selection.range();
            let text = if editor.options.indent_with_tabs {
                "\t".into()
            } else {
                let start = editor
                    .buffer()
                    .line_start(editor.buffer().line_at(range.start));
                let column = editor.columns(&editor.buffer().slice(start..range.start));
                let width = editor.options.indent_width;
                " ".repeat(width - column % width)
            };
            Replacement {
                range,
                text,
                select: None,
            }
        });
    }

    /// What is copied. Without a selection, that is the whole line.
    pub fn copy(&self) -> String {
        let buffer = self.buffer();
        if !self.has_selection() {
            let line = buffer.line_at(self.primary().head);
            return format!("{}\n", buffer.line(line));
        }
        let parts: Vec<_> = self
            .selections
            .iter()
            .filter(|selection| !selection.is_empty())
            .map(|selection| buffer.slice(selection.range()))
            .collect();
        parts.join("\n")
    }

    pub fn cut(&mut self) -> String {
        let text = self.copy();
        if self.has_selection() {
            self.replace(Kind::Other, |_, selection| Replacement {
                range: selection.range(),
                text: String::new(),
                select: None,
            });
        } else {
            self.delete_lines();
        }
        text
    }

    /// `whole_lines` is for a text that was copied without a selection.
    pub fn paste(&mut self, text: &str, whole_lines: bool) {
        let text = text.replace("\r\n", "\n").replace('\r', "\n");
        self.document.end_step();
        if whole_lines && !self.has_selection() {
            let lines = self.selected_lines();
            let edits = lines.iter().map(|lines| {
                let start = self.buffer().line_start(*lines.start());
                Edit::new(start..start, text.clone())
            });
            self.edit(edits.collect());
            return;
        }
        let parts: Vec<&str> = text.split('\n').collect();
        let each = 1 < parts.len() && parts.len() == self.selections.len();
        let next = std::cell::Cell::new(0);
        self.replace(Kind::Other, |_, selection| {
            let index = next.replace(next.get() + 1);
            Replacement {
                range: selection.range(),
                text: if each {
                    parts[index].to_owned()
                } else {
                    text.clone()
                },
                select: None,
            }
        });
    }

    /// Text from an input method, a completion or a menu.
    pub fn insert(&mut self, text: &str) {
        self.replace(Kind::Other, |_, selection| Replacement {
            range: selection.range(),
            text: text.to_owned(),
            select: None,
        });
    }

    /// The lines of each selection. Selections in the same line count once.
    fn selected_lines(&self) -> Vec<RangeInclusive<usize>> {
        let buffer = self.buffer();
        let mut result: Vec<RangeInclusive<usize>> = Vec::new();
        for selection in &self.selections {
            let range = selection.range();
            let first = buffer.line_at(range.start);
            let mut last = buffer.line_at(range.end);
            // A selection that ends at the start of a line does not mean that line.
            if first < last && range.end == buffer.line_start(last) {
                last -= 1;
            }
            match result.last_mut() {
                Some(before) if first <= *before.end() => {
                    *before = *before.start()..=last.max(*before.end());
                }
                _ => result.push(first..=last),
            }
        }
        result
    }

    fn select_lines(&mut self) {
        let buffer = self.buffer();
        let lines = self.selected_lines();
        let extends = |lines: &RangeInclusive<usize>| {
            // Again adds the next line.
            let start = buffer.line_start(*lines.start());
            let end = buffer.line_start(lines.end() + 1);
            let is_selected = self.selections.iter().any(|s| s.range() == (start..end));
            let end = if is_selected {
                buffer.line_start(lines.end() + 2)
            } else {
                end
            };
            Selection::new(start, end)
        };
        let selections = lines.iter().map(extends).collect();
        self.set_selections(selections, self.primary);
    }

    fn duplicate(&mut self) {
        if self.has_selection() {
            self.replace(Kind::Other, |editor, selection| {
                let text = editor.buffer().slice(selection.range()).into_owned();
                let end = selection.range().end;
                Replacement {
                    range: end..end,
                    select: Some((0, text.len())),
                    text,
                }
            });
            return;
        }
        let edits = self.selected_lines().into_iter().map(|lines| {
            let buffer = self.buffer();
            let range = buffer.line_start(*lines.start())..buffer.line_end(*lines.end());
            let text = buffer.slice(range.clone());
            // Before the line, so that the cursor moves to the copy below.
            Edit::new(range.start..range.start, format!("{text}\n"))
        });
        self.edit(edits.collect());
    }

    fn delete_lines(&mut self) {
        let buffer = self.buffer();
        let edits: Vec<Edit> = self
            .selected_lines()
            .into_iter()
            .map(|lines| {
                let mut start = buffer.line_start(*lines.start());
                let end = buffer.line_start(lines.end() + 1);
                if lines.end() + 1 == buffer.line_count() && start != 0 {
                    start -= 1; // the last line takes the line break before it along
                }
                Edit::new(start..end, "")
            })
            .collect();
        self.edit(join_neighbours(edits));
        self.simplify_selection();
    }

    fn move_lines(&mut self, up: bool) {
        let buffer = self.buffer();
        let blocks = self.selected_lines();
        let blocked = if up {
            blocks.first().is_none_or(|lines| *lines.start() == 0)
        } else {
            let last = buffer.line_count() - 1;
            blocks.last().is_none_or(|lines| *lines.end() == last)
        };
        if blocked || self.read_only {
            return;
        }
        // The neighbour goes to the other side, so the cursor stays at its text.
        let mut edits = Vec::new();
        for lines in &blocks {
            let start = buffer.line_start(*lines.start());
            let end = buffer.line_end(*lines.end());
            if up {
                let other = buffer.line_range(lines.start() - 1);
                let text = buffer.slice(other.clone());
                edits.push(Edit::new(other.start..start, ""));
                edits.push(Edit::new(end..end, format!("\n{text}")));
            } else {
                let other = buffer.line_range(lines.end() + 1);
                let text = buffer.slice(other.clone());
                edits.push(Edit::new(start..start, format!("{text}\n")));
                edits.push(Edit::new(end..other.end, ""));
            }
        }
        if edits.windows(2).any(|e| e[1].range.start < e[0].range.end) {
            return; // blocks with only one line between them
        }
        let mut after = Vec::with_capacity(self.selections.len());
        for selection in &self.selections {
            let line = buffer.line_at(selection.range().start);
            let block = blocks.iter().find(|lines| lines.contains(&line));
            let Some(block) = block else { continue };
            let distance = if up {
                -(buffer.line_range(block.start() - 1).len() as isize + 1)
            } else {
                buffer.line_range(block.end() + 1).len() as isize + 1
            };
            after.push(Selection::new(
                selection.anchor.wrapping_add_signed(distance),
                selection.head.wrapping_add_signed(distance),
            ));
        }
        self.apply(edits, Kind::Other, after);
    }

    fn join_lines(&mut self) {
        let buffer = self.buffer();
        let mut edits = Vec::new();
        for lines in self.selected_lines() {
            let last = (*lines.end())
                .max(lines.start() + 1)
                .min(buffer.line_count() - 1);
            for line in *lines.start()..last {
                let end = buffer.line_end(line);
                let next = buffer.line(line + 1);
                let gap = next.len() - next.trim_start().len();
                let space = if next.trim().is_empty() || buffer.line(line).ends_with(' ') {
                    ""
                } else {
                    " "
                };
                edits.push(Edit::new(end..end + 1 + gap, space));
            }
        }
        self.edit(edits);
    }

    pub fn indent_lines(&mut self, less: bool) {
        let buffer = self.buffer();
        let width = self.options.indent_width;
        let mut edits = Vec::new();
        for line in self.selected_lines().into_iter().flatten() {
            let start = buffer.line_start(line);
            let leading = self.leading(line, buffer.line_end(line));
            let column = self.columns(&leading);
            let is_empty = leading.len() == buffer.line_range(line).len();
            if !less && is_empty && self.has_selection() {
                continue;
            }
            let column = if less {
                column.saturating_sub(1) / width * width
            } else {
                (column / width + 1) * width
            };
            let new = self.indent_text(column);
            if new != leading {
                // Only what changes, so that a cursor in front of the text stays there.
                let same = new
                    .bytes()
                    .zip(leading.bytes())
                    .take_while(|(a, b)| a == b)
                    .count();
                edits.push(Edit::new(start + same..start + leading.len(), &new[same..]));
            }
        }
        self.edit(edits);
    }

    fn toggle_comment(&mut self) {
        let Some(language) = self.language().cloned() else {
            return;
        };
        let buffer = self.buffer();
        let Some(mark) = language.line_comment() else {
            if let Some((open, close)) = language.block_comment() {
                self.toggle_block_comment(open, close);
            }
            return;
        };
        // Other white space can have several bytes, and then the column of one line could lie
        // within a character of another.
        let indent = |text: &str| text.len() - text.trim_start_matches([' ', '\t']).len();
        let mut edits = Vec::new();
        for block in self.selected_lines() {
            let is_single = block.start() == block.end();
            let lines: Vec<(usize, String)> = block
                .map(|line| (buffer.line_start(line), buffer.line(line).into_owned()))
                .filter(|(_, text)| is_single || !text.trim().is_empty())
                .collect();
            let marks: Option<Vec<usize>> = lines
                .iter()
                .map(|(_, text)| language.commented_out(&text[indent(text)..]))
                .collect();
            if let Some(marks) = marks {
                for ((start, text), length) in lines.iter().zip(marks) {
                    let at = indent(text);
                    let mut end = at + length;
                    end += usize::from(text[end..].starts_with(' '));
                    edits.push(Edit::new(start + at..start + end, ""));
                }
            } else {
                let columns = lines.iter().map(|(_, text)| indent(text));
                let column = columns.min().unwrap_or(0);
                for (start, _) in &lines {
                    edits.push(Edit::new(
                        start + column..start + column,
                        format!("{mark} "),
                    ));
                }
            }
        }
        self.edit(edits);
    }

    fn toggle_block_comment(&mut self, open: &str, close: &str) {
        let buffer = self.buffer();
        let hidden = hidden_marks(open, close);
        let mut edits = Vec::new();
        for lines in self.selected_lines() {
            let start = buffer.line_start(*lines.start());
            let end = buffer.line_end(*lines.end());
            let text = buffer.slice(start..end);
            let content = text.trim();
            if content.is_empty() {
                continue;
            }
            let from = start + text.len() - text.trim_start().len();
            let to = from + content.len();
            // Not `<!-- a --> b <!-- c -->`, which only begins and ends like one comment.
            let inside = content.strip_prefix(open).and_then(|rest| {
                let inside = rest.strip_suffix(close)?;
                (rest.find(close) == Some(inside.len())).then_some(inside)
            });
            if let Some(inside) = inside {
                let before = open.len() + usize::from(inside.starts_with(' '));
                let after = close.len() + usize::from(1 < inside.len() && inside.ends_with(' '));
                edits.push(Edit::new(from..from + before, ""));
                let back = hidden.iter().map(|(mark, other)| (other.as_str(), *mark));
                replace_marks(
                    &mut edits,
                    from + open.len(),
                    inside,
                    &back.collect::<Vec<_>>(),
                );
                edits.push(Edit::new(to - after..to, ""));
            } else {
                edits.push(Edit::new(from..from, format!("{open} ")));
                let hide = hidden.iter().map(|(mark, other)| (*mark, other.as_str()));
                replace_marks(&mut edits, from, content, &hide.collect::<Vec<_>>());
                edits.push(Edit::new(to..to, format!(" {close}")));
            }
        }
        self.edit(edits);
    }

    /// The selected lines, or all of them without a selection.
    fn change_lines(&mut self, change: impl Fn(&mut Vec<String>)) {
        let buffer = self.buffer();
        let mut blocks = self.selected_lines();
        if !self.has_selection() {
            let last = buffer.line_count() - 1;
            // An empty line at the end is only the line break of the last one.
            let last = last - usize::from(last != 0 && buffer.line_range(last).is_empty());
            blocks.clear();
            blocks.push(0..=last);
        }
        let mut edits = Vec::new();
        for lines in blocks {
            let range = buffer.line_start(*lines.start())..buffer.line_end(*lines.end());
            let old = buffer.slice(range.clone());
            let mut lines: Vec<String> = old.split('\n').map(str::to_owned).collect();
            change(&mut lines);
            let new = lines.join("\n");
            if new != old {
                edits.push(Edit::new(range, new));
            }
        }
        self.edit(edits);
    }

    /// In the whole text.
    pub fn trim_trailing(&mut self) {
        let buffer = self.buffer();
        let mut edits = Vec::new();
        for line in 0..buffer.line_count() {
            let range = buffer.line_range(line);
            let text = buffer.slice(range.clone());
            let length = text.trim_end_matches([' ', '\t']).len();
            if length != text.len() {
                edits.push(Edit::new(range.start + length..range.end, ""));
            }
        }
        self.edit(edits);
    }

    pub fn add_final_line_break(&mut self) {
        let end = self.buffer().len();
        if end != 0 && self.buffer().char_before(end) != Some('\n') {
            let selections = self.selections.clone();
            let primary = self.primary;
            self.edit(vec![Edit::new(end..end, "\n")]);
            self.set_selections(selections, primary);
        }
    }

    /// The selection, or the word at the cursor.
    fn change_case(&mut self, change: impl Fn(&str) -> String) {
        self.replace(Kind::Other, |editor, selection| {
            let range = if selection.is_empty() {
                words::word_at(editor.buffer(), selection.head)
            } else {
                selection.range()
            };
            let text = change(&editor.buffer().slice(range.clone()));
            let select = if selection.is_empty() {
                let at = text.floor_char_boundary(selection.head - range.start);
                (at, at)
            } else {
                (0, text.len())
            };
            Replacement {
                range,
                text,
                select: Some(select),
            }
        });
    }

    fn convert_indentation(&mut self, to_tabs: bool) {
        self.options.indent_with_tabs = to_tabs;
        let buffer = self.buffer();
        let mut edits = Vec::new();
        for line in 0..buffer.line_count() {
            let leading = self.leading(line, buffer.line_end(line));
            let new = self.indent_text(self.columns(&leading));
            if new != leading {
                let start = buffer.line_start(line);
                edits.push(Edit::new(start..start + leading.len(), new));
            }
        }
        self.edit(edits);
    }

    fn occurrences(&self) -> Option<Searcher> {
        let selection = self.primary();
        // A word that was taken from the cursor should not be found within others.
        let word = words::word_at(self.buffer(), selection.head);
        let query = Query {
            text: self.selected_text(),
            match_case: true,
            whole_words: selection.range() == word,
            syntax: Syntax::Plain,
        };
        (!query.text.is_empty()).then(|| Searcher::new(&query).ok())?
    }

    /// First the word at the cursor, then one more of its kind each time.
    fn add_next_occurrence(&mut self) {
        if self.primary().is_empty() {
            let word = words::word_at(self.buffer(), self.primary().head);
            let mut selections = self.selections.clone();
            selections[self.primary] = Selection::new(word.start, word.end);
            self.set_selections(selections, self.primary);
            return;
        }
        let Some(searcher) = self.occurrences() else {
            return;
        };
        let is_new =
            |range: &std::ops::Range<usize>| !self.selections.iter().any(|s| s.range() == *range);
        let from = self.primary().range().end;
        let next = |from| searcher.next(self.buffer(), from).ok().flatten();
        let found = next(from).filter(is_new).or_else(|| {
            let mut from = 0;
            loop {
                let range = next(from)?;
                if is_new(&range) {
                    return Some(range);
                }
                from = range.end;
            }
        });
        if let Some(range) = found {
            let mut selections = self.selections.clone();
            selections.push(Selection::new(range.start, range.end));
            let last = selections.len() - 1;
            self.set_selections(selections, last);
        }
    }

    fn select_occurrences(&mut self) {
        if self.primary().is_empty() {
            self.add_next_occurrence();
        }
        let Some(searcher) = self.occurrences() else {
            return;
        };
        self.select_matches(&searcher);
    }

    /// Selects everything that is found.
    pub fn select_matches(&mut self, searcher: &Searcher) {
        let all = searcher.all(self.buffer(), 0..self.buffer().len(), MAX_CURSORS);
        if let Ok(matches) = all
            && !matches.ranges.is_empty()
        {
            let head = self.primary().head;
            let primary = matches.ranges.iter().position(|r| r.end == head);
            let selections = matches
                .ranges
                .iter()
                .map(|r| Selection::new(r.start, r.end));
            self.set_selections(selections.collect(), primary.unwrap_or(0));
            self.view.stay();
        }
    }

    /// Words of the text that begin with the one before the cursor. The closest come first.
    pub fn completions(&self) -> (usize, Vec<String>) {
        const NEAR: usize = 1 << 20;
        const MOST: usize = 50;
        let buffer = self.buffer();
        let head = self.primary().head;
        let start = {
            let mut start = head;
            while let Some(char) = buffer
                .char_before(start)
                .filter(|char| crate::text::regex::is_word(*char))
            {
                start -= char.len_utf8();
            }
            start
        };
        let prefix = buffer.slice(start..head).into_owned();
        if prefix.is_empty() {
            return (start, Vec::new());
        }
        let folded = prefix.to_lowercase();
        let from = buffer.floor(head.saturating_sub(NEAR));
        let to = buffer.floor((head + NEAR).min(buffer.len()));
        let text = buffer.slice(from..to);
        let mut found: Vec<(usize, &str)> = Vec::new();
        let mut at = 0;
        for word in text.split(|char| !crate::text::regex::is_word(char)) {
            // Split parts are separated by exactly one character.
            let position = from + at;
            at += word.len();
            at += text[at..].chars().next().map_or(0, char::len_utf8);
            let is_match = prefix.len() < word.len()
                && position != start
                && word.is_char_boundary(prefix.len())
                && word.to_lowercase().starts_with(&folded);
            if is_match {
                found.push((position.abs_diff(start), word));
            }
        }
        // Words with the same case first.
        found.sort_by_key(|(distance, word)| (!word.starts_with(&prefix), *distance));
        let mut seen = HashSet::new();
        let words = found
            .into_iter()
            .filter(|(_, word)| seen.insert(*word))
            .take(MOST)
            .map(|(_, word)| word.to_owned())
            .collect();
        (start, words)
    }

    /// Replaces the beginning of a word with the whole word at each cursor.
    pub fn complete(&mut self, prefix_length: usize, word: &str) {
        self.replace(Kind::Other, |_, selection| Replacement {
            range: selection.head.saturating_sub(prefix_length)..selection.head,
            text: word.to_owned(),
            select: None,
        });
    }

    /// Replaces the word at the cursor.
    pub fn replace_word(&mut self, word: &str) {
        self.replace(Kind::Other, |editor, selection| Replacement {
            range: words::word_at(editor.buffer(), selection.head),
            text: word.to_owned(),
            select: None,
        });
    }

    /// Finds out how the text is indented. Keeps the options if it is not clear.
    pub fn detect_indentation(&mut self) {
        const LINES: usize = 2000;
        let buffer = self.document.buffer();
        let mut tabs = 0usize;
        let mut widths = [0usize; 9];
        let mut last = 0;
        for line in 0..buffer.line_count().min(LINES) {
            let range = buffer.line_range(line);
            let end = buffer.floor(range.end.min(range.start + 200));
            let text = buffer.slice(range.start..end);
            if text.starts_with('\t') {
                tabs += 1;
                continue;
            }
            let spaces = text.bytes().take_while(|b| *b == b' ').count();
            if spaces == text.len() || text[spaces..].starts_with('*') {
                continue; // an empty line, or a comment of C
            }
            if last < spaces && spaces - last < widths.len() {
                widths[spaces - last] += 1;
            }
            last = spaces;
        }
        let (width, count) = [2, 4, 8, 3]
            .into_iter()
            .map(|width| (width, widths[width]))
            .max_by_key(|(_, count)| *count)
            .unwrap_or((4, 0));
        if tabs != 0 && widths.iter().sum::<usize>() < tabs {
            self.options.indent_with_tabs = true;
            self.options.indent_width = self.options.tab_width;
        } else if 2 <= count {
            self.options.indent_with_tabs = false;
            self.options.indent_width = width;
        }
    }
}

/// Numbers in the text count by their value, and the case does not matter.
fn sort_key(line: &str) -> (Vec<(String, u128)>, String) {
    let mut parts = Vec::new();
    let mut rest = line;
    while !rest.is_empty() {
        let digits = rest
            .find(|c: char| c.is_ascii_digit())
            .unwrap_or(rest.len());
        let (text, tail) = rest.split_at(digits);
        let end = tail
            .find(|c: char| !c.is_ascii_digit())
            .unwrap_or(tail.len());
        let number = tail[..end].parse().unwrap_or(0);
        parts.push((text.to_lowercase(), number));
        rest = &tail[end..];
    }
    (parts, line.to_owned())
}

fn capitalize(text: &str) -> String {
    let mut inside = false;
    let mut result = String::with_capacity(text.len());
    for char in text.chars() {
        if inside {
            result.extend(char.to_lowercase());
        } else {
            result.extend(char.to_uppercase());
        }
        inside = char.is_alphanumeric() || inside && char == '\'';
    }
    result
}

fn join_neighbours(edits: Vec<Edit>) -> Vec<Edit> {
    let mut result: Vec<Edit> = Vec::with_capacity(edits.len());
    for edit in edits {
        match result.last_mut() {
            Some(last) if edit.range.start <= last.range.end => {
                last.range.end = last.range.end.max(edit.range.end);
                last.text.push_str(&edit.text);
            }
            _ => result.push(edit),
        }
    }
    result
}

/// Such comments cannot contain each other: the first end would end the outer one, too. So marks
/// within a comment are written differently, and get their old form back with the outer comment.
fn hidden_marks<'a>(open: &'a str, close: &'a str) -> Vec<(&'a str, String)> {
    if open == "<!--" {
        return vec![
            (open, "&lt;!&ndash;".to_owned()),
            (close, "&ndash;&gt;".to_owned()),
        ];
    }
    let mut chars = close.chars();
    match chars.next() {
        // `*/` becomes `*\/`.
        Some(first) if !chars.as_str().is_empty() => {
            vec![(close, format!("{first}\\{}", chars.as_str()))]
        }
        _ => Vec::new(),
    }
}

/// Adds edits that replace the first of each pair in `text`, which begins at `start`.
fn replace_marks(edits: &mut Vec<Edit>, start: usize, text: &str, pairs: &[(&str, &str)]) {
    let mut at = 0;
    while let Some(char) = text[at..].chars().next() {
        match pairs.iter().find(|(old, _)| text[at..].starts_with(old)) {
            Some((old, new)) => {
                edits.push(Edit::new(start + at..start + at + old.len(), *new));
                at += old.len();
            }
            None => at += char.len_utf8(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::super::tests::{editor, state};
    use super::*;
    use crate::syntax::Languages;

    fn code(text: &str) -> Editor {
        let mut editor = editor(text);
        editor.set_language(Languages::load(None).by_name("Rust"));
        editor
    }

    /// Runs `action` and checks that undoing brings everything back.
    fn check(before: &str, action: Action, after: &str) {
        let mut editor = code(before);
        assert!(editor.run(action));
        assert_eq!(state(&editor), after, "{action:?}");
        if editor.document.can_undo() {
            editor.undo();
            assert_eq!(state(&editor), before, "undoing {action:?}");
        }
    }

    #[test]
    fn typing_at_several_places() {
        let mut editor = code("a|b\n⟦cd⟧\n|");
        editor.type_text("x");
        editor.type_text("y");
        assert_eq!(state(&editor), "axy|b\nxy|\nxy|");
        editor.backspace(false);
        assert_eq!(state(&editor), "ax|b\nx|\nx|");
        editor.undo();
        editor.undo();
        assert_eq!(state(&editor), "a|b\n⟦cd⟧\n|");
        editor.overwrite = true;
        editor.type_text("z");
        assert_eq!(state(&editor), "az|\nz|\nz|");
    }

    #[test]
    fn line_breaks_keep_and_change_the_indentation() {
        for (before, after) in [
            ("    a|b", "    a\n    |b"),
            ("  if {|}", "  if {\n      |\n  }"),
            ("  if {|", "  if {\n      |"),
            ("|  a", "\n|  a"),
        ] {
            let mut editor = code(before);
            editor.type_line_break();
            assert_eq!(state(&editor), after);
        }
        let mut editor = code("{\n    |");
        editor.type_text("}");
        assert_eq!(state(&editor), "{\n}|");
        // In a plain text, brackets mean nothing.
        let mut editor = super::super::tests::editor("a (|");
        editor.type_line_break();
        assert_eq!(state(&editor), "a (\n|");
    }

    #[test]
    fn pairs_are_closed_only_if_wanted() {
        let mut editor = code("|");
        editor.type_text("(");
        assert_eq!(state(&editor), "(|");
        let mut editor = code("| ⟦ab⟧");
        editor.options.auto_close = true;
        editor.type_text("(");
        assert_eq!(state(&editor), "(|) (⟦ab⟧)");
        let mut editor = code("|");
        editor.options.auto_close = true;
        for char in ["(", "\"", "x", "\"", ")"] {
            editor.type_text(char);
        }
        assert_eq!(state(&editor), "(\"x\")|");
        let mut editor = code("don|");
        editor.options.auto_close = true;
        editor.type_text("'");
        assert_eq!(state(&editor), "don'|");
        let mut editor = code("(|)");
        editor.options.auto_close = true;
        editor.backspace(false);
        assert_eq!(state(&editor), "|");
    }

    #[test]
    fn deleting() {
        let mut editor = code("ab cd| ef");
        editor.backspace(true);
        assert_eq!(state(&editor), "ab | ef");
        editor.delete(true);
        assert_eq!(state(&editor), "ab |ef");
        let mut editor = code("        |x");
        editor.backspace(false);
        assert_eq!(state(&editor), "    |x");
        let mut editor = code("ab|c|d");
        editor.backspace(true);
        assert_eq!(state(&editor), "|d");
    }

    #[test]
    fn lines() {
        use Action::*;
        check("a\nb|b\nc", DuplicateLines, "a\nbb\nb|b\nc");
        check("a⟦bc⟧d", DuplicateLines, "abc⟦bc⟧d");
        check("a\nb|b\nc", DeleteLines, "a\n|c");
        check("a\nb|b", DeleteLines, "a|");
        check("a|\nb|\nc", DeleteLines, "|c");
        check("a\nb|\nc", MoveLinesUp, "b|\na\nc");
        check("a\n⟦b\nc⟧", MoveLinesUp, "⟦b\nc⟧\na");
        check("a|\nb\nc", MoveLinesDown, "b\na|\nc");
        check("a|\nb", MoveLinesUp, "a|\nb");
        check("a\nb|", MoveLinesDown, "a\nb|");
        check("a|\n   b\nc", JoinLines, "a| b\nc");
        check("⟦a\nb\n⟧c", JoinLines, "⟦a b\n⟧c");
        check("a|\nb", SelectLine, "⟦a\n⟧b");
        check("⟦a\n⟧b\nc", SelectLine, "⟦a\nb\n⟧c");
    }

    #[test]
    fn indentation() {
        use Action::*;
        check("|a\n  b", Indent, "    |a\n  b");
        check("⟦a\n\n  b⟧", Indent, "⟦    a\n\n    b⟧");
        check("⟦    a\n  b⟧", Outdent, "⟦a\nb⟧");
        check("\ta|", TabsToSpaces, "    a|");
        check("        a|", SpacesToTabs, "\t\ta|");
        let mut editor = code("ab|");
        editor.type_tab();
        assert_eq!(state(&editor), "ab  |");
        for (text, tabs, width) in [
            ("a\n  b\n    c\nd\n  e", false, 2),
            ("a\n\tb\n\t\tc", true, 4),
            ("a\n    b\n    c\nd\n    e", false, 4),
            ("a\nb", false, 4),
        ] {
            let mut editor = code(text);
            editor.detect_indentation();
            let options = &editor.options;
            assert_eq!(
                (options.indent_with_tabs, options.indent_width),
                (tabs, width),
                "{text}"
            );
        }
    }

    #[test]
    fn comments() {
        use Action::*;
        check("  a|", ToggleComment, "  // a|");
        check("  // a|", ToggleComment, "  a|");
        check("⟦  a\n\n    b⟧", ToggleComment, "⟦  // a\n\n  //   b⟧");
        check("//a|", ToggleComment, "a|");
        check("  |", ToggleComment, "  // |");
        check("⟦a\n\nb⟧", ToggleComment, "⟦// a\n\n// b⟧");
        // White space of several bytes.
        check("⟦ a\n\u{3000}b⟧", ToggleComment, "⟦//  a\n// \u{3000}b⟧");
        check("⟦ a\n\u{a0}b⟧", ToggleComment, "⟦//  a\n// \u{a0}b⟧");
        // Documentation is not commented out.
        check("/// a|", ToggleComment, "// /// a|");
        check("// /// a|", ToggleComment, "/// a|");
        check("//! a|", ToggleComment, "// //! a|");
    }

    #[test]
    fn comments_of_other_languages() {
        let languages = Languages::load(None);
        for (language, before, after) in [
            ("HTML", "  <a>|", "  <!-- <a> -->|"),
            ("HTML", "⟦<p>\n</p>⟧", "⟦<!-- <p>\n</p> -->⟧"),
            (
                "HTML",
                "<!-- a --> b <!-- c -->|",
                "<!-- &lt;!&ndash; a &ndash;&gt; b &lt;!&ndash; c &ndash;&gt; -->|",
            ),
            (
                "XML",
                "<p><!-- a --></p>|",
                "<!-- <p>&lt;!&ndash; a &ndash;&gt;</p> -->|",
            ),
            ("Markdown", "a|", "<!-- a -->|"),
            ("CSS", "a: b;|", "/* a: b; */|"),
            ("CSS", "/* a */ b: c;|", "/* /* a *\\/ b: c; */|"),
            ("SCSS", "a: b;|", "// a: b;|"),
            ("Batch", "  echo a|", "  rem echo a|"),
            ("Batch", "remark|", "rem remark|"),
            ("PHP", "#[A]|", "// #[A]|"),
            ("Assembly", "#include|", "; #include|"),
        ] {
            let mut editor = editor(before);
            editor.set_language(languages.by_name(language));
            editor.run(Action::ToggleComment);
            assert_eq!(state(&editor), after, "{language}");
            editor.run(Action::ToggleComment);
            assert_eq!(state(&editor), before, "{language}, back");
        }
        // What was commented out in other ways.
        for before in [":: a|", "::a|", "REM a|", "rem a|"] {
            let mut editor = editor(before);
            editor.set_language(languages.by_name("Batch"));
            editor.run(Action::ToggleComment);
            assert_eq!(state(&editor), "a|", "{before}");
        }
    }

    #[test]
    fn sorting_and_cleaning() {
        use Action::*;
        let after = |text: &str, action| {
            let mut editor = code(text);
            editor.run(action);
            editor.buffer().to_string()
        };
        assert_eq!(after("b10\nB9\na\n|", SortLines), "a\nB9\nb10\n");
        assert_eq!(after("a\nc\n⟦b\na⟧", SortLines), "a\nc\na\nb");
        assert_eq!(after("a\nb|", SortLinesDescending), "b\na");
        assert_eq!(after("a\nb\na\n|", RemoveDuplicateLines), "a\nb\n");
        assert_eq!(after("a\n\n \nb|", RemoveEmptyLines), "a\nb");
        assert_eq!(after("a \nb\t \n|", TrimTrailing), "a\nb\n");
    }

    #[test]
    fn upper_and_lower_case() {
        use Action::*;
        check("ein stra|ße", Uppercase, "ein STRA|SSE");
        check("⟦ÄB⟧c", Lowercase, "⟦äb⟧c");
        check("⟦hello wORLD, don't⟧", Capitalize, "⟦Hello World, Don't⟧");
    }

    #[test]
    fn occurrences() {
        let mut editor = code("ab| abc ab x ab");
        editor.run(Action::AddNextOccurrence);
        assert_eq!(state(&editor), "⟦ab⟧ abc ab x ab");
        editor.run(Action::AddNextOccurrence);
        assert_eq!(state(&editor), "⟦ab⟧ abc ⟦ab⟧ x ab");
        editor.run(Action::AddNextOccurrence);
        editor.run(Action::AddNextOccurrence);
        assert_eq!(state(&editor), "⟦ab⟧ abc ⟦ab⟧ x ⟦ab⟧");
        let mut editor = code("ab⟦c⟧ c");
        editor.run(Action::SelectOccurrences);
        assert_eq!(
            state(&editor),
            "ab⟦c⟧ ⟦c⟧",
            "a part of a word is found anywhere"
        );
    }

    #[test]
    fn copying_and_pasting() {
        let mut editor = code("ab|\nc");
        assert_eq!(editor.copy(), "ab\n");
        editor.paste("ab\n", true);
        assert_eq!(state(&editor), "ab\nab|\nc");
        let mut editor = code("⟦a⟧ ⟦b⟧");
        assert_eq!(editor.cut(), "a\nb");
        assert_eq!(state(&editor), "| |");
        editor.paste("1\r\n2", false);
        assert_eq!(state(&editor), "1| 2|", "one line for each cursor");
        editor.paste("x\ny\nz", false);
        assert_eq!(state(&editor), "1x\ny\nz| 2x\ny\nz|");
    }

    #[test]
    fn words_are_completed() {
        let mut editor = code("Value value vain other va|");
        let (start, words) = editor.completions();
        assert_eq!(
            (start, words.as_slice()),
            (23, &["vain".to_owned(), "value".into(), "Value".into()][..])
        );
        editor.complete(2, "value");
        assert_eq!(state(&editor), "Value value vain other value|");
    }

    #[test]
    fn a_read_only_text_stays_as_it_is() {
        let mut editor = code("⟦a\nb⟧");
        editor.read_only = true;
        for action in Action::ALL {
            editor.run(*action);
        }
        editor.type_text("x");
        editor.type_line_break();
        editor.paste("x", true);
        assert_eq!(editor.buffer().to_string(), "a\nb");
    }

    #[test]
    fn folding_moves_the_cursor_out() {
        let mut editor = code("a {\n    b|\n}\nc");
        editor.run(Action::ToggleFold);
        assert_eq!(state(&editor), "a {|\n    b\n}\nc");
        assert!(editor.folds.is_folded(0));
        editor.select(6, 6);
        assert!(!editor.folds.is_folded(0), "the cursor must not be hidden");
    }
}
