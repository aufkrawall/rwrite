//! A small picture of the whole text that is also the scroll bar.
//!
//! The picture always covers all lines. If there are more of them than pixels, some are left out,
//! so its cost depends on the height of the window and not on the length of the text. It is made
//! in small steps between frames, and stays as it is until something in it changes.

use std::{
    collections::HashMap,
    ops::Range,
    sync::Arc,
    time::{Duration, Instant},
};

use egui::{
    Color32, ColorImage, Id, Painter, Rect, Shape, Stroke, StrokeKind, TextureHandle,
    TextureOptions, Ui, pos2, vec2,
};

use super::{folding::Folds, layout::columns, view::Look};
use crate::{
    syntax::{Highlighter, Span, Style},
    text::buffer::Buffer,
    ui::{
        scroll::{Scrolled, Thumb},
        theme::{MINIMAP, MINIMAP_LINE, MINIMAP_MARGIN},
    },
};

/// How much of a frame may be spent on the picture.
const STEP: Duration = Duration::from_millis(3);
/// Without word wrap, what is further to the right is not shown.
const COLUMNS: usize = 120;
/// Behind this many bytes, a line is not shown.
const MAX_LINE: usize = 20_000;
/// In longer texts, a line counts as one row even if it is wrapped, because looking at all lines
/// after each change would take too long.
const MAX_WRAPPED: (usize, usize) = (10_000, 1_000_000);
/// In longer texts, only the lines that were visible have exact colors.
const MAX_COLORED: usize = 50_000;
/// How strong the text is, compared with that of the editor.
const STRENGTH: f32 = 0.75;

pub struct Source<'a> {
    pub buffer: &'a Buffer,
    pub version: u64,
    pub folds: &'a Folds,
    pub highlighter: &'a mut Highlighter,
    pub tab_width: usize,
}

/// Where the editor is in the text. Positions are in visible lines.
pub struct Position {
    pub now: f32,
    pub last: f32,
    /// How many rows are on the screen.
    pub rows: f32,
    /// How many columns a row has with word wrap.
    pub wrap: Option<usize>,
}

/// Turns visible lines into the rows that they need with word wrap, and back.
#[derive(Default)]
struct Rows {
    /// The first row of each visible line, and the end. Empty if each line has one row.
    starts: Vec<u32>,
    lines: usize,
}

impl Rows {
    fn new(source: &Source<'_>, wrap: Option<usize>) -> Self {
        let buffer = source.buffer;
        let count = buffer.line_count();
        let lines = source.folds.visible_index(count);
        let Some(wrap) = wrap.filter(|_| count <= MAX_WRAPPED.0 && buffer.len() <= MAX_WRAPPED.1)
        else {
            return Self {
                starts: Vec::new(),
                lines,
            };
        };
        // One pass over the bytes. Asking the buffer for each line would take much longer.
        let mut starts = Vec::with_capacity(lines + 1);
        let mut row = 0;
        let mut line = 0;
        let mut visible = 0;
        let mut length = 0;
        let mut end_line = |length: usize| {
            if line == visible {
                starts.push(row);
                row += length.min(MAX_LINE).div_ceil(wrap).max(1) as u32;
                visible = source.folds.next(line);
            }
            line += 1;
        };
        for part in buffer.parts(0..buffer.len()) {
            let mut lines = part.as_bytes().split(|byte| *byte == b'\n');
            // A line can go on in the next part.
            length += lines.next().map_or(0, count_chars);
            for next in lines {
                end_line(length);
                length = count_chars(next);
            }
        }
        end_line(length);
        starts.push(row);
        Self { starts, lines }
    }

    fn count(&self) -> usize {
        self.starts.last().map_or(self.lines, |end| *end as usize)
    }

    fn of_line(&self, line: f32) -> f32 {
        let index = line as usize;
        match self.starts.get(index..index + 2) {
            Some([start, end]) => *start as f32 + line.fract() * (end - start) as f32,
            _ if self.starts.is_empty() => line,
            _ => self.count() as f32,
        }
    }

    /// The opposite of [`Self::of_line`].
    fn to_line(&self, row: f32) -> f32 {
        if self.starts.is_empty() {
            return row;
        }
        let (line, inside) = self.locate(row as usize);
        match self.starts.get(line..line + 2) {
            Some([start, end]) => {
                line as f32 + (inside as f32 + row.fract()) / (end - start) as f32
            }
            _ => self.lines as f32,
        }
    }

