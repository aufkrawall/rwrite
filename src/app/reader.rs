//! The preview: shows Markdown and HTML as they are meant. It takes the place of the text.

use std::{ops::Range, path::PathBuf, sync::Arc};

use egui::{
    Color32, Event, FontFamily, FontId, Galley, Key, Painter, Rect, Sense, Stroke, Ui, Vec2, pos2,
    text::{CCursor, LayoutJob, TextFormat, TextWrapping},
    text_selection::{CCursorRange, visuals::paint_text_selection},
    vec2,
};

use super::{App, Target, menus::MenuKind, menus::OpenMenu};
use crate::{
    actions::Action,
    i18n::text,
    markup::{self, Align, Block, Line, html, markdown},
    platform::Command,
    syntax::{Language, Languages, State, Style},
    ui::{
        icons::{self, Icon},
        menu::Entry,
        scroll::{SCROLL_BAR, ScrollBar},
        theme::{RADIUS, Theme, bold},
        widgets,
    },
};

/// Larger texts would take too long at every change of the window's width.
const LARGEST: usize = 1 << 20;
/// Lines that are longer are hard to read.
const WIDEST: f32 = 860.0;

/// What the layout depends on.
#[derive(Clone, PartialEq)]
struct Key_ {
    version: u64,
    is_html: bool,
    width: f32,
    size: f32,
    scale: f32,
    /// The colors.
    text: Color32,
    background: Color32,
    link: Color32,
}

#[derive(Default)]
pub struct Reader {
    key: Option<Key_>,
    blocks: Vec<Block>,
    page: Page,
    offset: f32,
    /// Where to begin, as a part of the whole. Known before the height is.
    start: Option<f32>,
    /// Where the selection began and where it ends: the number of a text and of a character.
    selection: Option<(Place, Place)>,
    /// The mouse was pressed here and has not moved.
    pressed: Option<Place>,
}

type Place = (usize, usize);

#[derive(Default)]
struct Page {
    texts: Vec<Text>,
    shapes: Vec<Shape>,
    /// The numbers of lists, which are not a part of the text.
    numbers: Vec<(Arc<Galley>, Vec2)>,
    /// The names and the places of the headings.
    anchors: Vec<(String, f32)>,
    height: f32,
}

struct Text {
    galley: Arc<Galley>,
    /// From the corner of the page.
    corner: Vec2,
    /// The characters with an address.
    links: Vec<(Range<usize>, String)>,
    /// What stands before it when it is copied, such as a line break.
    before: String,
}

impl Text {
    fn rect(&self) -> Rect {
        Rect::from_min_size(self.corner.to_pos2(), self.galley.size())
    }
}

enum Shape {
    Fill(Rect, Color32),
    Line(Rect, Color32),
    Point(Rect, Color32),
    Mark(Rect, bool),
}

impl Shape {
    fn rect(&self) -> Rect {
        match self {
            Self::Fill(rect, _)
            | Self::Line(rect, _)
            | Self::Point(rect, _)
            | Self::Mark(rect, _) => *rect,
        }
    }
}

impl Reader {
    /// `start` is how far the text was scrolled, from 0 to 1.
    pub fn new(start: f32) -> Self {
        Self {
            start: Some(start),
            ..Self::default()
        }
    }

    pub fn select_all(&mut self) {
        if let Some(last) = self.page.texts.len().checked_sub(1) {
            let end = self.page.texts[last].galley.end().index.0;
            self.selection = Some(((0, 0), (last, end)));
        }
    }

    fn sorted_selection(&self) -> Option<(Place, Place)> {
        let (a, b) = self.selection?;
        (a != b).then(|| (a.min(b), a.max(b)))
    }

    /// Where the middle of a text is in the window.
    #[cfg(test)]
    pub fn find(&self, wanted: &str) -> Option<Vec2> {
        let text = self
            .page
            .texts
            .iter()
            .find(|text| text.galley.text() == wanted)?;
        Some(text.rect().center().to_vec2() - vec2(0.0, self.offset))
    }

    pub fn has_selection(&self) -> bool {
        self.sorted_selection().is_some()
    }

    /// The selected part of a text.
    fn selected(&self, index: usize) -> Option<Range<usize>> {
        let (first, last) = self.sorted_selection()?;
        if !(first.0..=last.0).contains(&index) {
            return None;
        }
        let end = self.page.texts[index].galley.end().index.0;
        let from = if index == first.0 { first.1 } else { 0 };
        let to = if index == last.0 { last.1 } else { end };
        Some(from.min(end)..to.min(end))
    }

