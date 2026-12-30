//! Draws the text and handles the mouse and the keyboard.
//!
//! The scroll position is a line and a row within it, not a distance from the start. So nothing
//! needs to know the height of all lines, and a file with millions of them opens at once.

use std::{collections::HashMap, ops::Range, rc::Rc, sync::Arc, time::Duration};

use egui::{
    Color32, CursorIcon, Event, FontId, Galley, Id, Key, Modifiers, Painter, PointerButton, Pos2,
    Rect, Sense, Stroke, StrokeKind, Ui, Vec2, epaint::TextShape, pos2, text::CCursor, vec2,
};

use super::{
    Editor, folding,
    layout::{Row, Shown, break_line, columns},
    minimap::{self, Minimap},
    words,
};
use crate::{
    syntax::{Span, Style},
    text::document::Selection,
    ui::{
        scroll::{SCROLL_BAR, ScrollBar, ScrollColors},
        theme::{
            PREVIEW_HEIGHT, PREVIEW_ROWS, PREVIEW_SCALE, PREVIEW_WIDTH, RADIUS, THIN_FONT_BOOST,
        },
        widgets,
    },
};

/// Colors and choices for showing a text.
#[derive(Clone, Debug)]
pub struct Look {
    pub font: FontId,
    /// The strokes of the font are so thin that they need to be drawn stronger.
    pub is_thin: bool,
    pub line_spacing: f32,
    pub wrap: bool,
    pub line_numbers: bool,
    pub whitespace: bool,
    pub indent_guides: bool,
    pub highlight_line: bool,
    pub highlight_occurrences: bool,
    pub fold_marks: bool,
    pub change_marks: bool,
    /// The scroll bar is a small picture of the text.
    pub minimap: bool,
    pub scroll_past_end: bool,
    pub smooth_scrolling: bool,
    /// A line at this column.
    pub ruler: Option<usize>,
    pub caret_width: f32,
    pub caret_blink: Option<Duration>,

    pub text: Color32,
    pub background: Color32,
    pub gutter_text: Color32,
    pub gutter_current: Color32,
    pub current_line: Color32,
    pub selection: Color32,
    pub selection_inactive: Color32,
    /// Replaces all other colors within a selection.
    pub selected_text: Option<Color32>,
    pub caret: Color32,
    pub found: Color32,
    pub occurrence: Color32,
    pub bracket: Color32,
    pub faint: Color32,
    pub changed: Color32,
    pub saved: Color32,
    pub accent: Color32,
    pub on_accent: Color32,
    pub misspelled: Color32,
    pub scroll: ScrollColors,
    /// Of what lies above the text.
    pub shadow: egui::Shadow,
    pub styles: HashMap<Style, Color32>,
}

/// Finds misspelled words in a line.
pub type Spelling<'a> = &'a mut dyn FnMut(&str) -> Vec<Range<usize>>;

/// What the program adds to a text.
#[derive(Default)]
pub struct Extras<'a> {
    /// Matches of the search, in order.
    pub found: &'a [Range<usize>],
    pub spelling: Option<Spelling<'a>>,
}

#[derive(Default)]
pub struct Output {
    pub id: Option<Id>,
    pub context_menu: Option<Pos2>,
    pub open_url: Option<String>,
    /// Ctrl and the wheel: larger or smaller.
    pub zoom: f32,
    /// Where the cursor is, if it is visible.
    pub caret: Option<Rect>,
}

/// The first row at the top of the window, and how much of it is hidden.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
struct Top {
    line: usize,
    row: usize,
    offset: f32,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum Reveal {
    #[default]
    No,
    Cursor,
    Center,
    CenterIfHidden,
}

#[derive(Clone, Debug)]
enum Drag {
    Characters(usize),
    Words(Range<usize>),
    Lines(Range<usize>),
    /// A rectangle that starts in this line and at this x.
    Block(usize, f32),
    /// The selected text goes somewhere else, once the mouse has moved.
    Text {
        from: Pos2,
        target: Option<usize>,
    },
}

/// What rows depend on, apart from the text.
#[derive(Clone, Debug, Default, PartialEq)]
struct RowKey {
    version: u64,
    width: Option<f32>,
    column: f32,
    tab_width: usize,
}

#[derive(Default)]
pub struct View {
    top: Top,
    scroll_x: f32,
    /// The rest of a smooth movement.
    rest: f32,
    reveal: Reveal,
    /// The horizontal position that moving up and down aims for.
    goals: Vec<f32>,
    keep_goals: bool,
    drag: Option<Drag>,
    clicks: usize,
    last_click: Option<(f64, Pos2)>,
    /// When the cursor was moved. It does not blink right after that.
    active: f64,
    composition: String,
    rows: HashMap<usize, Rc<[Row]>>,
    row_key: RowKey,
    widths: HashMap<char, f32>,
    /// The width of the widest line, and what it was measured for.
    widest: f32,
    widest_key: RowKey,
    page: usize,
    minimap: Minimap,
}

impl View {
    pub fn on_cursor_moved(&mut self) {
        if !self.keep_goals {
            self.goals.clear();
        }
        self.reveal = Reveal::Cursor;
        self.active = f64::NEG_INFINITY;
    }

    pub fn on_edit(&mut self) {
        self.rows.clear();
    }

    pub fn center_cursor(&mut self) {
        self.reveal = Reveal::Center;
    }

    pub fn center_cursor_if_hidden(&mut self) {
        self.reveal = Reveal::CenterIfHidden;
    }

    /// Does not follow the cursor this time.
    pub fn stay(&mut self) {
        self.reveal = Reveal::No;
    }

    #[cfg(test)]
    pub fn minimap_is_ready(&self) -> bool {
        self.minimap.is_ready()
    }

    /// The first visible line, for restoring the session.
    pub fn top_line(&self) -> usize {
        self.top.line
    }

    pub fn set_top_line(&mut self, line: usize) {
        self.top = Top {
            line,
            ..Top::default()
        };
        self.reveal = Reveal::No;
    }
}

/// Sizes that stay the same during a frame, in points.
#[derive(Clone, Copy)]
struct Sizes {
    row: f32,
    /// Above the letters, so that they are in the middle of the row.
    above: f32,
    column: f32,
    /// Where the text goes, without the gutter.
    text: Rect,
}

/// A row on the screen.
struct Line {
    line: usize,
    index: usize,
    row: Row,
    line_start: usize,
    y: f32,
    shown: Shown,
    galley: Arc<Galley>,
    indent: f32,
    /// The line break belongs to this row.
    is_last: bool,
}

impl Line {
    fn range(&self) -> Range<usize> {
        self.line_start + self.row.start..self.line_start + self.row.end
    }

    /// The distance from the left edge of the text.
    fn x(&self, position: usize) -> f32 {
        let inside = position.clamp(self.range().start, self.range().end) - self.range().start;
        let cursor = CCursor::new(self.shown.to_shown(inside));
        self.indent + self.galley.pos_from_cursor(cursor).min.x
    }

    fn position(&self, x: f32) -> usize {
        let cursor = self.galley.cursor_from_pos(vec2(x - self.indent, 0.0));
        let end = self.row.end - self.row.start;
        let mut inside = self.shown.to_text(cursor.index.0).min(end);
        // The end of a broken row is the start of the next one, so stay before the last space.
        if !self.is_last && inside == end && self.row.start < self.row.end {
            inside = self
                .shown
                .to_text(self.shown.to_shown(end).saturating_sub(1));
        }
        self.range().start + inside
    }
}

impl Editor {
    fn rows(&mut self, painter: &Painter, look: &Look, line: usize) -> Rc<[Row]> {
        if let Some(rows) = self.view.rows.get(&line) {
            return Rc::clone(rows);
        }
        let range = self.document.buffer().line_range(line);
        let text = self.document.buffer().slice(range);
        let key = &self.view.row_key;
        let widths = &mut self.view.widths;
        let rows: Rc<[Row]> = painter
            .fonts_mut(|fonts| {
                break_line(&text, key.tab_width, key.width, key.column, |char| {
                    *widths
                        .entry(char)
                        .or_insert_with(|| fonts.glyph_width(&look.font, char))
                })
            })
            .into();
        if 4000 < self.view.rows.len() {
            self.view.rows.clear();
        }
        self.view.rows.insert(line, Rc::clone(&rows));
        rows
    }

    fn row_below(
        &mut self,
        painter: &Painter,
        look: &Look,
        at: (usize, usize),
    ) -> Option<(usize, usize)> {
        let (line, row) = at;
        if row + 1 < self.rows(painter, look, line).len() {
            return Some((line, row + 1));
        }
        let next = self.folds.next(line);
        (next < self.buffer().line_count()).then_some((next, 0))
    }