    /// The visible line of a row, and which of its rows it is.
    fn locate(&self, row: usize) -> (usize, usize) {
        if self.starts.is_empty() {
            return (row, 0);
        }
        let line = self.starts.partition_point(|start| *start as usize <= row) - 1;
        (line, row - self.starts[line] as usize)
    }
}

fn count_chars(bytes: &[u8]) -> usize {
    let is_start = |byte: &&u8| **byte & 0xC0 != 0x80;
    bytes.iter().filter(is_start).count()
}

/// What the picture depends on, apart from the colors.
#[derive(Clone, Debug, Default, PartialEq)]
struct Key {
    version: u64,
    folds: u64,
    /// The address of the language.
    language: usize,
    /// All colors are known.
    colored: bool,
    wrap: Option<usize>,
    tab_width: usize,
    /// In pixels.
    size: [usize; 2],
    pitch: f32,
    column: f32,
}

/// A picture that is not finished.
struct Work {
    key: Key,
    pixels: Vec<Color32>,
    done: usize,
}

#[derive(Default)]
pub struct Minimap {
    rows: Rows,
    rows_key: Option<(u64, u64, Option<usize>)>,
    key: Option<Key>,
    /// The text of the frame before.
    seen: Option<u64>,
    /// The color of the text, and those of its parts.
    colors: (Color32, HashMap<Style, Color32>),
    work: Option<Work>,
    texture: Option<TextureHandle>,
    /// The visible line under the mouse, unless a button is pressed.
    pub hovered: Option<f32>,
}