    pub fn selected_text(&self) -> String {
        let Some((first, last)) = self.sorted_selection() else {
            return String::new();
        };
        let mut result = String::new();
        for index in first.0..=last.0 {
            let part = &self.page.texts[index];
            if index != first.0 {
                result.push_str(&part.before);
            }
            let range = self.selected(index).unwrap_or_default();
            let chars = part.galley.text().chars();
            result.extend(chars.skip(range.start).take(range.len()));
        }
        result
    }

    /// The character that is closest to a position on the page.
    fn place_at(&self, pos: Vec2) -> Option<Place> {
        let distance = |text: &Text| {
            let rect = text.rect();
            let y = (rect.min.y - pos.y).max(pos.y - rect.max.y).max(0.0);
            let x = (rect.min.x - pos.x).max(pos.x - rect.max.x).max(0.0);
            // The line counts more than the column.
            (y * 1000.0 + x) as i64
        };
        // Texts follow each other from top to bottom, so only some around the position count.
        let next = self
            .page
            .texts
            .partition_point(|text| text.corner.y <= pos.y);
        let near = next.saturating_sub(40)..(next + 2).min(self.page.texts.len());
        let index = near.min_by_key(|index| distance(&self.page.texts[*index]))?;
        let text = &self.page.texts[index];
        let cursor = text.galley.cursor_from_pos(pos - text.corner);
        Some((index, cursor.index.0))
    }

    fn link_at(&self, pos: Vec2) -> Option<&str> {
        let place = self.place_at(pos)?;
        let text = &self.page.texts[place.0];
        if !text.rect().contains(pos.to_pos2()) {
            return None;
        }
        // The cursor is between two characters, so look which one the mouse is over.
        let next = text.galley.pos_from_cursor(CCursor::new(place.1));
        let index = if pos.x - text.corner.x < next.center().x {
            place.1.checked_sub(1)?
        } else {
            place.1
        };
        let link = text.links.iter().find(|(range, _)| range.contains(&index));
        link.map(|(_, address)| address.as_str())
    }

    fn select_word(&mut self, place: Place) {
        let chars: Vec<char> = self.page.texts[place.0].galley.text().chars().collect();
        let is_word = |index: usize| chars.get(index).is_some_and(|char| char.is_alphanumeric());
        let mut range = place.1..place.1;
        while 0 < range.start && is_word(range.start - 1) {
            range.start -= 1;
        }
        while is_word(range.end) {
            range.end += 1;
        }
        self.selection = Some(((place.0, range.start), (place.0, range.end)));
    }
}

/// For code within other text, whose letters usually look larger.
fn code_font(size: f32) -> FontId {
    FontId::new(size * 0.92, FontFamily::Monospace)
}

/// Puts the blocks below each other.
struct Layout<'a> {
    painter: &'a Painter,
    theme: &'a Theme,
    languages: &'a Languages,
    size: f32,
    link: Color32,
    page: Page,
    y: f32,
    /// For the next text.
    before: String,
}