    fn row_above(
        &mut self,
        painter: &Painter,
        look: &Look,
        at: (usize, usize),
    ) -> Option<(usize, usize)> {
        let (line, row) = at;
        if row != 0 {
            return Some((line, row - 1));
        }
        let before = self.folds.previous(line)?;
        Some((before, self.rows(painter, look, before).len() - 1))
    }

    /// The line and the row of a position.
    fn locate(&mut self, painter: &Painter, look: &Look, position: usize) -> (usize, usize) {
        let line = self.buffer().line_at(position);
        let inside = position - self.buffer().line_start(line);
        let rows = self.rows(painter, look, line);
        let row = rows.partition_point(|row| row.start <= inside);
        (line, row.saturating_sub(1))
    }

    fn make_line(&mut self, painter: &Painter, look: &Look, at: (usize, usize), y: f32) -> Line {
        let (line, index) = at;
        let rows = self.rows(painter, look, line);
        let row = rows[index.min(rows.len() - 1)];
        let buffer = self.document.buffer();
        let line_start = buffer.line_start(line);
        let text = buffer.slice(line_start + row.start..line_start + row.end);
        let shown = Shown::new(&text, &row, self.options.tab_width);
        let spans = self.highlighter.line(buffer, line);
        let galley = layout(painter, look, &shown, &row, &spans);
        Line {
            line,
            index,
            row,
            line_start,
            y,
            indent: shown.indent as f32 * self.view.row_key.column,
            shown,
            galley,
            is_last: index + 1 == rows.len(),
        }
    }

    /// Moves the text. Positive goes down.
    fn scroll(&mut self, painter: &Painter, look: &Look, sizes: Sizes, distance: f32) {
        let mut top = self.view.top;
        top.offset += distance;
        while top.offset < 0.0 {
            match self.row_above(painter, look, (top.line, top.row)) {
                Some((line, row)) => {
                    (top.line, top.row) = (line, row);
                    top.offset += sizes.row;
                }
                None => top.offset = 0.0,
            }
        }
        while sizes.row <= top.offset {
            match self.row_below(painter, look, (top.line, top.row)) {
                Some((line, row)) => {
                    (top.line, top.row) = (line, row);
                    top.offset -= sizes.row;
                }
                None => top.offset = 0.0,
            }
        }
        self.view.top = top;
    }

    /// The top at the end of the text.
    fn last_top(&mut self, painter: &Painter, look: &Look, sizes: Sizes) -> Top {
        let last = self.folds.visible(self.buffer().line_count() - 1);
        let mut at = (last, self.rows(painter, look, last).len() - 1);
        if look.scroll_past_end {
            return Top {
                line: at.0,
                row: at.1,
                offset: 0.0,
            };
        }
        let mut room = sizes.text.height() - sizes.row;
        while 0.0 < room {
            match self.row_above(painter, look, at) {
                Some(above) => at = above,
                None => return Top::default(),
            }
            room -= sizes.row;
        }
        Top {
            line: at.0,
            row: at.1,
            offset: -room,
        }
    }

    /// The scroll position in visible lines.
    fn progress(&mut self, painter: &Painter, look: &Look, sizes: Sizes, top: Top) -> f32 {
        let rows = self.rows(painter, look, top.line).len() as f32;
        let part = (top.row as f32 + top.offset / sizes.row) / rows;
        self.folds.visible_index(top.line) as f32 + part
    }

    fn set_progress(&mut self, painter: &Painter, look: &Look, sizes: Sizes, progress: f32) {
        let last = self.buffer().line_count() - 1;
        let index = progress.max(0.0) as usize;
        let line = self.folds.line_at_index(index).min(last);
        let rows = self.rows(painter, look, line).len();
        let part = progress.fract().max(0.0) * rows as f32;
        self.view.top = Top {
            line,
            row: (part as usize).min(rows - 1),
            offset: part.fract() * sizes.row,
        };
    }

    /// Whether the cursor has to be shown, and does that.
    fn reveal_cursor(&mut self, painter: &Painter, look: &Look, sizes: Sizes) {
        let reveal = std::mem::take(&mut self.view.reveal);
        if reveal == Reveal::No {
            return;
        }
        let head = self.primary().head;
        let at = self.locate(painter, look, head);
        let visible_rows = (sizes.text.height() / sizes.row).max(1.0);
        // How far the row is below the top, if it is near.
        let mut distance = None;
        let mut row = (self.view.top.line, self.view.top.row);
        for index in 0..visible_rows as usize + 2 {
            if row == at {
                distance = Some(index as f32 * sizes.row - self.view.top.offset);
                break;
            }
            match self.row_below(painter, look, row) {
                Some(below) => row = below,
                None => break,
            }
        }
        let bottom = sizes.text.height() - sizes.row;
        let is_visible = distance.is_some_and(|y| 0.0 <= y && y <= bottom);
        let target = match reveal {
            Reveal::Center => Some(bottom / 2.0),
            _ if is_visible => None,
            Reveal::CenterIfHidden => Some(bottom / 2.0),
            _ => match distance {
                Some(y) if y < 0.0 => Some(0.0),
                Some(_) => Some(bottom),
                None if at < (self.view.top.line, self.view.top.row) => {
                    let above = self.row_below(painter, look, at)
                        == Some((self.view.top.line, self.view.top.row));
                    Some(if above { 0.0 } else { bottom / 3.0 })
                }
                None => Some(bottom * 2.0 / 3.0),
            },
        };
        if let Some(y) = target {
            self.view.rest = 0.0;
            self.view.top = Top {
                line: at.0,
                row: at.1,
                offset: 0.0,
            };
            self.scroll(painter, look, sizes, -y.max(0.0));
        }
        if !look.wrap {
            let line = self.make_line(painter, look, at, 0.0);
            let x = line.x(head);
            let margin = sizes.column * 4.0;
            let width = sizes.text.width();
            if x < self.view.scroll_x + margin {
                self.view.scroll_x = (x - margin).max(0.0);
            } else if self.view.scroll_x + width - margin < x {
                self.view.scroll_x = x - width + margin;
                self.view.widest = self.view.widest.max(x + margin);
            }
        }
    }