impl Minimap {
    /// `moved` in the result is the new position in visible lines.
    #[expect(clippy::too_many_arguments, reason = "one step of the frame")]
    pub fn show(
        &mut self,
        ui: &Ui,
        painter: &Painter,
        id: Id,
        track: Rect,
        look: &Look,
        source: Source<'_>,
        position: &Position,
        found: &[Range<usize>],
    ) -> Scrolled {
        let scale = painter.pixels_per_point();
        let snap = |value: f32| (value * scale).round() / scale;
        let top = snap(track.min.y);
        let height = ((track.max.y - top) * scale).max(1.0);

        let rows_key = (source.version, source.folds.version(), position.wrap);
        if self.rows_key != Some(rows_key) {
            self.rows = Rows::new(&source, position.wrap);
            self.rows_key = Some(rows_key);
        }
        let now = self.rows.of_line(position.now);
        let last = self.rows.of_line(position.last);
        let count = self.rows.count();
        // With the free space that can be scrolled to behind the end.
        let all = (last + position.rows).max(count as f32);
        // Whole pixels keep the rows even, as long as there is room for them.
        let mut pitch = (height / all).min((MINIMAP_LINE * scale).round().max(1.0));
        if 1.0 <= pitch {
            pitch = pitch.floor();
        }

        let inner = track.width() - 2.0 * MINIMAP_MARGIN;
        let columns = position.wrap.unwrap_or(COLUMNS).max(1);
        let size = [
            (inner * scale).round().max(1.0) as usize,
            ((count as f32 * pitch).ceil().min(height) as usize).clamp(1, 8192),
        ];
        let last_line = source.buffer.line_count() - 1;
        // New text appears at once, and only then in the picture. This also keeps the start fast.
        let is_new = self.seen.replace(source.version) != Some(source.version);
        let mut colored = false;
        if !is_new && last_line < MAX_COLORED {
            colored = source.highlighter.prepare(source.buffer, last_line, STEP);
            if !colored {
                ui.ctx().request_repaint();
            }
        }
        let key = Key {
            version: source.version,
            folds: source.folds.version(),
            language: source
                .highlighter
                .language()
                .map_or(0, |language| Arc::as_ptr(language).addr()),
            colored,
            wrap: position.wrap,
            tab_width: source.tab_width,
            size,
            pitch,
            column: (inner / columns as f32).min(1.0) * scale,
        };
        if is_new {
            ui.ctx().request_repaint();
        } else {
            self.update(ui, look, &source, key);
        }

        let mut shapes = vec![Shape::rect_filled(track, 0.0, look.background)];
        let line = Rect::from_min_size(track.min, vec2(1.0 / scale, track.height()));
        shapes.push(Shape::rect_filled(line, 0.0, look.faint));
        let step = pitch / scale;
        let mark = look.found.to_opaque();
        shapes.extend(found.iter().step_by(found.len() / 1000 + 1).map(|range| {
            let line = source.folds.visible(source.buffer.line_at(range.start));
            let start = source.buffer.line_start(line);
            let mut row = self.rows.of_line(source.folds.visible_index(line) as f32);
            if let Some(wrap) = position.wrap
                && !self.rows.starts.is_empty()
            {
                let inside = range.start.saturating_sub(start) / wrap;
                let next = self
                    .rows
                    .of_line(source.folds.visible_index(line) as f32 + 1.0);
                row = (row + inside as f32).min(next - 1.0);
            }
            let min = pos2(track.min.x + 1.0 / scale, snap(top + row * step));
            let size = vec2(track.max.x - min.x, step.max(2.0));
            Shape::rect_filled(Rect::from_min_size(min, size), 0.0, mark)
        }));
        if let Some(texture) = &self.texture {
            let min = pos2(snap(track.min.x + MINIMAP_MARGIN), top);
            let area = Rect::from_min_size(min, texture.resolution_vec2() / scale);
            let whole = Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0));
            shapes.push(Shape::image(texture.id(), area, whole, Color32::WHITE));
        }

        // The visible part.
        const SHORTEST: f32 = 20.0;
        let height = height / scale;
        let length = (position.rows * step).max(SHORTEST).min(height);
        let thumb = Thumb {
            horizontal: false,
            start: top,
            length,
            free: (all * step).min(height).max(length) - length,
            position: if 0.0 < last {
                (now / last).min(1.0)
            } else {
                0.0
            },
        };
        let (busy, moved) = thumb.drag(ui, id, track);
        if last <= 0.0 {
            return Scrolled {
                busy,
                moved: None,
                shapes,
            };
        }
        self.hovered = ui
            .input(|input| {
                let pos = input.pointer.hover_pos();
                pos.filter(|_| busy && !input.pointer.any_down())
            })
            .map(|pos| (pos.y - top).max(0.0) / step)
            .filter(|row| *row < count as f32)
            .map(|row| self.rows.to_line(row));
        let from = top + thumb.free * moved.unwrap_or(thumb.position);
        let area = Rect::from_x_y_ranges(
            track.min.x..=track.max.x,
            snap(from)..=snap(from + thumb.length),
        );
        let colors = look.scroll;
        shapes.push(Shape::rect_filled(area, 0.0, colors.view));
        if busy {
            shapes.push(Shape::rect_filled(area, 0.0, colors.view));
        }
        let line = Stroke::new(scale.floor().max(1.0) / scale, colors.view_line);
        shapes.push(Shape::rect_stroke(area, 0.0, line, StrokeKind::Inside));
        Scrolled {
            busy,
            moved: moved.map(|part| self.rows.to_line(part * last)),
            shapes,
        }
    }

    /// Goes on with the picture if it is not up to date. The old one is shown until then.
    fn update(&mut self, ui: &Ui, look: &Look, source: &Source<'_>, key: Key) {
        if self.colors.0 != look.text || self.colors.1 != look.styles {
            self.colors = (look.text, look.styles.clone());
            self.key = None;
            self.work = None;
        }
        if self.key.as_ref() == Some(&key) {
            self.work = None;
            return;
        }
        let mut work = self
            .work
            .take()
            .filter(|work| work.key == key)
            .unwrap_or_else(|| Work {
                pixels: vec![Color32::TRANSPARENT; key.size[0] * key.size[1]],
                key,
                done: 0,
            });
        if !self.paint(source, &mut work) {
            self.work = Some(work);
            ui.ctx().request_repaint();
            return;
        }
        let image = ColorImage::new(work.key.size, work.pixels);
        match &mut self.texture {
            Some(texture) => texture.set(image, TextureOptions::NEAREST),
            None => {
                let texture = ui
                    .ctx()
                    .load_texture("minimap", image, TextureOptions::NEAREST);
                self.texture = Some(texture);
            }
        }
        self.key = Some(work.key);
    }

    /// Whether nothing is left to do.
    #[cfg(test)]
    pub fn is_ready(&self) -> bool {
        self.work.is_none() && self.key.as_ref().is_some_and(|key| key.colored)
    }

    /// Returns whether the picture is finished.
    fn paint(&self, source: &Source<'_>, work: &mut Work) -> bool {
        let start = Instant::now();
        let Work { key, pixels, done } = work;
        let [width, height] = key.size;
        let mut current: Option<(usize, String, Vec<Span>)> = None;
        while *done < height {
            let row = (*done as f32 / key.pitch) as usize;
            // How many pixels belong to this row, and how many of them have color.
            let whole = if 1.0 <= key.pitch {
                key.pitch as usize
            } else {
                1
            };
            let filled = whole.div_ceil(2).min(height - *done);
            let (index, inside) = self.rows.locate(row.min(self.rows.count() - 1));
            let line = source.folds.line_at_index(index);
            if current.as_ref().is_none_or(|(number, ..)| *number != line) {
                let range = source.buffer.line_range(line);
                let end = range.end.min(range.start + MAX_LINE);
                let text = source
                    .buffer
                    .slice(range.start..source.buffer.floor(end))
                    .into_owned();
                let spans = source.highlighter.spans(source.buffer, line);
                current = Some((line, text, spans));
            }
            if let Some((_, text, spans)) = &current {
                let from = inside * key.wrap.unwrap_or(0);
                let target = &mut pixels[*done * width..(*done + filled) * width];
                let (first, others) = target.split_at_mut(width);
                self.paint_row(key, text, spans, from, first);
                for other in others.chunks_exact_mut(width) {
                    other.copy_from_slice(first);
                }
            }
            *done += whole;
            if *done < height && STEP < start.elapsed() {
                return false;
            }
        }
        true
    }

    /// Each pixel gets the mean color of the letters that it covers.
    fn paint_row(
        &self,
        key: &Key,
        text: &str,
        spans: &[Span],
        from: usize,
        pixels: &mut [Color32],
    ) {
        let mut sums = vec![[0.0f32; 4]; pixels.len()];
        let mut spans = spans.iter().peekable();
        let mut column = 0;
        for (at, char) in text.char_indices() {
            let count = columns(char, column, key.tab_width);
            let place = column;
            column += count;
            if place < from || char.is_whitespace() {
                continue;
            }
            let start = (place - from) as f32 * key.column;
            if pixels.len() as f32 <= start {
                break;
            }
            while spans.next_if(|span| span.range.end <= at).is_some() {}
            let color = spans
                .peek()
                .filter(|span| span.range.start <= at)
                .and_then(|span| self.colors.1.get(&span.style))
                .unwrap_or(&self.colors.0);
            let end = start + count as f32 * key.column;
            let touched = start as usize..(end.ceil() as usize).min(pixels.len());
            for (x, sum) in touched.clone().zip(&mut sums[touched]) {
                let part = end.min(x as f32 + 1.0) - start.max(x as f32);
                for (sum, channel) in sum.iter_mut().zip([color.r(), color.g(), color.b()]) {
                    *sum += part * f32::from(channel);
                }
                sum[3] += part;
            }
        }
        for (pixel, [r, g, b, cover]) in pixels.iter_mut().zip(sums) {
            if 0.0 < cover {
                let mean = |sum: f32| (sum / cover).round() as u8;
                let color = Color32::from_rgb(mean(r), mean(g), mean(b));
                *pixel = color.gamma_multiply(cover.min(1.0) * STRENGTH);
            }
        }
    }
}