impl Layout<'_> {
    fn style(&self, style: Style) -> Color32 {
        let styles = &self.theme.editor.styles;
        styles
            .get(&style)
            .copied()
            .unwrap_or(self.theme.editor.text)
    }

    /// `is_bold` is for headings.
    fn job(
        &self,
        line: &Line,
        size: f32,
        is_bold: bool,
    ) -> (LayoutJob, Vec<(Range<usize>, String)>) {
        let mut job = LayoutJob::default();
        let mut links: Vec<(Range<usize>, String)> = Vec::new();
        let mut count = 0;
        let text = self.theme.editor.text;
        let height = (size * 1.5).round();
        let code_height = self.code_height(size, height);
        for span in line {
            let style = &span.style;
            let font = if style.code {
                code_font(size)
            } else if style.bold || is_bold {
                FontId::new(size, bold())
            } else {
                FontId::new(size, FontFamily::Proportional)
            };
            // A picture is only named, because nothing is loaded.
            let address = style.link.as_ref().or(style.image.as_ref());
            let color = if address.is_some() { self.link } else { text };
            let line_below = Stroke::new(widgets::thin(self.painter), color);
            let format = TextFormat {
                font_id: font,
                color,
                italics: style.italic || style.image.is_some(),
                underline: if address.is_some() {
                    line_below
                } else {
                    Stroke::NONE
                },
                strikethrough: if style.strike {
                    line_below
                } else {
                    Stroke::NONE
                },
                background: if style.code {
                    self.theme.editor.occurrence
                } else {
                    Color32::TRANSPARENT
                },
                line_height: Some(if style.code { code_height } else { height }),
                valign: egui::Align::BOTTOM,
                ..TextFormat::default()
            };
            job.append(&span.text, 0.0, format);
            let length = span.text.chars().count();
            if let Some(address) = address {
                links.push((count..count + length, address.clone()));
            }
            count += length;
        }
        (job, links)
    }

    /// egui puts smaller letters in the middle of a row or at one of its edges. With this height of
    /// the row for code, its letters stand on the same line as those of the other text.
    fn code_height(&self, size: f32, height: f32) -> f32 {
        let measure = |font: FontId| {
            let galley = self
                .painter
                .layout_no_wrap("x".to_owned(), font, Color32::PLACEHOLDER);
            let glyph = galley.rows.first().and_then(|row| row.glyphs.first());
            glyph.map_or((0.0, 0.0), |glyph| (glyph.font_ascent, glyph.font_height))
        };
        let text = measure(FontId::new(size, FontFamily::Proportional));
        let code = measure(code_font(size));
        height + 2.0 * (code.0 - text.0) + text.1 - code.1
    }

    fn add(&mut self, mut job: LayoutJob, links: Vec<(Range<usize>, String)>, x: f32, width: f32) {
        job.wrap = TextWrapping::wrap_at_width(width.max(self.size * 4.0));
        let galley = self.painter.layout_job(job);
        let height = galley.size().y;
        self.page.texts.push(Text {
            galley,
            corner: vec2(x, self.y),
            links,
            before: std::mem::take(&mut self.before),
        });
        self.y += height;
    }

    fn gap(&mut self, part: f32) {
        self.y = (self.y + self.size * part).round();
    }

    fn blocks(&mut self, blocks: &[Block], x: f32, width: f32, is_tight: bool) {
        for (index, block) in blocks.iter().enumerate() {
            if index != 0 {
                let is_heading = matches!(block, Block::Heading(..));
                self.gap(match (is_tight, is_heading) {
                    (true, _) => 0.25,
                    (_, true) => 1.4,
                    _ => 0.8,
                });
                self.before = if is_tight { "\n" } else { "\n\n" }.to_owned();
            }
            self.block(block, x, width);
        }
    }

    fn block(&mut self, block: &Block, x: f32, width: f32) {
        let thin = widgets::thin(self.painter);
        let divider = self.theme.divider;
        match block {
            Block::Heading(level, line) => {
                let factor = [2.0, 1.55, 1.3, 1.12, 1.0, 0.9][usize::from(*level).clamp(1, 6) - 1];
                let anchor = markdown::anchor(line);
                let count = self
                    .page
                    .anchors
                    .iter()
                    .filter(|(name, _)| *name == anchor)
                    .count();
                let anchor = if count == 0 {
                    anchor
                } else {
                    format!("{anchor}-{count}")
                };
                self.page.anchors.push((anchor, self.y));
                let (job, links) = self.job(line, (self.size * factor).round(), true);
                self.add(job, links, x, width);
                if *level < 3 {
                    self.gap(0.25);
                    let rect = Rect::from_min_size(pos2(x, self.y), vec2(width, thin));
                    self.page.shapes.push(Shape::Fill(rect, divider));
                }
            }
            Block::Paragraph(line) => {
                let (job, links) = self.job(line, self.size, false);
                self.add(job, links, x, width);
            }
            Block::Code { language, text } => {
                let margin = (self.size * 0.75).round();
                let start = self.y;
                self.y += margin;
                let place = self.page.shapes.len();
                let job = self.code(language, text);
                self.add(job, Vec::new(), x + margin, width - 2.0 * margin);
                self.y += margin;
                let rect = Rect::from_min_max(pos2(x, start), pos2(x + width, self.y));
                let fill = self.theme.editor.current_line;
                self.page.shapes.insert(place, Shape::Fill(rect, fill));
                self.page.shapes.push(Shape::Line(rect, divider));
            }
            Block::Quote(blocks) => {
                let start = self.y;
                let indent = (self.size * 1.2).round();
                self.blocks(blocks, x + indent, width - indent, false);
                let bar = Rect::from_min_max(pos2(x, start), pos2(x + 3.0, self.y));
                let color = self.theme.editor.gutter;
                self.page.shapes.push(Shape::Fill(bar, color));
            }
            Block::List { start, items } => {
                // As wide as the longest number needs.
                let last = start.map(|start| start.saturating_add(items.len() as u32));
                let digits = last.map_or(1, |last| last.to_string().len());
                let indent = (self.size * (1.2 + 0.6 * digits as f32)).round();
                let is_tight = items.iter().all(|item| {
                    let mut others = item.blocks.iter().skip(1);
                    others.all(|block| matches!(block, Block::List { .. }))
                });
                for (index, item) in (0u32..).zip(items) {
                    if index != 0 {
                        self.gap(if is_tight { 0.2 } else { 0.8 });
                        self.before = "\n".to_owned();
                    }
                    let mark = match (item.done, start) {
                        (Some(true), _) => "[x] ".to_owned(),
                        (Some(false), _) => "[ ] ".to_owned(),
                        (None, Some(start)) => format!("{}. ", start.saturating_add(index)),
                        (None, None) => "• ".to_owned(),
                    };
                    self.mark(item.done, *start, index, x + indent);
                    self.before.push_str(&mark);
                    let begin = self.y;
                    self.blocks(&item.blocks, x + indent, width - indent, is_tight);
                    // An empty item still has a mark.
                    self.y = self.y.max(begin + self.size * 1.5);
                }
            }
            Block::Table { align, rows } => self.table(align, rows, x, width),
            Block::Rule => {
                self.gap(0.4);
                let rect = Rect::from_min_size(pos2(x, self.y), vec2(width, 2.0 * thin));
                self.page.shapes.push(Shape::Fill(rect, divider));
                self.gap(0.5);
            }
        }
    }

    /// The point, the number or the box of an item, which ends before `right`.
    fn mark(&mut self, done: Option<bool>, start: Option<u32>, index: u32, right: f32) {
        let height = (self.size * 1.5).round();
        let middle = self.y + height / 2.0;
        if let Some(done) = done {
            let side = self.size.round();
            let center = pos2(right - self.size * 0.4 - side / 2.0, middle);
            let rect = Rect::from_center_size(center, Vec2::splat(side));
            self.page.shapes.push(Shape::Mark(rect, done));
            return;
        }
        match start {
            None => {
                let radius = (self.size * 0.17).max(1.5);
                let center = pos2(right - self.size * 0.8, middle);
                let rect = Rect::from_center_size(center, Vec2::splat(2.0 * radius));
                self.page
                    .shapes
                    .push(Shape::Point(rect, self.theme.editor.text));
            }
            Some(start) => {
                let number = format!("{}.", start.saturating_add(index));
                let font = FontId::new(self.size, FontFamily::Proportional);
                let color = self.theme.editor.text;
                let galley = self.painter.layout_no_wrap(number, font, color);
                let size = galley.size();
                self.page.numbers.push((
                    galley,
                    vec2(right - self.size * 0.45 - size.x, middle - size.y / 2.0),
                ));
            }
        }
    }

    fn table(&mut self, align: &[Align], rows: &[Vec<Line>], x: f32, width: f32) {
        let padding = vec2((self.size * 0.6).round(), (self.size * 0.3).round());
        let thin = widgets::thin(self.painter);
        // How wide the columns would like to be, and how wide their longest word is.
        let mut wanted = vec![self.size; align.len()];
        let mut least = vec![self.size; align.len()];
        for (row, cells) in rows.iter().enumerate() {
            for (column, cell) in cells.iter().enumerate().take(align.len()) {
                let (job, _) = self.job(cell, self.size, row == 0);
                let size = self.painter.layout_job(job).size().x.ceil() + 1.0;
                wanted[column] = wanted[column].max(size);
                let text = markup::plain(cell);
                let words = text.split_whitespace().map(|word| word.chars().count());
                let word = words.max().unwrap_or(0) as f32 * self.size * 0.6;
                least[column] = least[column].max(word.min(size).min(width / 3.0));
            }
        }
        let free = (width - padding.x * 2.0 * align.len() as f32).max(self.size);
        let sum: f32 = wanted.iter().sum();
        if free < sum {
            // Wide columns give more of their width, but none gets narrower than a word.
            let least_sum: f32 = least.iter().sum();
            let part = ((free - least_sum) / (sum - least_sum).max(1.0)).max(0.0);
            let shrink = (free / least_sum).min(1.0);
            for (wanted, least) in wanted.iter_mut().zip(&least) {
                *wanted = ((least * shrink) + (*wanted - least) * part).max(self.size);
            }
        }
        let total = wanted.iter().sum::<f32>() + padding.x * 2.0 * align.len() as f32;
        let before = std::mem::take(&mut self.before);
        let top = self.y;
        for (row, cells) in rows.iter().enumerate() {
            let start = self.y;
            let mut end = start + self.size * 1.5 + 2.0 * padding.y;
            let mut left = x;
            let place = self.page.shapes.len();
            for (column, cell) in cells.iter().enumerate().take(align.len()) {
                self.y = start + padding.y;
                self.before = match (row, column) {
                    (0, 0) => before.clone(),
                    (_, 0) => "\n".to_owned(),
                    _ => "\t".to_owned(),
                };
                let (job, links) = self.job(cell, self.size, row == 0);
                self.add(job, links, left + padding.x, wanted[column] + 1.0);
                if let Some(text) = self.page.texts.last_mut() {
                    let rest = (wanted[column] - text.galley.size().x).max(0.0);
                    text.corner.x += match align[column] {
                        Align::Left => 0.0,
                        Align::Center => (rest / 2.0).round(),
                        Align::Right => rest.round(),
                    };
                }
                end = end.max(self.y + padding.y);
                left += wanted[column] + 2.0 * padding.x;
            }
            self.y = end.round();
            if row == 0 {
                let rect = Rect::from_min_max(pos2(x, start), pos2(x + total, self.y));
                let fill = Shape::Fill(rect, self.theme.editor.current_line);
                self.page.shapes.insert(place, fill);
            }
            let line = Rect::from_min_size(pos2(x, self.y), vec2(total, thin));
            self.page
                .shapes
                .push(Shape::Fill(line, self.theme.editor.faint));
        }
        let first = Rect::from_min_size(pos2(x, top), vec2(total, thin));
        let color = self.theme.editor.faint;
        self.page.shapes.push(Shape::Fill(first, color));
        let mut left = x;
        for column in std::iter::once(None).chain(wanted.iter().map(Some)) {
            left += column.map_or(0.0, |width| width + 2.0 * padding.x);
            let line = Rect::from_min_max(pos2(left, top), pos2(left + thin, self.y + thin));
            self.page.shapes.push(Shape::Fill(line, color));
        }
    }

    fn code(&self, language: &str, text: &str) -> LayoutJob {
        let mut job = LayoutJob::default();
        let format = |color| TextFormat {
            font_id: FontId::new((self.size * 0.95).round(), FontFamily::Monospace),
            color,
            line_height: Some((self.size * 1.35).round()),
            ..TextFormat::default()
        };
        let plain = self.theme.editor.text;
        let language = self.language(language);
        let mut state = State::default();
        let mut spans = Vec::new();
        for (index, line) in text.split('\n').enumerate() {
            if index != 0 {
                job.append("\n", 0.0, format(plain));
            }
            let line = line.replace('\t', "    ");
            spans.clear();
            if let Some(language) = &language {
                state = language.highlight(&line, state, &mut spans);
            }
            let mut at = 0;
            for span in &spans {
                let range = span.range.start.max(at)..span.range.end.max(at);
                job.append(&line[at..range.start], 0.0, format(plain));
                job.append(&line[range.clone()], 0.0, format(self.style(span.style)));
                at = range.end;
            }
            job.append(&line[at..], 0.0, format(plain));
        }
        job
    }

    /// The name can be that of the language or the end of its files.
    fn language(&self, name: &str) -> Option<Arc<Language>> {
        if name.is_empty() {
            return None;
        }
        let file = PathBuf::from(format!("code.{name}"));
        let name = match name.to_ascii_lowercase().as_str() {
            "bash" | "console" | "zsh" => "Shell",
            "csharp" => "C#",
            "cpp" => "C++",
            "golang" => "Go",
            _ => name,
        };
        self.languages
            .by_name(name)
            .or_else(|| self.languages.detect(Some(&file), ""))
    }
}