    pub fn ui(&mut self, ui: &mut Ui, look: &Look, extras: &mut Extras<'_>) -> Output {
        let rect = ui.available_rect_before_wrap();
        let id = ui.scope_id().with("text");
        let response = ui.interact(rect, id, Sense::click_and_drag());
        let painter = ui.painter_at(rect);
        let mut output = Output {
            id: Some(id),
            ..Output::default()
        };
        if self.selections.is_empty() {
            self.selections.push(Selection::default());
        }

        // Sizes.
        let pixel = 1.0 / painter.pixels_per_point();
        let snap = |value: f32| (value / pixel).round() * pixel;
        let (row_height, column) = painter.fonts_mut(|fonts| {
            (
                fonts.row_height(&look.font),
                fonts.glyph_width(&look.font, ' '),
            )
        });
        let gutter = Gutter::new(self, look, column);
        let mut text_rect = rect;
        text_rect.min.x = snap(rect.min.x + gutter.width);
        let bar = minimap::bar_width(look, rect.width()).unwrap_or(SCROLL_BAR);
        text_rect.max.x = (rect.max.x - bar).max(text_rect.min.x);
        let row = snap(row_height * look.line_spacing).max(pixel);
        let mut sizes = Sizes {
            row,
            above: snap((row - row_height) / 2.0),
            column,
            text: text_rect,
        };
        let wrap_width = (text_rect.width() - 4.0).max(column);
        let key = RowKey {
            version: self.document.version(),
            width: look.wrap.then_some(wrap_width),
            column,
            tab_width: self.options.tab_width,
        };
        if self.view.row_key != key {
            if self.view.row_key.column != key.column {
                self.view.widths.clear();
            }
            self.view.row_key = key;
            self.view.rows.clear();
        }
        self.view.page = ((text_rect.height() / sizes.row) as usize).max(2) - 1;
        if look.wrap {
            self.view.scroll_x = 0.0;
        }

        // Input.
        let had_focus = ui.memory(|memory| memory.has_focus(id));
        if had_focus {
            let filter = egui::EventFilter {
                tab: true,
                horizontal_arrows: true,
                vertical_arrows: true,
                escape: true,
            };
            ui.memory_mut(|memory| memory.set_focus_lock_filter(id, filter));
            self.keyboard(ui, &painter, look);
        }
        let has_width = !look.wrap && {
            self.measure_widest(&painter, look);
            sizes.text.width() < self.view.widest - Self::ROOM * column
        };
        if has_width {
            // The bar must not cover the last row.
            sizes.text.max.y = (rect.max.y - SCROLL_BAR).max(rect.min.y + sizes.row);
        }
        let time = ui.input(|input| input.time);
        if self.view.active == f64::NEG_INFINITY {
            self.view.active = time;
        }
        self.wheel(ui, &painter, look, sizes, &response, &mut output);
        let last_line = self.buffer().line_count() - 1;
        self.view.top.line = self.folds.visible(self.view.top.line.min(last_line));
        let row_count = self.rows(&painter, look, self.view.top.line).len();
        self.view.top.row = self.view.top.row.min(row_count - 1);
        self.reveal_cursor(&painter, look, sizes);
        let end = self.last_top(&painter, look, sizes);
        let is_behind = |a: Top, b: Top| (a.line, a.row, a.offset) > (b.line, b.row, b.offset);
        if is_behind(self.view.top, end) {
            self.view.top = end;
            self.view.rest = 0.0;
        }
        let hidden_width = (self.view.widest - sizes.text.width()).max(0.0);
        self.view.scroll_x = self.view.scroll_x.min(hidden_width);
        let mut bars = Vec::new();
        let is_on_bar = self.scroll_bars(
            ui,
            &painter,
            look,
            sizes,
            rect,
            end,
            has_width,
            extras.found,
            &mut bars,
        );

        // The rows on the screen.
        let mut lines = Vec::new();
        let mut at = Some((self.view.top.line, self.view.top.row));
        let mut y = snap(rect.min.y - self.view.top.offset);
        let rows_on_screen = (rect.height() / sizes.row) as usize + 2;
        if !self.highlighter.prepare(
            self.document.buffer(),
            (self.view.top.line + rows_on_screen).min(last_line),
            Duration::from_millis(4),
        ) {
            ui.ctx().request_repaint();
        }
        while let Some(place) = at {
            if rect.max.y <= y {
                break;
            }
            lines.push(self.make_line(&painter, look, place, y));
            y += sizes.row;
            at = self.row_below(&painter, look, place);
        }
        let widest = lines.iter().map(|line| line.indent + line.galley.size().x);
        let widest = widest.fold(0.0, f32::max) + Self::ROOM * column;
        self.view.widest = self.view.widest.max(widest);

        if !is_on_bar {
            self.pointer(ui, look, sizes, &gutter, &lines, &response, &mut output);
        }
        let has_focus = ui.memory(|memory| memory.has_focus(id));
        self.paint(
            ui, &painter, look, sizes, &gutter, &lines, extras, has_focus,
        );
        painter.extend(bars);
        output.caret = self.caret(ui, &painter, look, sizes, &lines, has_focus);
        if let Some(progress) = self.view.minimap.hovered.take() {
            self.paint_preview(ui, &painter, look, sizes, rect, progress);
        }
        output
    }

    /// The text at a place in the small picture, beside it and in smaller letters.
    fn paint_preview(
        &mut self,
        ui: &Ui,
        painter: &Painter,
        look: &Look,
        sizes: Sizes,
        rect: Rect,
        progress: f32,
    ) {
        const MARGIN: f32 = 6.0;
        let Some(pointer) = ui.input(|input| input.pointer.hover_pos()) else {
            return;
        };
        let pixel = 1.0 / painter.pixels_per_point();
        let snap = |value: f32| (value / pixel).round() * pixel;
        let small = Look {
            font: FontId::new(look.font.size * PREVIEW_SCALE, look.font.family.clone()),
            ..look.clone()
        };
        let (letter, column) = painter.fonts_mut(|fonts| {
            (
                fonts.row_height(&small.font),
                fonts.glyph_width(&small.font, ' '),
            )
        });
        let height = snap(letter * look.line_spacing).max(pixel);
        let fitting = (rect.height() * PREVIEW_HEIGHT - 2.0 * MARGIN) / height;
        let count = PREVIEW_ROWS.min(fitting as usize);
        if count == 0 {
            return;
        }

        // The row under the mouse is in the middle, except at the start and the end.
        let last = self.buffer().line_count() - 1;
        let line = self.folds.line_at_index(progress as usize);
        let line = self.folds.visible(line.min(last));
        let inside = (progress.fract() * self.rows(painter, look, line).len() as f32) as usize;
        let mut first = (line, inside);
        for _ in 0..count / 2 {
            match self.row_above(painter, look, first) {
                Some(above) => first = above,
                None => break,
            }
        }
        let mut places = vec![first];
        while places.len() < count {
            match self.row_below(painter, look, places[places.len() - 1]) {
                Some(below) => places.push(below),
                None => break,
            }
        }
        while places.len() < count {
            match self.row_above(painter, look, places[0]) {
                Some(above) => places.insert(0, above),
                None => break,
            }
        }

        let size = vec2(
            sizes.text.width() * PREVIEW_WIDTH,
            places.len() as f32 * height + 2.0 * MARGIN,
        );
        let highest = (rect.max.y - size.y - MARGIN).max(rect.min.y);
        let y = (pointer.y - size.y / 2.0).clamp(rect.min.y, highest);
        let min = pos2(snap(sizes.text.max.x - MARGIN - size.x), snap(y));
        let area = Rect::from_min_size(min, size);
        painter.add(look.shadow.as_shape(area, RADIUS));
        widgets::outlined(
            painter,
            area,
            RADIUS,
            look.background,
            look.scroll.view_line,
        );
        let text = painter.with_clip_rect(area.shrink(MARGIN).intersect(painter.clip_rect()));
        for (index, (line, row)) in places.into_iter().enumerate() {
            // The rows are those of the editor, so that the lines break at the same places.
            let row = self.rows(painter, look, line)[row];
            let buffer = self.document.buffer();
            let start = buffer.line_start(line);
            let content = buffer.slice(start + row.start..start + row.end);
            let shown = Shown::new(&content, &row, self.options.tab_width);
            let spans = self.highlighter.line(buffer, line);
            let galley = layout(painter, &small, &shown, &row, &spans);
            let origin = pos2(
                area.min.x + MARGIN + shown.indent as f32 * column,
                snap(area.min.y + MARGIN + index as f32 * height + (height - letter) / 2.0),
            );
            paint_text(&text, &small, origin, &galley, look.text, false);
        }
    }

    /// Free columns behind the widest line, so that the cursor is not at the edge there.
    const ROOM: f32 = 4.0;

    /// Finds how wide the whole text is, not only what was visible until now.
    fn measure_widest(&mut self, painter: &Painter, look: &Look) {
        let key = RowKey {
            version: self.document.version(),
            ..self.view.row_key.clone()
        };
        if self.view.widest_key == key {
            return;
        }
        let line = self.buffer().line_at(self.buffer().widest_line());
        let row = self.rows(painter, look, line)[0];
        let start = self.buffer().line_start(line);
        let text = self
            .document
            .buffer()
            .slice(start + row.start..start + row.end);
        let mut column = 0;
        let mut width = 0.0;
        painter.fonts_mut(|fonts| {
            for char in text.chars() {
                let count = columns(char, column, key.tab_width);
                column += count;
                width += if char == '\t' {
                    count as f32 * key.column
                } else {
                    *self
                        .view
                        .widths
                        .entry(char)
                        .or_insert_with(|| fonts.glyph_width(&look.font, char))
                };
            }
        });
        self.view.widest = width + Self::ROOM * key.column;
        self.view.widest_key = key;
    }

    fn keyboard(&mut self, ui: &Ui, painter: &Painter, look: &Look) {
        let events = ui.input(|input| {
            input.filtered_events(&egui::EventFilter {
                tab: true,
                horizontal_arrows: true,
                vertical_arrows: true,
                escape: true,
            })
        });
        for event in events {
            match event {
                Event::Text(text) => self.type_text(&text),
                Event::Copy => self.copy_to_clipboard(ui),
                Event::Cut => {
                    if self.read_only {
                        self.copy_to_clipboard(ui);
                    } else {
                        let whole_line = !self.has_selection();
                        let text = self.cut();
                        remember_copy(ui, &text, whole_line);
                    }
                }
                Event::Paste(text) => self.paste_from_clipboard(ui, &text),
                Event::Ime(egui::ImeEvent::Preedit { text, .. }) => {
                    self.view.composition = if self.read_only { String::new() } else { text };
                }
                Event::Ime(egui::ImeEvent::Commit(text)) => {
                    self.view.composition.clear();
                    if !text.is_empty() {
                        self.insert(&text);
                    }
                }
                Event::Key {
                    key,
                    pressed: true,
                    modifiers,
                    ..
                } => self.key(painter, look, key, modifiers),
                _ => {}
            }
        }
    }