/// How wide the scroll bar is. Small windows need the room for the text.
pub fn bar_width(look: &Look, width: f32) -> Option<f32> {
    (look.minimap && 5.0 * MINIMAP <= width).then_some(MINIMAP)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rows(text: &str, folds: &Folds, wrap: Option<usize>) -> Rows {
        let source = Source {
            buffer: &Buffer::from(text),
            version: 0,
            folds,
            highlighter: &mut Highlighter::default(),
            tab_width: 4,
        };
        Rows::new(&source, wrap)
    }

    #[test]
    fn wrapped_lines_need_more_rows() {
        let text = "one\n\n0123456789012345678901234\nhidden\nüüüüüüüüüü\n";
        let mut folds = Folds::default();
        folds.fold(2, 3);
        let wrapped = rows(text, &folds, Some(10));
        assert_eq!(wrapped.starts, [0, 1, 2, 5, 6, 7]);
        assert_eq!(wrapped.count(), 7);
        assert_eq!(wrapped.of_line(2.5), 3.5);
        assert_eq!(wrapped.locate(4), (2, 2));
        let plain = rows(text, &folds, None);
        assert_eq!(plain.count(), 5);
        for rows in [&wrapped, &plain] {
            for step in 0..rows.count() * 4 {
                let row = step as f32 / 4.0;
                let back = rows.of_line(rows.to_line(row));
                assert!((back - row).abs() < 0.001, "{row} became {back}");
            }
            assert_eq!(rows.of_line(5.0), rows.count() as f32);
            assert_eq!(rows.to_line(rows.count() as f32), 5.0);
        }
    }
}