impl App {
    fn is_html(&self) -> bool {
        let language = self.tab().editor.language();
        language.is_some_and(|language| language.name == "HTML")
    }

    /// Texts of programs have no other look than their own.
    pub(super) fn has_preview(&self) -> bool {
        let tab = self.tab();
        let language = tab.editor.language();
        let is_known = language.is_none_or(|l| l.name == "HTML" || l.is_prose());
        tab.loading.is_none() && (tab.reader.is_some() || is_known && !tab.is_protected())
    }

    pub(super) fn toggle_preview(&mut self) {
        let tab = self.tab_mut();
        if tab.reader.take().is_some() {
            return;
        }
        let buffer = tab.editor.buffer();
        if LARGEST < buffer.len() {
            self.show_message(text().preview_too_large);
            return;
        }
        let start = tab.editor.view.top_line() as f32 / buffer.line_count() as f32;
        tab.reader = Some(Box::new(Reader::new(start)));
        self.find.close();
        self.completion = None;
    }

    pub(super) fn reader_ui(&mut self, ui: &mut Ui, rect: Rect) {
        let active = self.active;
        let Some(mut reader) = self.tabs[active].reader.take() else {
            return;
        };
        let tab_id = self.tabs[active].id;
        let id = ui.scope_id().with(("reader", tab_id));
        self.editor_id = Some(id);
        let response = ui.interact(rect, id, Sense::click_and_drag());
        let painter = ui.painter_at(rect);
        let is_free = self.menu.is_none() && self.dialog.is_none() && self.page.is_none();
        let focus = ui.memory(egui::Memory::focused);
        if is_free && (self.focus_editor || focus.is_none()) {
            ui.memory_mut(|memory| memory.request_focus(id));
            self.focus_editor = false;
        }

        // The layout.
        let size = self.look.font.size;
        let view = rect.with_max_x(rect.max.x - SCROLL_BAR);
        let margin = (view.width() * 0.05).clamp(12.0, 48.0);
        let width = (view.width() - 2.0 * margin).clamp(60.0, WIDEST * (size / 16.0).max(1.0));
        // In whole pixels, so that all letters are sharp.
        let scale = ui.pixels_per_point();
        let snap = |value: f32| (value * scale).round() / scale;
        let left = snap(view.min.x + ((view.width() - width) / 2.0).max(margin));
        let link = self.theme.editor.styles.get(&Style::Link).copied();
        let link = link.unwrap_or(self.theme.info);
        let key = Key_ {
            version: self.tabs[active].editor.document.version(),
            is_html: self.is_html(),
            width,
            size,
            scale,
            text: self.theme.editor.text,
            background: self.theme.content,
            link,
        };
        if reader.key.as_ref() != Some(&key) {
            let is_same_text = reader
                .key
                .as_ref()
                .is_some_and(|old| (old.version, old.is_html) == (key.version, key.is_html));
            if !is_same_text {
                let source = self.tabs[active].editor.buffer().to_string();
                reader.blocks = if key.is_html {
                    html::read(&source)
                } else {
                    markdown::read(&source)
                };
                reader.selection = None;
            }
            let part = reader.offset / reader.page.height.max(1.0);
            let mut layout = Layout {
                painter: &painter,
                theme: &self.theme,
                languages: self.languages(),
                size,
                link,
                page: Page::default(),
                y: size.round(),
                before: String::new(),
            };
            layout.blocks(&reader.blocks, 0.0, width, false);
            layout.page.height = layout.y + 2.0 * size;
            reader.page = layout.page;
            // The same place stays at the top.
            if let Some(start) = reader.start.take() {
                reader.offset = start * reader.page.height;
            } else if is_same_text {
                reader.offset = part * reader.page.height;
            }
            reader.key = Some(key);
        }

        // Scrolling.
        let hidden = (reader.page.height - view.height()).max(0.0);
        if response.contains_pointer() || response.hovered() {
            let (wheel, zoom) = ui.input(|input| {
                (
                    input.smooth_scroll_delta().y,
                    input.events.iter().any(|event| {
                        matches!(event, Event::MouseWheel { modifiers, .. } if modifiers.command)
                    }),
                )
            });
            if zoom {
                let up = ui.input(|input| {
                    input.events.iter().any(
                        |event| matches!(event, Event::MouseWheel { delta, .. } if 0.0 < delta.y),
                    )
                });
                self.zoom(Some(if up { 1 } else { -1 }));
                ui.ctx().request_repaint();
            } else {
                reader.offset -= wheel;
            }
        }
        let mut keep = true;
        if ui.memory(|memory| memory.has_focus(id)) {
            let filter = egui::EventFilter {
                tab: true,
                horizontal_arrows: true,
                vertical_arrows: true,
                escape: true,
            };
            ui.memory_mut(|memory| memory.set_focus_lock_filter(id, filter));
            let page = (view.height() - 2.0 * size).max(size);
            for event in ui.input(|input| input.filtered_events(&filter)) {
                match event {
                    Event::Copy | Event::Cut if reader.has_selection() => {
                        ui.ctx().copy_text(reader.selected_text());
                    }
                    Event::Key {
                        key,
                        pressed: true,
                        modifiers,
                        ..
                    } if !modifiers.alt => match key {
                        Key::ArrowDown => reader.offset += 3.0 * size,
                        Key::ArrowUp => reader.offset -= 3.0 * size,
                        Key::PageDown => reader.offset += page,
                        Key::PageUp => reader.offset -= page,
                        Key::Space if modifiers.shift => reader.offset -= page,
                        Key::Space => reader.offset += page,
                        Key::Home => reader.offset = 0.0,
                        Key::End => reader.offset = hidden,
                        Key::Escape => keep = false,
                        _ => {}
                    },
                    _ => {}
                }
            }
        }

        // The mouse.
        let mut open = None;
        let origin = |offset: f32| vec2(left, snap(rect.min.y - offset));
        let pointer = ui.input(|input| input.pointer.latest_pos());
        let on_page = pointer.map(|pos| pos.to_vec2() - origin(reader.offset));
        if let Some(pos) = on_page
            && view.contains(pointer.unwrap_or_default())
        {
            let link = reader.link_at(pos).map(str::to_owned);
            if response.hovered() {
                let icon = if link.is_some() {
                    egui::CursorIcon::PointingHand
                } else {
                    egui::CursorIcon::Text
                };
                ui.ctx().set_cursor_icon(icon);
            }
            if response.double_clicked() && link.is_none() {
                if let Some(place) = reader.place_at(pos) {
                    reader.select_word(place);
                }
            } else if response.clicked() {
                open = link;
            }
        }
        if response.is_pointer_button_down_on()
            && ui.input(|input| input.pointer.primary_pressed())
            && let Some(place) = on_page.and_then(|pos| reader.place_at(pos))
        {
            let shift = ui.input(|input| input.modifiers.shift);
            let anchor = reader.selection.filter(|_| shift).map(|(anchor, _)| anchor);
            reader.selection = Some((anchor.unwrap_or(place), place));
            reader.pressed = Some(place);
        } else if response.dragged_by(egui::PointerButton::Primary)
            && reader.pressed.is_some()
            && let Some(pos) = pointer
        {
            // Beyond the edge, the page follows.
            let beyond = (pos.y - view.max.y).max(0.0) + (pos.y - view.min.y).min(0.0);
            if beyond != 0.0 {
                reader.offset = (reader.offset + beyond * 0.3).clamp(0.0, hidden);
                ui.ctx().request_repaint();
            }
            let place = reader.place_at(pos.to_vec2() - origin(reader.offset));
            if let (Some((_, head)), Some(place)) = (&mut reader.selection, place) {
                *head = place;
            }
        } else if !ui.input(|input| input.pointer.primary_down()) {
            reader.pressed = None;
        }

        if let Some(address) = &open {
            if let Some(name) = address.strip_prefix('#') {
                let name = decode_percent(name).to_lowercase();
                let anchor = reader.page.anchors.iter().find(|(other, _)| *other == name);
                if let Some((_, y)) = anchor {
                    reader.offset = y - size * 0.5;
                }
            } else {
                self.open_link(address);
            }
        }
        reader.offset = reader.offset.clamp(0.0, hidden);

        // The picture.
        let corner = origin(reader.offset);
        let visible = view.translate(-corner);
        let theme = &self.theme;
        for shape in &reader.page.shapes {
            if !shape.rect().intersects(visible) {
                continue;
            }
            match shape {
                Shape::Fill(rect, color) => {
                    painter.rect_filled(rect.translate(corner), 0.0, *color);
                }
                Shape::Point(rect, color) => {
                    let center = rect.center() + corner;
                    painter.circle_filled(center, rect.width() / 2.0, *color);
                }
                Shape::Line(rect, color) => {
                    let rect = rect.translate(corner);
                    widgets::outlined(&painter, rect, RADIUS, Color32::TRANSPARENT, *color);
                }
                Shape::Mark(rect, done) => {
                    let rect = rect.translate(corner);
                    if *done {
                        painter.rect_filled(rect, RADIUS / 1.5, theme.accent);
                        let size = rect.width() * 0.7;
                        icons::paint(&painter, rect, Icon::Check, size, theme.on_accent);
                    } else {
                        let color = theme.editor.gutter;
                        widgets::outlined(
                            &painter,
                            rect,
                            RADIUS / 1.5,
                            Color32::TRANSPARENT,
                            color,
                        );
                    }
                }
            }
        }
        for (galley, place) in &reader.page.numbers {
            let place = (corner + *place).to_pos2();
            if view
                .y_range()
                .intersects(egui::Rangef::new(place.y, place.y + galley.size().y))
            {
                let place = pos2(snap(place.x), snap(place.y));
                painter.galley(place, Arc::clone(galley), theme.editor.text);
            }
        }
        for (index, part) in reader.page.texts.iter().enumerate() {
            if !part.rect().intersects(visible) {
                continue;
            }
            let mut galley = Arc::clone(&part.galley);
            if let Some(range) = reader.selected(index) {
                let range = CCursorRange::two(CCursor::new(range.start), CCursor::new(range.end));
                paint_text_selection(&mut galley, ui.visuals(), &range, None);
            }
            let place = (corner + part.corner).to_pos2();
            painter.galley(
                pos2(snap(place.x), snap(place.y)),
                galley,
                theme.editor.text,
            );
        }
        if 0.5 < hidden {
            let bar = ScrollBar {
                id: id.with("bar"),
                track: rect.with_min_x(view.max.x),
                horizontal: false,
                size: view.height() / reader.page.height,
                position: reader.offset / hidden,
            };
            if let Some(position) = bar.paint(ui, ui.painter(), theme.editor.scroll) {
                reader.offset = position * hidden;
                ui.ctx().request_repaint();
            }
        }

        let menu = response.interact_pointer_pos();
        let menu = menu.filter(|_| response.secondary_clicked());
        // Opening a file may have added a tab before this one.
        if let Some(tab) = self.by_id(tab_id).filter(|_| keep) {
            tab.reader = Some(reader);
        } else {
            self.focus_editor = true;
            ui.ctx().request_repaint();
        }
        if let Some(pos) = menu {
            let mut entries = self.list(&[Action::Copy, Action::SelectAll]);
            entries.push(Entry::Separator);
            entries.extend(self.list(&[Action::Preview]));
            let anchor = Rect::from_min_size(pos, Vec2::ZERO);
            self.menu = Some(OpenMenu::new(MenuKind::Context, anchor, entries, false));
        }
    }