    pub fn copy_to_clipboard(&self, ui: &Ui) {
        remember_copy(ui, &self.copy(), !self.has_selection());
    }

    pub fn paste_from_clipboard(&mut self, ui: &Ui, text: &str) {
        let id = Id::unique("copied line");
        let line: Option<String> = ui.data(|data| data.get_temp(id));
        let same = line.is_some_and(|line| line == text.replace("\r\n", "\n"));
        self.paste(text, same);
    }

    fn key(&mut self, painter: &Painter, look: &Look, key: Key, modifiers: Modifiers) {
        let (shift, ctrl) = (modifiers.shift, modifiers.command);
        if modifiers.alt {
            match key {
                Key::ArrowUp if shift => self.add_cursor(painter, look, true),
                Key::ArrowDown if shift => self.add_cursor(painter, look, false),
                Key::ArrowLeft if shift => {
                    self.move_by(true, |e, p| words::previous_char(e.buffer(), p))
                }
                Key::ArrowRight if shift => {
                    self.move_by(true, |e, p| words::next_char(e.buffer(), p))
                }
                _ => {}
            }
            return;
        }
        match key {
            Key::ArrowLeft if ctrl => {
                self.move_by(shift, |e, p| words::previous_word(e.buffer(), p))
            }
            Key::ArrowRight if ctrl => self.move_by(shift, |e, p| words::next_word(e.buffer(), p)),
            Key::ArrowLeft => self.move_or_collapse(shift, true),
            Key::ArrowRight => self.move_or_collapse(shift, false),
            Key::ArrowUp if ctrl && !shift => self.view.rest -= self.row_height(painter, look),
            Key::ArrowDown if ctrl && !shift => self.view.rest += self.row_height(painter, look),
            Key::ArrowUp if !ctrl => self.move_rows(painter, look, shift, true, 1),
            Key::ArrowDown if !ctrl => self.move_rows(painter, look, shift, false, 1),
            Key::PageUp if !ctrl => self.move_rows(painter, look, shift, true, self.view.page),
            Key::PageDown if !ctrl => self.move_rows(painter, look, shift, false, self.view.page),
            Key::Home if ctrl => self.move_by(shift, |_, _| 0),
            Key::End if ctrl => self.move_by(shift, |e, _| e.buffer().len()),
            Key::Home | Key::End => self.move_in_row(painter, look, shift, key == Key::Home),
            Key::Enter if !ctrl => self.type_line_break(),
            Key::Enter => self.new_line_beside(shift),
            Key::Backspace => self.backspace(ctrl && !shift),
            Key::Delete if !shift => self.delete(ctrl),
            Key::Tab if !ctrl && shift => self.indent_lines(true),
            Key::Tab if !ctrl => self.type_tab(),
            Key::Insert if !shift && !ctrl => self.overwrite = !self.overwrite,
            _ => {}
        }
    }

    fn row_height(&self, painter: &Painter, look: &Look) -> f32 {
        painter.fonts_mut(|fonts| fonts.row_height(&look.font)) * look.line_spacing
    }

    /// Ctrl+Enter: a new line below without breaking this one, or above with Shift.
    fn new_line_beside(&mut self, above: bool) {
        let head = self.primary().head;
        let line = self.buffer().line_at(head);
        if above && line == 0 {
            self.select(0, 0);
            self.type_line_break();
            self.select(0, 0);
            return;
        }
        let end = self.buffer().line_end(if above { line - 1 } else { line });
        self.select(end, end);
        self.type_line_break();
    }

    fn move_by(&mut self, extend: bool, target: impl Fn(&Self, usize) -> usize) {
        let selections = self.selections.iter().map(|selection| {
            let head = target(self, selection.head);
            Selection::new(if extend { selection.anchor } else { head }, head)
        });
        let selections = selections.collect();
        self.set_selections(selections, self.primary);
        self.document.end_step();
    }

    /// Without Shift, a selection ends at the side that the arrow points to.
    fn move_or_collapse(&mut self, extend: bool, left: bool) {
        let selections = self.selections.iter().map(|selection| {
            let range = selection.range();
            if !extend && !range.is_empty() {
                return Selection::caret(if left { range.start } else { range.end });
            }
            let head = if left {
                words::previous_char(self.buffer(), selection.head)
            } else {
                words::next_char(self.buffer(), selection.head)
            };
            // Jump over hidden lines.
            let line = self.buffer().line_at(head);
            let head = if !self.folds.is_hidden(line) {
                head
            } else if left {
                self.buffer().line_end(self.folds.visible(line))
            } else {
                let next = self.folds.next(self.folds.visible(line));
                self.buffer().line_start(next)
            };
            Selection::new(if extend { selection.anchor } else { head }, head)
        });
        let selections = selections.collect();
        self.set_selections(selections, self.primary);
        self.document.end_step();
    }

    fn move_rows(&mut self, painter: &Painter, look: &Look, extend: bool, up: bool, count: usize) {
        let selections = self.selections.clone();
        let mut goals = std::mem::take(&mut self.view.goals);
        if goals.len() != selections.len() {
            goals.clear();
        }
        let mut result = Vec::with_capacity(selections.len());
        for (index, selection) in selections.iter().enumerate() {
            let mut at = self.locate(painter, look, selection.head);
            let line = self.make_line(painter, look, at, 0.0);
            if goals.len() <= index {
                goals.push(line.x(selection.head));
            }
            let mut moved = false;
            for _ in 0..count {
                let next = if up {
                    self.row_above(painter, look, at)
                } else {
                    self.row_below(painter, look, at)
                };
                let Some(next) = next else { break };
                at = next;
                moved = true;
            }
            let head = if moved {
                self.make_line(painter, look, at, 0.0)
                    .position(goals[index])
            } else if up {
                0
            } else {
                self.buffer().len()
            };
            result.push(Selection::new(
                if extend { selection.anchor } else { head },
                head,
            ));
        }
        self.view.keep_goals = true;
        let before = result.len();
        self.set_selections(result, self.primary);
        self.view.keep_goals = false;
        if self.selections.len() == before {
            self.view.goals = goals;
        }
        self.document.end_step();
    }

    fn move_in_row(&mut self, painter: &Painter, look: &Look, extend: bool, home: bool) {
        let mut result = Vec::with_capacity(self.selections.len());
        for selection in self.selections.clone() {
            let at = self.locate(painter, look, selection.head);
            let line = self.make_line(painter, look, at, 0.0);
            let range = line.range();
            let head = if home {
                let text = self.buffer().slice(range.clone());
                let first = range.start + text.len() - text.trim_start().len();
                // First to the text, then to the edge.
                if selection.head == first || first == range.end {
                    range.start
                } else {
                    first
                }
            } else if line.is_last {
                range.end
            } else {
                words::previous_char(self.buffer(), range.end)
            };
            result.push(Selection::new(
                if extend { selection.anchor } else { head },
                head,
            ));
        }
        self.set_selections(result, self.primary);
        self.document.end_step();
    }

    /// One more cursor in the line above or below.
    pub fn add_cursor(&mut self, painter: &Painter, look: &Look, up: bool) {
        let mut heads: Vec<usize> = self.selections.iter().map(|s| s.head).collect();
        heads.sort_unstable();
        let edge = if up { heads.first() } else { heads.last() };
        let Some(edge) = edge.copied() else { return };
        let at = self.locate(painter, look, edge);
        let goal = match self.view.goals.first() {
            Some(goal) => *goal,
            None => self.make_line(painter, look, at, 0.0).x(edge),
        };
        let next = if up {
            self.row_above(painter, look, at)
        } else {
            self.row_below(painter, look, at)
        };
        if let Some(next) = next {
            let head = self.make_line(painter, look, next, 0.0).position(goal);
            let mut selections = self.selections.clone();
            selections.push(Selection::caret(head));
            let last = selections.len() - 1;
            self.set_selections(selections, last);
            self.view.goals = vec![goal];
        }
    }

