//! The bar for finding and replacing.

use std::ops::Range;

use egui::{Align2, Id, Key, Rect, Sense, Stroke, Ui, UiBuilder, pos2, vec2};

use super::{App, Job, files};
use crate::{
    actions::Action,
    editor::Found,
    i18n::{fill, text},
    text::{
        regex,
        search::{Matches, Query, Searcher, Syntax},
    },
    ui::{
        icons::Icon,
        widgets::{self, small},
    },
};

const ROW: f32 = 40.0;
const MOST: usize = 100_000;
/// Larger texts are searched on another thread.
const LARGE: usize = 4 << 20;

/// What the matches were found for.
#[derive(Clone, Debug, PartialEq)]
struct Key_ {
    query: Query,
    scope: Option<Range<usize>>,
    tab: u64,
    version: u64,
}

#[derive(Default)]
pub struct FindBar {
    open: bool,
    replacing: bool,
    query: Query,
    replacement: String,
    /// Search only here.
    scope: Option<Range<usize>>,
    /// Where typing starts to search.
    origin: usize,
    focus: Option<&'static str>,
    key: Option<Key_>,
    /// Counts the searches on other threads.
    number: u64,
    waiting: bool,
    matches: Vec<Range<usize>>,
    more: bool,
    error: Option<&'static str>,
}

impl FindBar {
    pub fn height(&self) -> f32 {
        match (self.open, self.replacing) {
            (false, _) => 0.0,
            (true, false) => ROW + 4.0,
            (true, true) => 2.0 * ROW,
        }
    }

    pub fn is_open(&self) -> bool {
        self.open
    }

    #[cfg(test)]
    pub fn syntax(&self) -> Syntax {
        self.query.syntax
    }

    pub fn close(&mut self) {
        self.open = false;
        self.scope = None;
        self.matches.clear();
        self.key = None;
    }

    /// The matches to highlight.
    pub fn shown(&self) -> &[Range<usize>] {
        if self.open && !self.waiting {
            &self.matches
        } else {
            &[]
        }
    }

    pub fn take_matches(&mut self, number: u64, matches: Option<Matches>) {
        if number == self.number {
            self.waiting = false;
            self.set_matches(matches);
        }
    }

    fn set_matches(&mut self, matches: Option<Matches>) {
        match matches {
            Some(matches) => {
                self.matches = matches.ranges;
                self.more = matches.more;
            }
            None => {
                self.matches.clear();
                self.error = Some(text().too_complex);
            }
        }
    }
}

fn explain(error: regex::Error) -> &'static str {
    use regex::Error;
    let texts = text();
    match error {
        Error::UnclosedGroup => texts.unclosed_group,
        Error::UnopenedGroup => texts.unopened_group,
        Error::UnclosedClass => texts.unclosed_class,
        Error::NothingToRepeat => texts.nothing_to_repeat,
        Error::BadRepetition => texts.bad_repetition,
        Error::BadEscape => texts.bad_escape,
        Error::BadRange => texts.bad_range,
        Error::UnknownGroup => texts.unknown_group,
        Error::TooLarge => texts.pattern_too_large,
    }
}

impl App {
    pub(super) fn open_find(&mut self, replacing: bool) {
        let editor = &self.tabs[self.active].editor;
        let selection = editor.primary().range();
        let selected = (selection.len() < 1000).then(|| editor.selected_text());
        let origin = selection.start;
        let find = &mut self.find;
        match selected.filter(|text| !text.is_empty()) {
            Some(text) if !text.contains('\n') => {
                // The selection is meant as it is.
                find.query.text = find.query.syntax.escape(&text);
            }
            // Several lines are probably the place to search in.
            _ if !selection.is_empty() && replacing => find.scope = Some(selection),
            _ => {}
        }
        find.origin = origin;
        find.open = true;
        find.replacing = replacing && !editor.read_only;
        find.focus = Some("find");
        self.focus_editor = false;
        self.context.request_repaint();
    }

    fn searcher(&mut self) -> Option<Searcher> {
        self.find.error = None;
        if self.find.query.text.is_empty() {
            return None;
        }
        match Searcher::new(&self.find.query) {
            Ok(searcher) => Some(searcher),
            Err(error) => {
                self.find.error = Some(explain(error));
                None
            }
        }
    }