    fn open_link(&mut self, address: &str) {
        if markup::is_web_address(address) || address.to_ascii_lowercase().starts_with("mailto:") {
            self.commands.push(Command::OpenUrl(address.to_owned()));
            return;
        }
        // Another file of the same project. Addresses that lead to other computers are left alone.
        let name = address.split(['#', '?']).next().unwrap_or_default();
        let name = decode_percent(name);
        let is_inside = !name.is_empty() && !name.contains(':') && !name.starts_with(['/', '\\']);
        let folder = self.tab().path.as_ref().and_then(|path| path.parent());
        let file = folder.map(|folder| folder.join(&name));
        match file.filter(|file| is_inside && file.is_file()) {
            Some(file) => self.open_file(&file, Target::Start, None),
            None => self.show_message(text().link_leads_nowhere),
        }
    }
}

/// `%20` and others.
fn decode_percent(text: &str) -> String {
    let bytes = text.as_bytes();
    let mut result = Vec::with_capacity(bytes.len());
    let mut at = 0;
    while at < bytes.len() {
        let code = text.get(at + 1..at + 3).filter(|_| bytes[at] == b'%');
        if let Some(byte) = code.and_then(|code| u8::from_str_radix(code, 16).ok()) {
            result.push(byte);
            at += 3;
        } else {
            result.push(bytes[at]);
            at += 1;
        }
    }
    String::from_utf8_lossy(&result).into_owned()
}