    fn wheel(
        &mut self,
        ui: &Ui,
        painter: &Painter,
        look: &Look,
        sizes: Sizes,
        response: &egui::Response,
        output: &mut Output,
    ) {
        if response.contains_pointer() {
            let (delta, zoom) = ui.input(|input| {
                let mut delta = Vec2::ZERO;
                let mut zoom = 0.0;
                for event in &input.events {
                    let Event::MouseWheel {
                        unit,
                        delta: wheel,
                        modifiers,
                        ..
                    } = event
                    else {
                        continue;
                    };
                    let scale = match unit {
                        egui::MouseWheelUnit::Point => 1.0,
                        egui::MouseWheelUnit::Line => sizes.row,
                        egui::MouseWheelUnit::Page => sizes.text.height(),
                    };
                    if modifiers.command {
                        zoom += wheel.y.signum();
                    } else if modifiers.shift && wheel.x == 0.0 {
                        delta.x += wheel.y * scale;
                    } else {
                        delta += *wheel * scale;
                    }
                }
                (delta, zoom)
            });
            output.zoom = zoom;
            self.view.rest -= delta.y;
            if !look.wrap && delta.x != 0.0 {
                let end = (self.view.widest - sizes.text.width()).max(0.0);
                self.view.scroll_x = (self.view.scroll_x - delta.x).clamp(0.0, end);
            }
        }
        if self.view.rest == 0.0 {
            return;
        }
        let pixel = 1.0 / painter.pixels_per_point();
        let time = ui.input(|input| input.stable_dt).min(0.05);
        let part = if look.smooth_scrolling {
            1.0 - (-time * 22.0).exp()
        } else {
            1.0
        };
        let mut step = (self.view.rest * part / pixel).round() * pixel;
        if step == 0.0 || self.view.rest.abs() < 1.5 * pixel {
            step = self.view.rest;
        }
        self.view.rest -= step;
        let before = self.view.top;
        self.scroll(painter, look, sizes, step);
        if self.view.rest != 0.0 {
            if self.view.top == before {
                self.view.rest = 0.0; // the end is reached
            } else {
                ui.ctx().request_repaint();
            }
        }
    }

    /// Returns whether the mouse is busy with a scroll bar. `shapes` has to be drawn last.
    #[expect(clippy::too_many_arguments, reason = "one step of the frame")]
    fn scroll_bars(
        &mut self,
        ui: &Ui,
        painter: &Painter,
        look: &Look,
        sizes: Sizes,
        rect: Rect,
        end: Top,
        has_width: bool,
        found: &[Range<usize>],
        shapes: &mut Vec<egui::Shape>,
    ) -> bool {
        let mut busy = false;
        let last = self.progress(painter, look, sizes, end);
        let now = self.progress(painter, look, sizes, self.view.top);
        let corner = pos2(sizes.text.max.x, sizes.text.max.y);
        let has_minimap = minimap::bar_width(look, rect.width()).is_some();
        if has_minimap {
            let track = rect.with_min_x(corner.x);
            let source = minimap::Source {
                buffer: self.document.buffer(),
                version: self.document.version(),
                folds: &self.folds,
                highlighter: &mut self.highlighter,
                tab_width: self.options.tab_width,
            };
            let key = &self.view.row_key;
            let position = minimap::Position {
                now,
                last,
                rows: sizes.text.height() / sizes.row,
                wrap: key
                    .width
                    .map(|width| (width / key.column).max(8.0) as usize),
            };
            let id = ui.scope_id().with("minimap");
            let scrolled = self
                .view
                .minimap
                .show(ui, painter, id, track, look, source, &position, found);
            busy |= scrolled.busy;
            shapes.extend(scrolled.shapes);
            if let Some(progress) = scrolled.moved {
                self.view.rest = 0.0;
                self.set_progress(painter, look, sizes, progress);
            }
        } else if 0.0 < last {
            let track = Rect::from_min_max(pos2(corner.x, rect.min.y), pos2(rect.max.x, corner.y));
            let visible = sizes.text.height() / sizes.row;
            let bar = ScrollBar {
                id: ui.scope_id().with("vertical"),
                track,
                horizontal: false,
                size: visible / (last + visible),
                position: (now / last).min(1.0),
            };
            let total = self.folds.visible_index(self.buffer().line_count()) as f32;
            let marks: Vec<f32> = found
                .iter()
                .step_by(found.len() / 1000 + 1)
                .map(|range| self.buffer().line_at(range.start))
                .map(|line| self.folds.visible_index(line) as f32 / total)
                .collect();
            let scrolled = bar.show(ui, look.scroll, &marks, look.found.to_opaque());
            busy |= scrolled.busy;
            shapes.extend(scrolled.shapes);
            if let Some(position) = scrolled.moved {
                self.view.rest = 0.0;
                self.set_progress(painter, look, sizes, position * last);
            }
        }
        if has_width {
            let track = Rect::from_min_max(pos2(rect.min.x, corner.y), pos2(corner.x, rect.max.y));
            let end = (self.view.widest - sizes.text.width()).max(1.0);
            let bar = ScrollBar {
                id: ui.scope_id().with("horizontal"),
                track,
                horizontal: true,
                size: sizes.text.width() / self.view.widest,
                position: (self.view.scroll_x / end).min(1.0),
            };
            let scrolled = bar.show(ui, look.scroll, &[], look.found);
            busy |= scrolled.busy;
            shapes.extend(scrolled.shapes);
            if let Some(position) = scrolled.moved {
                self.view.scroll_x = position * end;
            }
            if !has_minimap {
                let rest = Rect::from_min_max(corner, rect.max);
                shapes.push(egui::Shape::rect_filled(rest, 0.0, look.scroll.track));
            }
        }
        busy
    }

    #[expect(clippy::too_many_arguments, reason = "one step of the frame")]
    fn pointer(
        &mut self,
        ui: &Ui,
        look: &Look,
        sizes: Sizes,
        gutter: &Gutter,
        lines: &[Line],
        response: &egui::Response,
        output: &mut Output,
    ) {
        let Some(pointer) = ui.input(|input| input.pointer.latest_pos()) else {
            return;
        };
        let Some(first) = lines.first() else { return };
        let modifiers = ui.input(|input| input.modifiers);
        let at = |pos: Pos2| {
            let index = ((pos.y - first.y) / sizes.row).max(0.0) as usize;
            &lines[index.min(lines.len() - 1)]
        };
        let line = at(pointer);
        let x = pointer.x - sizes.text.min.x + self.view.scroll_x;
        // Below the text, the last line is meant from its end.
        let is_below = line.y + sizes.row < pointer.y;
        let position = line.position(if is_below { f32::INFINITY } else { x });
        let in_gutter = pointer.x < sizes.text.min.x;
        let time = ui.input(|input| input.time);

        if response.contains_pointer() && self.view.drag.is_none() {
            if in_gutter {
                if gutter.fold.contains(&(pointer.x - response.rect.min.x)) {
                    ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
                }
            } else {
                let url = modifiers.command.then(|| self.url_at(position)).flatten();
                ui.ctx().set_cursor_icon(if url.is_some() {
                    CursorIcon::PointingHand
                } else if self.is_in_selection(position) && !modifiers.any() {
                    CursorIcon::Default
                } else {
                    CursorIcon::Text
                });
            }
        }

        let presses = ui.input(|input| {
            let is_press =
                |event: &&Event| matches!(event, Event::PointerButton { pressed: true, .. });
            input
                .events
                .iter()
                .filter(is_press)
                .cloned()
                .collect::<Vec<_>>()
        });
        for press in presses {
            let Event::PointerButton { pos, button, .. } = press else {
                continue;
            };
            if !response.contains_pointer() || !response.rect.contains(pos) {
                continue;
            }
            response.request_focus();
            match button {
                PointerButton::Primary => {}
                PointerButton::Secondary => {
                    if !in_gutter && !self.is_in_selection(position) {
                        self.select(position, position);
                    }
                    self.view.stay();
                    output.context_menu = Some(pos);
                    continue;
                }
                _ => continue,
            }
            self.document.end_step();
            let is_repeated = self
                .view
                .last_click
                .is_some_and(|(before, place)| time - before < 0.5 && place.distance(pos) < 5.0);
            self.view.clicks = if is_repeated {
                self.view.clicks % 3 + 1
            } else {
                1
            };
            self.view.last_click = Some((time, pos));
            if in_gutter {
                let inside = pos.x - response.rect.min.x;
                if gutter.fold.contains(&inside)
                    && folding::starts_block(self.buffer(), line.line, self.options.tab_width)
                {
                    self.toggle_fold(line.line);
                    return;
                }
                if gutter.marks.contains(&inside) {
                    self.bookmarks.toggle(line.line);
                    return;
                }
                let start = self.buffer().line_start(line.line);
                let end = self.buffer().line_start(line.line + 1);
                let anchor = if modifiers.shift {
                    self.primary().anchor
                } else {
                    start
                };
                self.select(anchor.min(start), end);
                self.view.stay();
                self.view.drag = Some(Drag::Lines(start..end));
                return;
            }
            if modifiers.command
                && let Some(url) = self.url_at(position)
            {
                output.open_url = Some(url);
                return;
            }
            self.press(pos, position, line.line, x, modifiers);
        }

        if !ui.input(|input| input.pointer.primary_down()) {
            if let Some(Drag::Text { target, .. }) = self.view.drag.take() {
                match target {
                    Some(target) => self.drop_text(target, modifiers.command),
                    None => self.select(position, position),
                }
            }
            return;
        }
        // Go on beyond the edges.
        let over = if pointer.y < sizes.text.min.y {
            pointer.y - sizes.text.min.y
        } else {
            (pointer.y - sizes.text.max.y).max(0.0)
        };
        let is_moving = ui.input(|input| input.pointer.delta() != Vec2::ZERO);
        if self.view.drag.is_some() && (over != 0.0 || is_moving) {
            if over != 0.0 {
                let time = ui.input(|input| input.stable_dt).min(0.05);
                self.scroll(ui.painter(), look, sizes, over * 12.0 * time);
                ui.ctx().request_repaint();
            }
            self.drag(pointer, position, line, lines, x);
        }
    }

