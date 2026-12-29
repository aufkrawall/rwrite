//! The list of words that Ctrl+Space opens.

use egui::{Align2, Area, Id, Key, Order, Rect, Sense, Stroke, StrokeKind, Ui, pos2, vec2};

use super::App;
use crate::ui::{
    theme::{RADIUS, RADIUS_LARGE},
    widgets::text_width,
};

pub struct Completion {
    start: usize,
    words: Vec<String>,
    marked: usize,
}

const ROW: f32 = 26.0;
const ROWS: usize = 8;

impl App {
    pub(super) fn start_completion(&mut self) {
        let editor = &mut self.tabs[self.active].editor;
        let (start, words) = editor.completions();
        let length = editor.primary().head - start;
        match &words[..] {
            [] => {}
            [word] => editor.complete(length, word),
            _ => {
                self.completion = Some(Completion {
                    start,
                    words,
                    marked: 0,
                });
            }
        }
    }

    /// Takes the keys for the list before the text gets them.
    pub(super) fn completion_keys(&mut self, ui: &Ui) {
        let Some(completion) = &mut self.completion else {
            return;
        };
        let mut accept = false;
        let mut close = false;
        ui.input_mut(|input| {
            input.events.retain(|event| {
                let egui::Event::Key {
                    key,
                    pressed: true,
                    modifiers,
                    ..
                } = event
                else {
                    return true;
                };
                if modifiers.any() {
                    return true;
                }
                let last = completion.words.len() - 1;
                match key {
                    Key::ArrowDown if completion.marked == last => completion.marked = 0,
                    Key::ArrowDown => completion.marked += 1,
                    Key::ArrowUp if completion.marked == 0 => completion.marked = last,
                    Key::ArrowUp => completion.marked -= 1,
                    Key::PageDown => completion.marked = (completion.marked + ROWS).min(last),
                    Key::PageUp => completion.marked = completion.marked.saturating_sub(ROWS),
                    Key::Enter | Key::Tab => accept = true,
                    Key::Escape => close = true,
                    _ => return true,
                }
                false
            });
        });
        if accept {
            self.accept_completion();
        } else if close {
            self.completion = None;
        }
    }

    fn accept_completion(&mut self) {
        if let Some(completion) = self.completion.take() {
            let editor = &mut self.tabs[self.active].editor;
            let length = editor.primary().head.saturating_sub(completion.start);
            editor.complete(length, &completion.words[completion.marked]);
            self.context.request_repaint();
        }
    }

    /// `version` and `cursor` are those from before the text was edited in this frame.
    pub(super) fn show_completion(
        &mut self,
        ui: &Ui,
        caret: Option<Rect>,
        version: u64,
        cursor: usize,
    ) {
        let Some(completion) = &mut self.completion else {
            return;
        };
        let editor = &self.tabs[self.active].editor;
        if editor.document.version() != version {
            // Typing shortens the list.
            let (start, words) = editor.completions();
            if start != completion.start || words.is_empty() {
                self.completion = None;
                return;
            }
            completion.words = words;
            completion.marked = 0;
        } else if editor.primary().head != cursor {
            self.completion = None;
            return;
        }
        let Some(caret) = caret else { return };
        let font = self.look.font.clone();
        let words = &completion.words;
        let width = words
            .iter()
            .take(100)
            .map(|word| text_width(ui, word, font.clone()))
            .fold(120.0, f32::max)
            .min(420.0)
            + 28.0;
        let rows = words.len().min(ROWS);
        let size = vec2(width, rows as f32 * ROW + 8.0);
        let screen = ui.ctx().content_rect();
        let x = (caret.min.x - 14.0)
            .min(screen.max.x - size.x - 4.0)
            .max(4.0);
        let y = if caret.max.y + size.y + 6.0 < screen.max.y {
            caret.max.y + 4.0
        } else {
            caret.min.y - size.y - 4.0
        };
        let rect = Rect::from_min_size(pos2(x, y), size);
        let first = completion.marked.saturating_sub(ROWS / 2);
        let first = first.min(words.len() - rows);
        let theme = &self.theme;
        let mut clicked = None;
        Area::new(Id::unique("completion"))
            .order(Order::Foreground)
            .fixed_pos(rect.min)
            .constrain(false)
            .fade_in(false)
            .show(ui.ctx(), |ui| {
                let painter = ui.painter().clone();
                painter.add(theme.shadow().as_shape(rect, RADIUS_LARGE));
                painter.rect_filled(rect, RADIUS_LARGE, theme.menu);
                let stroke = Stroke::new(1.0, theme.menu_stroke);
                painter.rect_stroke(rect, RADIUS_LARGE, stroke, StrokeKind::Outside);
                ui.allocate_rect(rect, Sense::click());
                for (row, index) in (first..first + rows).enumerate() {
                    let place = Rect::from_min_size(
                        pos2(rect.min.x + 4.0, rect.min.y + 4.0 + row as f32 * ROW),
                        vec2(rect.width() - 8.0, ROW),
                    );
                    let id = Id::unique("completion").with(row);
                    let response = ui.interact(place, id, Sense::click());
                    if index == completion.marked || response.hovered() {
                        painter.rect_filled(place, RADIUS, theme.hover);
                    }
                    if index == completion.marked {
                        let bar = Rect::from_center_size(
                            pos2(place.min.x + 1.5, place.center().y),
                            vec2(3.0, 14.0),
                        );
                        painter.rect_filled(bar, 1.5, theme.accent);
                    }
                    painter.with_clip_rect(place).text(
                        pos2(place.min.x + 10.0, place.center().y),
                        Align2::LEFT_CENTER,
                        &words[index],
                        font.clone(),
                        theme.text,
                    );
                    if response.clicked() {
                        clicked = Some(index);
                    }
                }
            });
        if let Some(index) = clicked {
            completion.marked = index;
            self.accept_completion();
        }
    }
}