    pub(super) fn find_next(&mut self, backwards: bool) {
        if self.find.query.text.is_empty() {
            self.open_find(false);
            return;
        }
        let Some(searcher) = self.searcher() else {
            self.open_find(false);
            return;
        };
        let has_focus = self.find.open && !self.focus_editor;
        if self.find.scope.is_some() {
            self.find_in_scope(backwards);
        } else {
            let found = self.tab_mut().editor.find(&searcher, backwards);
            self.report(found);
        }
        if self.find.open {
            self.focus_editor = !has_focus;
        }
    }

    /// The matches are known, because the scope is part of the search for them.
    fn find_in_scope(&mut self, backwards: bool) {
        self.search();
        let editor = &mut self.tabs[self.active].editor;
        let selection = editor.primary().range();
        let matches = &self.find.matches;
        let (next, first) = if backwards {
            let before = matches.partition_point(|m| m.end <= selection.start);
            (matches[..before].last(), matches.last())
        } else {
            let index = matches.partition_point(|m| m.start < selection.end);
            (matches.get(index), matches.first())
        };
        let found = match next.or(first) {
            Some(range) => {
                editor.select(range.start, range.end);
                editor.view.center_cursor_if_hidden();
                if next.is_some() {
                    Found::Yes
                } else {
                    Found::Wrapped
                }
            }
            None => Found::No,
        };
        self.report(found);
    }

    fn report(&mut self, found: Found) {
        match found {
            Found::Yes => self.message = None,
            Found::Wrapped => self.show_message(text().search_wrapped),
            Found::No => self.show_message(text().no_results),
            Found::TooComplex => self.find.error = Some(text().too_complex),
        }
    }

    /// Finds all matches if something has changed.
    fn search(&mut self) {
        let tab = &self.tabs[self.active];
        let key = Key_ {
            query: self.find.query.clone(),
            scope: self.find.scope.clone(),
            tab: tab.id,
            version: tab.editor.document.version(),
        };
        if self.find.key.as_ref() == Some(&key) {
            return;
        }
        if self.find.key.as_ref().is_some_and(|old| old.tab != key.tab) {
            self.find.scope = None;
        }
        self.find.key = Some(key);
        self.find.matches.clear();
        self.find.more = false;
        self.find.number += 1;
        self.find.waiting = false;
        let Some(searcher) = self.searcher() else {
            return;
        };
        let buffer = self.tab().editor.buffer().clone();
        let range = self.find.scope.clone().unwrap_or(0..buffer.len());
        let range = range.start.min(buffer.len())..range.end.min(buffer.len());
        if buffer.len() < LARGE {
            let matches = searcher.all(&buffer, range, MOST).ok();
            self.find.set_matches(matches);
        } else {
            self.find.waiting = true;
            let number = self.find.number;
            files::spawn(&self.jobs, &self.context, move |send| {
                send(Job::Matches(
                    number,
                    searcher.all(&buffer, range, MOST).ok(),
                ));
            });
        }
    }

    fn replace_one(&mut self) {
        if let Some(searcher) = self.searcher() {
            let replacement = self.find.replacement.clone();
            let before = self.tab().editor.buffer().len();
            let found = self.tab_mut().editor.replace_next(&searcher, &replacement);
            let after = self.tab().editor.buffer().len();
            self.adjust_scope(before, after);
            self.report(found);
        }
    }

    fn replace_everything(&mut self) {
        let Some(searcher) = self.searcher() else {
            return;
        };
        let replacement = self.find.replacement.clone();
        let scope = self.find.scope.clone();
        let editor = &mut self.tabs[self.active].editor;
        let before = editor.buffer().len();
        let count = editor.replace_all(&searcher, &replacement, scope);
        let after = editor.buffer().len();
        self.adjust_scope(before, after);
        match count {
            Some(count) => self.show_message(&fill(text().replaced, &[&count])),
            None => self.find.error = Some(text().too_complex),
        }
    }

    fn adjust_scope(&mut self, before: usize, after: usize) {
        if let Some(scope) = &mut self.find.scope {
            scope.end = (scope.end + after).saturating_sub(before).max(scope.start);
        }
    }