    fn press(&mut self, pos: Pos2, position: usize, line: usize, x: f32, modifiers: Modifiers) {
        if modifiers.alt {
            if modifiers.shift {
                self.view.drag = Some(Drag::Block(line, x));
                return;
            }
            // One more cursor, or a rectangle if the mouse moves on.
            let mut selections = self.selections.clone();
            let same = selections
                .iter()
                .position(|s| s.range() == (position..position));
            match same {
                Some(index) if 1 < selections.len() => {
                    selections.remove(index);
                }
                _ => selections.push(Selection::caret(position)),
            }
            let last = selections.len() - 1;
            self.set_selections(selections, last);
            self.view.stay();
            self.view.drag = Some(Drag::Block(line, x));
            return;
        }
        if modifiers.shift {
            let anchor = self.primary().anchor;
            self.select(anchor, position);
            self.view.drag = Some(Drag::Characters(anchor));
            return;
        }
        match self.view.clicks {
            2 => {
                let word = words::word_at(self.buffer(), position);
                self.select(word.start, word.end);
                self.view.drag = Some(Drag::Words(word));
            }
            3 => {
                let line = self.buffer().line_at(position);
                let range = self.buffer().line_start(line)..self.buffer().line_start(line + 1);
                self.select(range.start, range.end);
                self.view.drag = Some(Drag::Lines(range));
            }
            _ if self.is_in_selection(position) && !self.read_only => {
                self.view.drag = Some(Drag::Text {
                    from: pos,
                    target: None,
                });
                return;
            }
            _ => {
                self.select(position, position);
                self.view.drag = Some(Drag::Characters(position));
            }
        }
        self.view.stay();
    }

    fn drag(&mut self, pointer: Pos2, position: usize, line: &Line, lines: &[Line], x: f32) {
        let mut drag = self.view.drag.take();
        match &mut drag {
            Some(Drag::Characters(anchor)) => self.select(*anchor, position),
            Some(Drag::Words(first)) => {
                let word = words::word_at(self.buffer(), position);
                if position < first.start {
                    self.select(first.end, word.start);
                } else {
                    self.select(first.start, word.end.max(first.end));
                }
            }
            Some(Drag::Lines(first)) => {
                let start = self.buffer().line_start(line.line);
                let end = self.buffer().line_start(line.line + 1);
                if start < first.start {
                    self.select(first.end, start);
                } else {
                    self.select(first.start, end.max(first.end));
                }
            }
            Some(Drag::Block(first, from)) => {
                let range = (*first).min(line.line)..=(*first).max(line.line);
                let selections: Vec<Selection> = lines
                    .iter()
                    .filter(|line| range.contains(&line.line))
                    .map(|line| Selection::new(line.position(*from), line.position(x)))
                    .collect();
                if !selections.is_empty() {
                    let primary = if *first <= line.line {
                        selections.len() - 1
                    } else {
                        0
                    };
                    self.set_selections(selections, primary);
                }
            }
            Some(Drag::Text { from, target })
                if 4.0 < from.distance(pointer) || target.is_some() =>
            {
                *target = Some(position);
            }
            Some(Drag::Text { .. }) | None => {}
        }
        self.view.stay();
        self.view.drag = drag;
    }

    fn drop_text(&mut self, target: usize, copy: bool) {
        use crate::text::{buffer::Edit, document::Kind};
        let range = self.primary().range();
        if (range.start..=range.end).contains(&target) && !copy {
            return;
        }
        let text = self.selected_text();
        let mut edits = vec![Edit::new(target..target, text.clone())];
        let mut start = target;
        if !copy {
            let at = usize::from(range.start < target);
            edits.insert(1 - at, Edit::new(range.clone(), ""));
            if range.start < target {
                start -= range.len();
            }
        }
        let after = vec![Selection::new(start, start + text.len())];
        self.apply(edits, Kind::Other, after);
    }

    fn is_in_selection(&self, position: usize) -> bool {
        self.selections
            .iter()
            .any(|s| !s.is_empty() && s.range().contains(&position))
    }

    fn url_at(&self, position: usize) -> Option<String> {
        let buffer = self.buffer();
        let line = buffer.line_range(buffer.line_at(position));
        let start = buffer.floor(position.saturating_sub(2000).max(line.start));
        let end = buffer.floor((position + 2000).min(line.end));
        let text = buffer.slice(start..end);
        let inside = position - start;
        let is_end = |char: char| char.is_whitespace() || "<>\"'`|{}".contains(char);
        let from = text[..inside].rfind(is_end).map_or(0, |at| {
            at + text[at..].chars().next().map_or(1, char::len_utf8)
        });
        let to = text[inside..]
            .find(is_end)
            .map_or(text.len(), |at| inside + at);
        let part = &text[from..to];
        let from = part.find("https://").or_else(|| part.find("http://"))?;
        let mut url = part[from..].trim_end_matches(['.', ',', ';', ':', '!', '?', ']']);
        // `(https://...)`, but not `https://.../a_(b)`.
        if url.ends_with(')') && !url.contains('(') {
            url = url.trim_end_matches(')');
        }
        Some(url.to_owned())
    }

