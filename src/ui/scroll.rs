//! Scroll bars. They are always there while there is something to scroll, and always equally wide.

use egui::{Color32, Id, Painter, Pos2, Rect, Sense, Shape, Ui, pos2, vec2};

/// The width of the track.
pub const SCROLL_BAR: f32 = 14.0;

#[derive(Clone, Copy, Debug)]
pub struct ScrollColors {
    pub track: Color32,
    pub thumb: Color32,
    /// Under the mouse.
    pub active: Color32,
}

pub struct ScrollBar {
    pub id: Id,
    pub track: Rect,
    pub horizontal: bool,
    /// How much of the whole is visible, and how far it is scrolled, from 0 to 1.
    pub size: f32,
    pub position: f32,
}

/// What the mouse does with a scroll bar.
pub struct Scrolled {
    pub busy: bool,
    /// The new position.
    pub moved: Option<f32>,
    /// Draws the bar. It has to be above the content, which is drawn later.
    pub shapes: Vec<Shape>,
}

impl ScrollBar {
    /// `marks` are places in the whole, from 0 to 1.
    pub fn show(&self, ui: &Ui, colors: ScrollColors, marks: &[f32], mark: Color32) -> Scrolled {
        const MARGIN: f32 = 3.0;
        const SHORTEST: f32 = 28.0;
        let response = ui.interact(self.track, self.id, Sense::click_and_drag());
        let held = response.dragged() || response.is_pointer_button_down_on();
        let busy = response.hovered() || held;
        let along = |pos: Pos2| if self.horizontal { pos.x } else { pos.y };
        let start = along(self.track.min) + MARGIN;
        let length = (along(self.track.max) - along(self.track.min) - 2.0 * MARGIN).max(1.0);
        let thumb = (length * self.size).clamp(SHORTEST.min(length), length);
        let free = length - thumb;

        let mut moved = None;
        let grab = self.id.with("grab");
        if let Some(pointer) = response.interact_pointer_pos()
            && ui.input(|input| input.pointer.primary_down())
        {
            let pressed = ui.input(|input| input.pointer.primary_pressed());
            let offset = if pressed {
                let inside = along(pointer) - start - free * self.position;
                // A click beside the thumb brings it there.
                let offset = if (0.0..=thumb).contains(&inside) {
                    inside
                } else {
                    thumb / 2.0
                };
                ui.data_mut(|data| data.insert_temp(grab, offset));
                offset
            } else {
                ui.data(|data| data.get_temp(grab)).unwrap_or(thumb / 2.0)
            };
            if 0.0 < free {
                moved = Some(((along(pointer) - offset - start) / free).clamp(0.0, 1.0));
            }
        }

        let from = start + free * moved.unwrap_or(self.position);
        let center = self.track.center();
        let half = SCROLL_BAR / 2.0 - MARGIN;
        let rect = if self.horizontal {
            Rect::from_x_y_ranges(from..=from + thumb, center.y - half..=center.y + half)
        } else {
            Rect::from_x_y_ranges(center.x - half..=center.x + half, from..=from + thumb)
        };
        let mut shapes = vec![Shape::rect_filled(self.track, 0.0, colors.track)];
        shapes.extend(marks.iter().map(|place| {
            let y = self.track.min.y + place * self.track.height();
            let area = Rect::from_min_size(pos2(self.track.min.x, y), vec2(SCROLL_BAR, 2.0));
            Shape::rect_filled(area, 0.0, mark)
        }));
        let color = if busy { colors.active } else { colors.thumb };
        shapes.push(Shape::rect_filled(rect, half, color));
        Scrolled {
            busy,
            moved,
            shapes,
        }
    }

    /// For content that is already drawn. Returns the new position.
    pub fn paint(&self, ui: &Ui, painter: &Painter, colors: ScrollColors) -> Option<f32> {
        let scrolled = self.show(ui, colors, &[], Color32::TRANSPARENT);
        painter.extend(scrolled.shapes);
        scrolled.moved
    }
}