    pub(super) fn find_bar(&mut self, ui: &mut Ui, rect: Rect) {
        let id = Id::unique("find bar");
        ui.interact(rect, id, Sense::click());
        let mut ui = ui.new_child(UiBuilder::new().id_salt(id).max_rect(rect));
        let ui = &mut ui;
        self.search();

        const BUTTON: f32 = 30.0;
        // Previous, next, five switches and closing. All fit into the smallest window.
        let buttons = 8.0 * (BUTTON + 2.0) + 24.0;
        let width = (rect.width() - buttons - 20.0).clamp(100.0, 440.0);
        let mut x = rect.min.x + 10.0;
        let y = rect.min.y + 6.0;
        let field = Rect::from_min_size(pos2(x, y), vec2(width, BUTTON));
        let find_id = id.with("find");
        let replace_id = id.with("replace");
        if let Some(focus) = self.find.focus.take() {
            let target = if focus == "find" { find_id } else { replace_id };
            ui.memory_mut(|memory| memory.request_focus(target));
            select_all(ui, target, self.find.query.text.chars().count());
        }
        let old = self.find.query.clone();
        let response = widgets::at(ui, field, "find", |ui| {
            let hint = text().find;
            let query = &mut self.find.query.text;
            widgets::text_field(ui, &self.theme, find_id, query, hint, width)
        });
        let has_focus = response.has_focus() || response.lost_focus();
        x += width + 8.0;

        // The number of matches, within the field.
        let status = self.find_status();
        if let Some(status) = &status {
            let color = if self.find.error.is_some() || self.find.matches.is_empty() {
                self.theme.error
            } else {
                self.theme.text_secondary
            };
            if self.find.error.is_none() {
                let place = pos2(field.max.x - 10.0, field.center().y);
                let galley = ui.painter().layout_no_wrap(status.clone(), small(), color);
                let back = Rect::from_min_max(
                    pos2(place.x - galley.size().x - 6.0, field.min.y + 3.0),
                    pos2(field.max.x - 3.0, field.max.y - 3.0),
                );
                ui.painter().rect_filled(back, 2.0, self.theme.chrome);
                let color = galley.job.sections[0].format.color;
                ui.painter()
                    .text(place, Align2::RIGHT_CENTER, status, small(), color);
            }
        }

        let texts = text();
        let mut button = |ui: &mut Ui, app: &Self, icon, on, enabled, tip: String| {
            let place = Rect::from_min_size(pos2(x, y), vec2(BUTTON, BUTTON));
            x += BUTTON + 2.0;
            let response = ui.interact(place, id.with(icon as u8), Sense::click());
            widgets::paint_icon_button(ui, &app.theme, place, &response, icon, on, enabled);
            let clicked = response.clicked() && enabled;
            response.on_hover_text(tip);
            clicked
        };
        let tip = |app: &Self, name: &str, action| {
            let keys = app.settings.shortcuts.of(action).first();
            match keys {
                Some(keys) => format!("{name} ({})", crate::i18n::shortcut(*keys)),
                None => name.to_owned(),
            }
        };
        let can_find = !self.find.query.text.is_empty();
        let previous_tip = tip(self, texts.previous, Action::FindPrevious);
        let next_tip = tip(self, texts.next, Action::FindNext);
        let mut step = None;
        if button(ui, self, Icon::ArrowUp, false, can_find, previous_tip) {
            step = Some(true);
        }
        if button(ui, self, Icon::ArrowDown, false, can_find, next_tip) {
            step = Some(false);
        }
        let query = self.find.query.clone();
        if button(
            ui,
            self,
            Icon::MatchCase,
            query.match_case,
            true,
            texts.match_case.into(),
        ) {
            self.find.query.match_case ^= true;
        }
        if button(
            ui,
            self,
            Icon::WholeWord,
            query.whole_words,
            true,
            texts.whole_words.into(),
        ) {
            self.find.query.whole_words ^= true;
        }
        for (icon, syntax, tip) in [
            (Icon::Wildcards, Syntax::Wildcards, texts.wildcards),
            (Icon::Regex, Syntax::Regex, texts.regex),
        ] {
            let on = query.syntax == syntax;
            if button(ui, self, icon, on, true, tip.into()) {
                self.find.query.syntax = if on { Syntax::Plain } else { syntax };
            }
        }
        let selection = self.tab().editor.primary().range();
        let has_scope = self.find.scope.is_some();
        let can_scope = has_scope || !selection.is_empty();
        if button(
            ui,
            self,
            Icon::Selection,
            has_scope,
            can_scope,
            texts.in_selection.into(),
        ) {
            self.find.scope = (!has_scope).then_some(selection);
        }
        let mut close = button(ui, self, Icon::Close, false, true, texts.close.into());

        if let Some(error) = self.find.error {
            let clip = Rect::from_min_max(pos2(x + 8.0, rect.min.y), rect.max);
            let pos = pos2(x + 8.0, field.center().y);
            ui.painter().with_clip_rect(clip).text(
                pos,
                Align2::LEFT_CENTER,
                error,
                small(),
                self.theme.error,
            );
        }

        // Replacing.
        let mut replace_focus = false;
        if self.find.replacing {
            let y = y + BUTTON + 6.0;
            let field = Rect::from_min_size(pos2(rect.min.x + 10.0, y), vec2(width, BUTTON));
            let response = widgets::at(ui, field, "replace", |ui| {
                let text = &mut self.find.replacement;
                let hint = texts.replace_with;
                widgets::text_field(ui, &self.theme, replace_id, text, hint, width)
            });
            replace_focus = response.has_focus() || response.lost_focus();
            let rest = Rect::from_min_max(pos2(field.max.x + 8.0, y), rect.max);
            widgets::at(ui, rest, "buttons", |ui| {
                ui.horizontal(|ui| {
                    let enabled = can_find && self.find.error.is_none();
                    let mut button =
                        |label| widgets::button_with(ui, &self.theme, label, false, enabled, 0.0);
                    let one = button(texts.replace).clicked();
                    let all = button(texts.replace_all).clicked();
                    let select = button(texts.select_all_found).clicked();
                    if one {
                        self.replace_one();
                    } else if all {
                        self.replace_everything();
                    } else if select && let Some(searcher) = self.searcher() {
                        self.tab_mut().editor.select_matches(&searcher);
                        self.focus_editor = true;
                    }
                });
            });
        }

        if self.find.query != old {
            // Goes to the first match behind the place where the search began.
            let origin = self.find.origin;
            let editor = &mut self.tabs[self.active].editor;
            editor.select(origin, origin);
            if self.find.scope.is_some() {
                self.find_in_scope(false);
            } else if let Some(searcher) = self.searcher() {
                let found = self.tab_mut().editor.find(&searcher, false);
                if matches!(found, Found::TooComplex) {
                    self.report(found);
                }
            }
            ui.ctx().request_repaint();
        } else if step.is_some() {
            self.find.origin = self.tab().editor.primary().range().start;
        }
        if has_focus || replace_focus {
            let (enter, shift, escape) = ui.input(|input| {
                (
                    input.key_pressed(Key::Enter),
                    input.modifiers.shift,
                    input.key_pressed(Key::Escape),
                )
            });
            close |= escape;
            if enter {
                if replace_focus {
                    self.replace_one();
                    self.find.focus_later("replace");
                } else {
                    step = Some(shift);
                    self.find.focus_later("find");
                }
            }
        }
        if let Some(backwards) = step
            && self.searcher().is_some()
        {
            self.find_next(backwards);
            self.focus_editor = false;
            self.find.origin = self.tab().editor.primary().range().start;
        }
        if close {
            self.find.close();
            self.focus_editor = true;
            ui.memory_mut(|memory| {
                memory.surrender_focus(find_id);
                memory.surrender_focus(replace_id);
            });
            ui.ctx().request_repaint();
        }
        let line = Stroke::new(1.0, self.theme.divider);
        ui.painter().hline(rect.x_range(), rect.max.y - 0.5, line);
    }

    fn find_status(&self) -> Option<String> {
        let find = &self.find;
        if find.query.text.is_empty() || find.waiting || find.error.is_some() {
            return None;
        }
        if find.matches.is_empty() {
            return Some(text().no_results.to_owned());
        }
        let mut count = find.matches.len().to_string();
        if find.more {
            count.push('+');
        }
        let selection = self.tab().editor.primary().range();
        let index = find.matches.partition_point(|m| m.start < selection.start);
        Some(if find.matches.get(index) == Some(&selection) {
            fill(text().of_results, &[&(index + 1), &count])
        } else {
            fill(text().results, &[&count])
        })
    }
}

impl FindBar {
    /// Enter takes the focus away from a text field, but here it should stay.
    fn focus_later(&mut self, field: &'static str) {
        self.focus = Some(field);
    }
}

fn select_all(ui: &Ui, id: Id, length: usize) {
    let mut state = egui::TextEdit::load_state(ui.ctx(), id).unwrap_or_default();
    let range = egui::text::CCursorRange::two(
        egui::text::CCursor::new(0),
        egui::text::CCursor::new(length),
    );
    state.cursor.set_char_range(Some(range));
    state.store(ui.ctx(), id);
}