    #[expect(clippy::too_many_arguments, reason = "one step of the frame")]
    fn paint(
        &mut self,
        ui: &Ui,
        painter: &Painter,
        look: &Look,
        sizes: Sizes,
        gutter: &Gutter,
        lines: &[Line],
        extras: &mut Extras<'_>,
        has_focus: bool,
    ) {
        let rect = painter.clip_rect();
        painter.rect_filled(rect, 0.0, look.background);
        let text = painter.with_clip_rect(sizes.text.intersect(rect));
        let left = sizes.text.min.x - self.view.scroll_x;
        let head = self.primary().head;
        let head_line = self.buffer().line_at(head);
        let row_rect = |line: &Line, from: f32, to: f32| {
            Rect::from_min_max(pos2(from, line.y), pos2(to, line.y + sizes.row))
        };

        // The line of the cursor.
        if look.highlight_line && !self.has_selection() {
            for line in lines.iter().filter(|line| line.line == head_line) {
                painter.rect_filled(
                    // The scroll bar is drawn above it.
                    row_rect(line, rect.min.x, rect.max.x),
                    0.0,
                    look.current_line,
                );
            }
        }
        if let Some(column) = look.ruler {
            let x = left + column as f32 * sizes.column;
            text.vline(x, rect.y_range(), Stroke::new(1.0, look.faint));
        }

        let (Some(first), Some(last)) = (lines.first(), lines.last()) else {
            return;
        };
        let on_screen = first.range().start..last.range().end;
        let occurrence = self.occurrence_to_show(look);
        let brackets = has_focus
            .then(|| words::bracket_pair(self.buffer(), head))
            .flatten();
        let from = extras
            .found
            .partition_point(|range| range.end < on_screen.start);
        let selection_color = if has_focus {
            look.selection
        } else {
            look.selection_inactive
        };

        for line in lines {
            let range = line.range();
            let span = |part: Range<usize>, color: Color32, extra: f32, stroke: Option<Color32>| {
                let (start, end) = (part.start.max(range.start), part.end.min(range.end));
                if end < start || start == end && extra == 0.0 {
                    return;
                }
                let area = row_rect(line, left + line.x(start), left + line.x(end) + extra);
                match stroke {
                    Some(stroke) => {
                        text.rect_filled(area, 2.0, color);
                        text.rect_stroke(area, 2.0, Stroke::new(1.0, stroke), StrokeKind::Inside);
                    }
                    None => {
                        text.rect_filled(area, 0.0, color);
                    }
                }
            };

            if look.indent_guides && line.index == 0 {
                self.paint_guides(&text, look, sizes, line, left);
            }
            for found in extras.found[from..]
                .iter()
                .take_while(|found| found.start <= range.end)
                .filter(|found| range.start <= found.end)
            {
                span(found.clone(), look.found, 0.0, None);
            }
            if let Some(word) = &occurrence {
                let content = self.buffer().slice(range.clone());
                for (at, _) in content.match_indices(word.as_str()) {
                    let end = at + word.len();
                    let is_part =
                        |char: Option<char>| char.is_some_and(crate::text::regex::is_word);
                    if !is_part(content[..at].chars().next_back())
                        && !is_part(content[end..].chars().next())
                    {
                        let word = range.start + at..range.start + end;
                        span(word, look.occurrence, 0.0, None);
                    }
                }
            }
            for selection in &self.selections {
                let selected = selection.range();
                if selected.is_empty() || selected.end < range.start || range.end < selected.start {
                    continue;
                }
                // A selected line break is shown as a short piece behind the text.
                let has_break = line.is_last && range.end < selected.end;
                let extra = if has_break { sizes.column * 0.6 } else { 0.0 };
                span(selected, selection_color, extra, None);
            }
            if let Some((a, b)) = brackets {
                for at in [a, b] {
                    if range.contains(&at) {
                        span(
                            at..at + 1,
                            look.bracket.gamma_multiply(0.25),
                            0.0,
                            Some(look.bracket),
                        );
                    }
                }
            }

            let origin = pos2(left + line.indent, line.y + sizes.above);
            paint_text(&text, look, origin, &line.galley, look.text, false);
            self.paint_selected_text(&text, look, line, origin, sizes, selection_color);
            if look.whitespace {
                self.paint_whitespace(&text, look, sizes, line, left);
            }
            if let Some(spelling) = &mut extras.spelling {
                let content = self.document.buffer().slice(range.clone());
                let is_prose = self.highlighter.language().is_none_or(|l| l.is_prose());
                let spans = self.highlighter.line(self.document.buffer(), line.line);
                for wrong in spelling(&content) {
                    // In programs, only comments and strings have words.
                    let at = range.start + wrong.start - line.line_start;
                    let is_text = is_prose
                        || spans.iter().any(|span| {
                            span.range.contains(&at)
                                && matches!(span.style, Style::Comment | Style::String)
                        });
                    if !is_text {
                        continue;
                    }
                    let start = left + line.x(range.start + wrong.start);
                    let end = left + line.x(range.start + wrong.end);
                    paint_wave(&text, start..end, line.y + sizes.row - 2.0, look.misspelled);
                }
            }
            if line.is_last && self.folds.is_folded(line.line) {
                let x = left + line.x(range.end) + sizes.column;
                let size = vec2(sizes.column * 3.0, sizes.row * 0.6);
                let center = pos2(x + size.x / 2.0, line.y + sizes.row / 2.0);
                let area = Rect::from_center_size(center, size);
                text.rect_filled(area, 3.0, look.current_line);
                text.rect_stroke(area, 3.0, Stroke::new(1.0, look.faint), StrokeKind::Inside);
                for offset in [-1.0, 0.0, 1.0] {
                    let dot = center + vec2(offset * sizes.column * 0.7, 0.0);
                    text.circle_filled(dot, 1.2, look.gutter_text);
                }
            }
        }
        gutter.paint(self, ui, painter, look, sizes, lines, head_line);
    }

    /// The selected word, to show where else it is.
    fn occurrence_to_show(&self, look: &Look) -> Option<String> {
        let range = self.primary().range();
        if !look.highlight_occurrences || !(2..200).contains(&range.len()) {
            return None;
        }
        let is_word = words::word_at(self.buffer(), range.start) == range
            && self
                .buffer()
                .char_after(range.start)
                .is_some_and(crate::text::regex::is_word);
        is_word.then(|| self.selected_text())
    }

    fn paint_selected_text(
        &self,
        text: &Painter,
        look: &Look,
        line: &Line,
        origin: Pos2,
        sizes: Sizes,
        background: Color32,
    ) {
        let Some(color) = look.selected_text else {
            return;
        };
        let left = origin.x - line.indent;
        let range = line.range();
        for selection in &self.selections {
            let selected = selection.range();
            if selected.end <= range.start || range.end <= selected.start {
                continue;
            }
            let area = Rect::from_min_max(
                pos2(left + line.x(selected.start), line.y),
                pos2(left + line.x(selected.end), line.y + sizes.row),
            );
            let text = text.with_clip_rect(area.intersect(text.clip_rect()));
            // Otherwise the edges of the text below would shine through.
            text.rect_filled(area, 0.0, background);
            paint_text(&text, look, origin, &line.galley, color, true);
        }
    }

    /// Thin lines for each level of indentation, also through empty lines.
    fn paint_guides(&self, text: &Painter, look: &Look, sizes: Sizes, line: &Line, left: f32) {
        let buffer = self.buffer();
        let tab = self.options.tab_width;
        let columns = |number: usize| {
            let start = buffer.line_start(number);
            let end = buffer.floor(buffer.line_end(number).min(start + 400));
            let mut column = 0;
            for char in buffer.slice(start..end).chars() {
                match char {
                    ' ' => column += 1,
                    '\t' => column += tab - column % tab,
                    _ => return Some(column),
                }
            }
            None
        };
        let indent = columns(line.line).or_else(|| {
            let near = |lines: &mut dyn Iterator<Item = usize>| lines.take(20).find_map(columns);
            let above = near(&mut (0..line.line).rev())?;
            let below = near(&mut (line.line + 1..buffer.line_count()))?;
            Some(above.min(below))
        });
        let width = self.options.indent_width.max(1);
        for level in 1..=indent.unwrap_or(0).saturating_sub(1) / width {
            let x = left + (level * width) as f32 * sizes.column;
            let range = line.y..=line.y + sizes.row;
            text.vline(x, range, Stroke::new(1.0, look.faint));
        }
    }

    fn paint_whitespace(&self, text: &Painter, look: &Look, sizes: Sizes, line: &Line, left: f32) {
        let range = line.range();
        let content = self.buffer().slice(range.clone());
        let middle = line.y + sizes.row / 2.0;
        let stroke = Stroke::new(1.0, look.faint);
        for (index, char) in content.char_indices() {
            let x = left + line.x(range.start + index);
            match char {
                ' ' => {
                    text.circle_filled(pos2(x + sizes.column / 2.0, middle), 1.0, look.faint);
                }
                '\t' => {
                    let end = left + line.x(range.start + index + 1) - 2.0;
                    text.hline(x + 2.0..=end, middle, stroke);
                    for y in [-2.5, 2.5] {
                        text.line_segment([pos2(end, middle), pos2(end - 2.5, middle + y)], stroke);
                    }
                }
                '\u{A0}' | '\u{202F}' => {
                    let center = pos2(x + sizes.column / 2.0, middle);
                    text.circle_stroke(center, 1.5, stroke);
                }
                _ => {}
            }
        }
    }

    /// Draws the cursors and tells the system where text goes.
    fn caret(
        &mut self,
        ui: &Ui,
        painter: &Painter,
        look: &Look,
        sizes: Sizes,
        lines: &[Line],
        has_focus: bool,
    ) -> Option<Rect> {
        let left = sizes.text.min.x - self.view.scroll_x;
        let text = painter.with_clip_rect(sizes.text.expand(1.0).intersect(painter.clip_rect()));
        let pixel = 1.0 / painter.pixels_per_point();
        let place = |position: usize| {
            // The end of a broken row is shown at the start of the next one.
            let line = lines
                .iter()
                .rev()
                .find(|line| line.range().start <= position && position <= line.range().end)?;
            let x = ((left + line.x(position)) / pixel).round() * pixel;
            let width = if self.overwrite {
                let next = words::next_char(self.buffer(), position).min(line.range().end);
                (line.x(next) - line.x(position)).max(sizes.column)
            } else {
                look.caret_width
            };
            Some(Rect::from_min_size(pos2(x, line.y), vec2(width, sizes.row)))
        };
        let primary = place(self.primary().head);
        if let Some(Drag::Text {
            target: Some(target),
            ..
        }) = &self.view.drag
            && let Some(rect) = place(*target)
        {
            text.rect_filled(rect, 0.0, look.accent);
        }
        let is_active = has_focus && ui.input(|input| input.focused);
        if !is_active {
            return primary;
        }
        if let Some(rect) = primary {
            ui.output_mut(|output| {
                output.ime = Some(egui::output::IMEOutput {
                    purpose: egui::IMEPurpose::Normal,
                    rect: sizes.text,
                    cursor_rect: rect,
                    should_interrupt_composition: false,
                });
            });
            if !self.view.composition.is_empty() {
                let galley = text.layout_no_wrap(
                    self.view.composition.clone(),
                    look.font.clone(),
                    look.text,
                );
                let area = Rect::from_min_size(rect.min, vec2(galley.size().x, sizes.row));
                text.rect_filled(area, 0.0, look.background);
                text.hline(
                    area.x_range(),
                    area.max.y - 1.0,
                    Stroke::new(1.0, look.text),
                );
                let origin = rect.min + vec2(0.0, sizes.above);
                paint_text(&text, look, origin, &galley, look.text, false);
                return primary;
            }
        }

        // After a while without input, the cursor stays on, and the program does nothing at all.
        const BLINKS: f64 = 20.0;
        let mut is_on = true;
        if let Some(blink) = look.caret_blink {
            let blink = blink.as_secs_f64();
            let phase = (ui.input(|input| input.time) - self.view.active) / blink;
            if phase < BLINKS {
                is_on = phase as i64 % 2 == 0;
                let rest = (1.0 - phase.fract()) * blink;
                ui.ctx()
                    .request_repaint_after(Duration::from_secs_f64(rest + 0.001));
            }
        }
        if is_on {
            for selection in &self.selections {
                if let Some(rect) = place(selection.head) {
                    if self.overwrite {
                        text.rect_filled(rect, 0.0, look.caret.gamma_multiply(0.45));
                    } else {
                        text.rect_filled(rect, 0.0, look.caret);
                    }
                }
            }
        }
        primary
    }
}

/// Remembers whether a whole line was copied, so that it is pasted as one.
fn remember_copy(ui: &Ui, text: &str, whole_line: bool) {
    let id = Id::unique("copied line");
    ui.data_mut(|data| {
        if whole_line {
            data.insert_temp(id, text.to_owned());
        } else {
            data.remove::<String>(id);
        }
    });
    ui.ctx().copy_text(text.to_owned());
}

/// Text in the font of the editor. With `replace`, all of it gets the color.
fn paint_text(
    painter: &Painter,
    look: &Look,
    origin: Pos2,
    galley: &Arc<Galley>,
    color: Color32,
    replace: bool,
) {
    let mut shape = TextShape::new(origin, Arc::clone(galley), color);
    shape.override_text_color = replace.then_some(color);
    if look.is_thin {
        // The same letters below make the edges stronger, but not wider.
        painter.add(shape.clone().with_opacity_factor(THIN_FONT_BOOST));
    }
    painter.add(shape);
}

fn layout(painter: &Painter, look: &Look, shown: &Shown, row: &Row, spans: &[Span]) -> Arc<Galley> {
    let mut job = egui::text::LayoutJob {
        break_on_newline: false,
        keep_trailing_whitespace: true,
        ..Default::default()
    };
    job.wrap.max_width = f32::INFINITY;
    let format = |color: Color32, italics: bool| egui::TextFormat {
        font_id: look.font.clone(),
        color,
        italics,
        ..Default::default()
    };
    let mut done = 0;
    let first = spans.partition_point(|span| span.range.end <= row.start);
    for span in &spans[first..] {
        if row.end <= span.range.start {
            break;
        }
        let start = shown.byte(span.range.start.max(row.start) - row.start);
        let end = shown.byte(span.range.end.min(row.end) - row.start);
        if done < start {
            job.append(&shown.text[done..start], 0.0, format(look.text, false));
        }
        let color = look.styles.get(&span.style).copied().unwrap_or(look.text);
        let start = start.max(done);
        if start < end {
            let italics = span.style == Style::Emphasis;
            job.append(&shown.text[start..end], 0.0, format(color, italics));
            done = end;
        }
    }
    if done < shown.text.len() || shown.text.is_empty() {
        job.append(&shown.text[done..], 0.0, format(look.text, false));
    }
    painter.layout_job(job)
}

/// The wavy line below a misspelled word.
fn paint_wave(painter: &Painter, x: Range<f32>, y: f32, color: Color32) {
    const STEP: f32 = 2.0;
    let count = ((x.end - x.start) / STEP).ceil().clamp(1.0, 500.0) as usize;
    let points = (0..=count)
        .map(|index| {
            let up = if index % 2 == 0 { 0.0 } else { STEP };
            pos2((x.start + index as f32 * STEP).min(x.end), y - up)
        })
        .collect();
    painter.add(egui::Shape::line(points, Stroke::new(1.0, color)));
}

/// The area to the left of the text. The parts are distances from its left edge.
struct Gutter {
    width: f32,
    marks: Range<f32>,
    /// The right edge of the numbers.
    numbers: Option<f32>,
    fold: Range<f32>,
    change: f32,
}

impl Gutter {
    fn new(editor: &Editor, look: &Look, column: f32) -> Self {
        let mut x = 6.0;
        // Bookmarks are behind the numbers, and need room of their own only without them.
        let has_marks = !look.line_numbers && editor.has_bookmarks();
        let marks = x..x + if has_marks { 12.0 } else { 0.0 };
        x = marks.end;
        let numbers = look.line_numbers.then(|| {
            let digits = editor.buffer().line_count().ilog10() + 1;
            x += column * digits.max(2) as f32;
            x
        });
        let fold = x..x + if look.fold_marks { 16.0 } else { 0.0 };
        x = fold.end;
        let change = x + 1.0;
        Self {
            width: x + if look.change_marks { 8.0 } else { 4.0 },
            marks,
            numbers,
            fold,
            change,
        }
    }

    #[expect(clippy::too_many_arguments, reason = "one step of the frame")]
    fn paint(
        &self,
        editor: &Editor,
        ui: &Ui,
        painter: &Painter,
        look: &Look,
        sizes: Sizes,
        lines: &[Line],
        head_line: usize,
    ) {
        let left = painter.clip_rect().min.x;
        let pointer = ui.input(|input| input.pointer.latest_pos());
        let is_near = pointer
            .is_some_and(|pos| painter.clip_rect().contains(pos) && pos.x < sizes.text.min.x);
        for line in lines {
            let middle = line.y + sizes.row / 2.0;
            if look.change_marks
                && let Some(saved) = editor.changed_lines.state(line.line)
            {
                let area =
                    Rect::from_min_size(pos2(left + self.change, line.y), vec2(2.0, sizes.row));
                let color = if saved { look.saved } else { look.changed };
                painter.rect_filled(area, 0.0, color);
            }
            if line.index != 0 {
                continue;
            }
            let has_bookmark = editor.bookmarks.has(line.line);
            if has_bookmark && self.numbers.is_none() {
                let center = pos2(
                    left + (self.marks.start + self.marks.end) / 2.0 - 1.0,
                    middle,
                );
                painter.circle_filled(center, 3.5, look.accent);
            }
            if let Some(right) = self.numbers {
                let color = if has_bookmark {
                    let digits = ((line.line + 1).ilog10() + 1) as f32;
                    let area = Rect::from_min_max(
                        pos2(left + right - digits * sizes.column - 3.0, line.y + 1.0),
                        pos2(left + right + 3.0, line.y + sizes.row - 1.0),
                    );
                    painter.rect_filled(area, 3.0, look.accent);
                    look.on_accent
                } else if line.line == head_line {
                    look.gutter_current
                } else {
                    look.gutter_text
                };
                let number = (line.line + 1).to_string();
                let number = painter.layout_no_wrap(number, look.font.clone(), color);
                let origin = pos2(left + right - number.size().x, line.y + sizes.above);
                paint_text(painter, look, origin, &number, color, false);
            }
            // Arrows appear only near the mouse, except at folded blocks.
            let is_folded = editor.folds.is_folded(line.line);
            if look.fold_marks
                && (is_folded
                    || is_near
                        && folding::starts_block(
                            editor.buffer(),
                            line.line,
                            editor.options.tab_width,
                        ))
            {
                let center = pos2(left + (self.fold.start + self.fold.end) / 2.0, middle);
                let points = if is_folded {
                    [vec2(-1.5, -3.5), vec2(2.0, 0.0), vec2(-1.5, 3.5)]
                } else {
                    [vec2(-3.5, -1.5), vec2(0.0, 2.0), vec2(3.5, -1.5)]
                };
                let points = points.map(|offset| center + offset).to_vec();
                let color = if is_folded {
                    look.gutter_current
                } else {
                    look.gutter_text
                };
                painter.add(egui::Shape::line(points, Stroke::new(1.2, color)));
            }
        }
    }
}
