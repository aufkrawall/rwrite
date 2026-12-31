//! Menus like those of Windows 11, for the mouse and for the keyboard.

use egui::{
    Align2, Area, Context, FontFamily, FontId, Id, Key, Order, Painter, Pos2, Rect, Sense, Stroke,
    StrokeKind, pos2, vec2,
};

use super::{
    icons::{self, Icon},
    scroll::{SCROLL_BAR, ScrollBar, ScrollColors},
    theme::{FONT, FONT_SMALL, RADIUS, RADIUS_LARGE, Theme},
    widgets::{body, small},
};

const ROW: f32 = 30.0;
const SEPARATOR: f32 = 7.0;
const PADDING: f32 = 4.0;
/// For the symbol or the check mark.
const LEFT: f32 = 38.0;
/// Seconds until an entry opens its menu.
const OPEN_DELAY: f64 = 0.1;
/// Seconds that the way to an open menu may take across other entries.
const AIM_TIME: f64 = 0.2;

/// An entry leads to a choice of the type `T` or to another menu.
pub enum Entry<T> {
    Item {
        /// With `&` before the letter for the keyboard.
        text: String,
        shortcut: String,
        icon: Option<Icon>,
        checked: bool,
        enabled: bool,
        choice: T,
    },
    Menu {
        text: String,
        entries: Vec<Entry<T>>,
    },
    Separator,
}

impl<T> Entry<T> {
    pub fn new(text: impl Into<String>, choice: T) -> Self {
        Self::Item {
            text: text.into(),
            shortcut: String::new(),
            icon: None,
            checked: false,
            enabled: true,
            choice,
        }
    }

    pub fn checked(mut self, on: bool) -> Self {
        if let Self::Item { checked, .. } = &mut self {
            *checked = on;
        }
        self
    }

    pub fn icon(mut self, new: Option<Icon>) -> Self {
        if let Self::Item { icon, .. } = &mut self {
            *icon = new;
        }
        self
    }

    pub fn enabled(mut self, on: bool) -> Self {
        if let Self::Item { enabled, .. } = &mut self {
            *enabled = on;
        }
        self
    }

    pub fn shortcut(mut self, new: impl Into<String>) -> Self {
        if let Self::Item { shortcut, .. } = &mut self {
            *shortcut = new.into();
        }
        self
    }

    pub fn menu(text: impl Into<String>, entries: Vec<Self>) -> Self {
        Self::Menu {
            text: text.into(),
            entries,
        }
    }

    fn text(&self) -> &str {
        match self {
            Self::Item { text, .. } | Self::Menu { text, .. } => text,
            Self::Separator => "",
        }
    }

    /// The letter that opens the entry.
    #[cfg(test)]
    pub fn mnemonic(&self) -> Option<char> {
        mnemonic(self.text())
    }

    fn can_be_chosen(&self) -> bool {
        match self {
            Self::Item { enabled, .. } => *enabled,
            Self::Menu { .. } => true,
            Self::Separator => false,
        }
    }
}

/// Which entries are open. The first number belongs to the outermost menu.
#[derive(Clone, Debug, Default)]
pub struct Path {
    /// The highlighted entry of each open menu.
    marked: Vec<Option<usize>>,
    /// Shows the letters for the keyboard.
    pub keyboard: bool,
    /// When the mouse came to an entry with another menu.
    waiting: Option<(usize, usize, f64)>,
    aim: Option<Aim>,
    /// Where the open menus are.
    places: Vec<Rect>,
    scroll: Vec<f32>,
}

/// The way of the mouse from an entry to its open menu.
#[derive(Clone, Copy, Debug)]
struct Aim {
    level: usize,
    /// Where the mouse was last on the entry.
    from: Pos2,
    /// When it came to another entry.
    left: Option<f64>,
}

impl Aim {
    /// Whether the mouse is between the entry and the near side of the menu.
    fn leads_to(&self, menu: Rect, pos: Pos2) -> bool {
        // Allows for steps of single pixels.
        const SLACK: f32 = 4.0;
        let (way, distance) = if self.from.x < menu.center().x {
            (pos.x - self.from.x, menu.min.x - self.from.x)
        } else {
            (self.from.x - pos.x, self.from.x - menu.max.x)
        };
        if way < 0.0 {
            return false;
        }
        let part = ((way + SLACK) / (distance.max(0.0) + SLACK)).min(1.0);
        let top = self.from.y + (menu.min.y - self.from.y) * part;
        let bottom = self.from.y + (menu.max.y - self.from.y) * part;
        (top..=bottom).contains(&pos.y)
    }
}

impl Path {
    #[cfg(test)]
    pub fn marked(&self) -> &[Option<usize>] {
        &self.marked
    }

    pub fn new(keyboard: bool) -> Self {
        Self {
            marked: vec![keyboard.then_some(0)],
            keyboard,
            ..Self::default()
        }
    }
}

/// Whether the mouse has moved in this frame. A resting one must not disturb the keyboard.
pub fn pointer_moved(context: &Context) -> bool {
    context.input(|input| {
        let is_move = |event: &egui::Event| matches!(event, egui::Event::PointerMoved(_));
        input.events.iter().any(is_move)
    })
}

pub enum Outcome<T> {
    /// Stays open.
    Open,
    Closed,
    Chosen(T),
    /// The arrow keys want to go to the neighbour in the menu bar.
    Left,
    Right,
}

/// Splits a text at the letter for the keyboard.
fn mnemonic(text: &str) -> Option<char> {
    let (_, rest) = text.split_once('&')?;
    rest.chars()
        .next()
        .and_then(|char| char.to_lowercase().next())
}

/// Draws a text and the line below the letter for the keyboard.
pub fn paint_text(painter: &Painter, pos: Pos2, text: &str, color: egui::Color32, underline: bool) {
    let font = body();
    let (before, rest) = text.split_once('&').unwrap_or((text, ""));
    let plain = format!("{before}{rest}");
    let galley = painter.layout_no_wrap(plain, font.clone(), color);
    let corner = pos2(pos.x, pos.y - galley.size().y / 2.0);
    let bottom = corner.y + galley.size().y - 1.0;
    painter.galley(corner, galley, color);
    if underline && let Some(char) = rest.chars().next() {
        let width = |text: &str| {
            painter
                .layout_no_wrap(text.to_owned(), font.clone(), color)
                .size()
                .x
        };
        let start = corner.x + width(before);
        painter.hline(
            start..=start + width(&char.to_string()),
            bottom,
            Stroke::new(1.0, color),
        );
    }
}

/// The menu opens below or above `anchor`, or beside it for menus in menus.
pub fn show<T: Clone>(
    context: &Context,
    theme: &Theme,
    id: Id,
    anchor: Rect,
    entries: &[Entry<T>],
    path: &mut Path,
) -> Outcome<T> {
    if path.marked.is_empty() {
        path.marked.push(None);
    }
    let mut outcome = keys(context, entries, path);
    let mut rects = Vec::new();
    let mut level = 0;
    let mut current = entries;
    let mut anchor = anchor;
    // The mouse can open and close menus on the way.
    loop {
        let (rect, row, chosen) = level_ui(context, theme, id, level, anchor, current, path);
        rects.push(rect);
        if let Some(choice) = chosen {
            outcome = Outcome::Chosen(choice);
        }
        let next = path.marked.get(level).copied().flatten();
        match next.and_then(|index| current.get(index)) {
            Some(Entry::Menu { entries, .. }) if level + 1 < path.marked.len() => {
                current = entries;
                anchor = row.unwrap_or(rect);
            }
            _ => {
                path.marked.truncate(level + 1);
                break;
            }
        }
        level += 1;
    }
    let depth = path.marked.len();
    path.waiting = path.waiting.filter(|(level, ..)| *level < depth);
    path.places.clone_from(&rects);
    let pressed_outside = context.input(|input| {
        let position = input.pointer.interact_pos();
        input.pointer.any_pressed()
            && position.is_some_and(|pos| !rects.iter().any(|rect| rect.contains(pos)))
    });
    if pressed_outside && matches!(outcome, Outcome::Open) {
        return Outcome::Closed;
    }
    if !context.input(|input| input.focused) {
        return Outcome::Closed;
    }
    outcome
}

fn entries_at<'a, T>(entries: &'a [Entry<T>], path: &Path) -> &'a [Entry<T>] {
    let mut current = entries;
    for marked in &path.marked[..path.marked.len() - 1] {
        match marked.and_then(|index| current.get(index)) {
            Some(Entry::Menu { entries, .. }) => current = entries,
            _ => break,
        }
    }
    current
}

fn keys<T: Clone>(context: &Context, entries: &[Entry<T>], path: &mut Path) -> Outcome<T> {
    let current = entries_at(entries, path);
    let level = path.marked.len() - 1;
    let step = |from: Option<usize>, forward: bool| {
        let count = current.len();
        let start = match (from, forward) {
            (Some(index), true) => index + 1,
            (Some(index), false) => index + count - 1,
            (None, true) => 0,
            (None, false) => count.saturating_sub(1),
        };
        (0..count)
            .map(|offset| {
                if forward {
                    (start + offset) % count
                } else {
                    (start + count - offset) % count
                }
            })
            .find(|index| current[*index].can_be_chosen())
    };
    let events = context.input_mut(|input| {
        let events = input.events.clone();
        // The text below must not get them, too.
        input.events.retain(|event| {
            !matches!(
                event,
                egui::Event::Key { .. }
                    | egui::Event::Text(_)
                    | egui::Event::Paste(_)
                    | egui::Event::Copy
                    | egui::Event::Cut
            )
        });
        events
    });
    let mut activate = None;
    for event in events {
        match event {
            egui::Event::Key {
                key, pressed: true, ..
            } => {
                path.waiting = None;
                match key {
                    Key::ArrowDown | Key::ArrowUp => {
                        path.keyboard = true;
                        path.marked[level] = step(path.marked[level], key == Key::ArrowDown);
                    }
                    Key::Home => path.marked[level] = step(None, true),
                    Key::End => path.marked[level] = step(None, false),
                    Key::ArrowRight => match path.marked[level].map(|index| &current[index]) {
                        Some(Entry::Menu { .. }) => activate = path.marked[level],
                        _ => return Outcome::Right,
                    },
                    Key::ArrowLeft if level == 0 => return Outcome::Left,
                    Key::ArrowLeft => {
                        path.marked.pop();
                        return Outcome::Open;
                    }
                    Key::Escape if level == 0 => return Outcome::Closed,
                    Key::Escape => {
                        path.marked.pop();
                        return Outcome::Open;
                    }
                    Key::Enter | Key::Space => activate = path.marked[level],
                    // With Alt, there is no text.
                    key => {
                        let name = key.name().to_lowercase();
                        activate = activate.or(find_letter(current, &name));
                    }
                }
            }
            egui::Event::Text(text) => {
                activate = activate.or(find_letter(current, &text.to_lowercase()))
            }
            _ => {}
        }
    }
    let Some(index) = activate else {
        return Outcome::Open;
    };
    path.marked[level] = Some(index);
    match &current[index] {
        Entry::Item {
            enabled: true,
            choice,
            ..
        } => Outcome::Chosen(choice.clone()),
        Entry::Menu { entries, .. } => {
            path.marked
                .push(entries.iter().position(Entry::can_be_chosen));
            Outcome::Open
        }
        _ => Outcome::Open,
    }
}

fn find_letter<T>(entries: &[Entry<T>], letter: &str) -> Option<usize> {
    let mut chars = letter.chars();
    let (Some(letter), None) = (chars.next(), chars.next()) else {
        return None;
    };
    entries
        .iter()
        .position(|entry| entry.can_be_chosen() && mnemonic(entry.text()) == Some(letter))
}

/// Returns its place, the row of the open entry and what was chosen.
fn level_ui<T: Clone>(
    context: &Context,
    theme: &Theme,
    id: Id,
    level: usize,
    anchor: Rect,
    entries: &[Entry<T>],
    path: &mut Path,
) -> (Rect, Option<Rect>, Option<T>) {
    let id = id.with(("menu", level));
    let screen = context.content_rect().shrink(4.0);
    let mut chosen = None;
    let mut open_row = None;
    let mut size = menu_size(context, id, entries);
    let height = size.y.min(screen.height());
    let bar_width = if height < size.y { SCROLL_BAR } else { 0.0 };
    size.x += bar_width;
    let rect = if level == 0 {
        let x = anchor.min.x.min(screen.max.x - size.x).max(screen.min.x);
        let below = anchor.max.y;
        let y = if below + height <= screen.max.y {
            below
        } else if screen.min.y <= anchor.min.y - height {
            anchor.min.y - height
        } else {
            screen.max.y - height
        };
        Rect::from_min_size(pos2(x, y), vec2(size.x, height))
    } else {
        let right = anchor.max.x + size.x - 3.0;
        let x = if right <= screen.max.x {
            anchor.max.x - 3.0
        } else {
            (anchor.min.x - size.x + 3.0).max(screen.min.x)
        };
        let y = (anchor.min.y - PADDING).min(screen.max.y - height);
        Rect::from_min_size(pos2(x, y.max(screen.min.y)), vec2(size.x, height))
    };
    // egui only measures a new area at first, and neither shows it nor lets it react to the mouse.
    // With a second pass, both happen in the same frame.
    if egui::AreaState::load(context, id).is_none_or(|state| state.size.is_none()) {
        context.request_discard("new menu");
    }
    // The area begins where the menu does. Otherwise it would cover what lies above and to the left
    // of it, also the menu that it belongs to.
    Area::new(id)
        .order(Order::Foreground)
        .fixed_pos(rect.min)
        .constrain(false)
        .fade_in(false)
        .show(context, |ui| {
            let painter = ui.painter().clone();
            painter.add(theme.shadow().as_shape(rect, RADIUS_LARGE));
            let outer = rect.expand(super::widgets::thin(&painter));
            super::widgets::outlined(&painter, outer, RADIUS_LARGE, theme.menu, theme.menu_stroke);
            // Takes clicks between the entries.
            ui.allocate_rect(rect, Sense::click_and_drag());

            // Long lists, for example of languages, scroll.
            path.scroll.resize(level + 1, 0.0);
            let hidden = size.y - height;
            let mut moved = pointer_moved(context);
            if 0.0 < hidden && ui.rect_contains_pointer(rect) {
                let wheel = ui.input(|input| input.smooth_scroll_delta().y);
                path.scroll[level] -= wheel;
                if wheel != 0.0 {
                    path.keyboard = false;
                    moved = true;
                }
            }
            if let Some(marked) = path.marked[level].filter(|_| path.keyboard) {
                let top: f32 = entries[..marked].iter().map(height_of).sum();
                path.scroll[level] = path.scroll[level]
                    .min(top)
                    .max(top + ROW + 2.0 * PADDING - height);
            }
            path.scroll[level] = path.scroll[level].clamp(0.0, hidden.max(0.0));
            if 0.0 < hidden {
                let track = rect.with_min_x(rect.max.x - bar_width);
                let bar = ScrollBar {
                    id: id.with("bar"),
                    track: track.shrink2(vec2(0.0, RADIUS_LARGE)),
                    horizontal: false,
                    size: height / size.y,
                    position: path.scroll[level] / hidden,
                };
                let colors = ScrollColors {
                    track: theme.menu,
                    ..theme.editor.scroll
                };
                if let Some(position) = bar.paint(ui, &painter, colors) {
                    path.scroll[level] = position * hidden;
                }
            }

            let clip = rect.shrink2(vec2(0.0, 1.0));
            let painter = painter.with_clip_rect(clip);
            let mut y = rect.min.y + PADDING - path.scroll[level];
            let mut rows = Vec::new();
            let mut hovered = None;
            let mut clicked = false;
            for (index, entry) in entries.iter().enumerate() {
                let row = Rect::from_min_size(
                    pos2(rect.min.x + PADDING, y),
                    vec2(rect.width() - 2.0 * PADDING - bar_width, height_of(entry)),
                );
                y += height_of(entry);
                if !clip.intersects(row) {
                    continue;
                }
                if matches!(entry, Entry::Separator) {
                    painter.hline(
                        rect.x_range(),
                        row.center().y,
                        Stroke::new(1.0, theme.divider),
                    );
                    continue;
                }
                let response = ui.interact(row.intersect(clip), id.with(index), Sense::click());
                if response.hovered() || response.clicked() {
                    hovered = Some(index);
                    clicked = response.clicked();
                }
                if response.clicked()
                    && let Entry::Item {
                        enabled: true,
                        choice,
                        ..
                    } = entry
                {
                    chosen = Some(choice.clone());
                }
                rows.push((index, entry, row));
            }
            // Before painting, so that the picture is never behind the mouse.
            let is_menu = hovered.is_some_and(|index| matches!(entries[index], Entry::Menu { .. }));
            mouse(context, path, level, hovered, is_menu, clicked, moved);
            for (index, entry, row) in rows {
                let marked = path.marked.get(level).copied().flatten() == Some(index);
                if marked {
                    open_row = Some(row);
                }
                paint_entry(
                    &painter,
                    theme,
                    row.shrink2(vec2(0.0, 1.0)),
                    entry,
                    marked,
                    path.keyboard,
                );
            }
        });
    (rect, open_row, chosen)
}

/// Marks the entry below the mouse and opens or closes the menus behind it.
fn mouse(
    context: &Context,
    path: &mut Path,
    level: usize,
    hovered: Option<usize>,
    is_menu: bool,
    clicked: bool,
    moved: bool,
) {
    let Some(index) = hovered else {
        path.waiting = path.waiting.filter(|(l, ..)| *l != level);
        return;
    };
    let (time, frame_time, pos) = context.input(|input| {
        let pos = input.pointer.latest_pos().unwrap_or_default();
        (input.time, f64::from(input.predicted_dt), pos)
    });
    let has_open = level + 1 < path.marked.len();
    let mut open = clicked && is_menu;
    if moved && !open {
        path.keyboard = false;
        path.aim = path.aim.filter(|aim| aim.level == level);
        if has_open && path.marked[level] == Some(index) {
            // Back on the entry of the open menu. What that menu had opened closes.
            path.waiting = None;
            path.marked.truncate(level + 2);
            path.marked[level + 1] = None;
            path.aim = Some(Aim {
                level,
                from: pos,
                left: None,
            });
            return;
        }
        let menu = path.places.get(level + 1).copied();
        let mut aims_since = None;
        if has_open
            && let Some(aim) = &mut path.aim
            && let Some(menu) = menu
        {
            let left = *aim.left.get_or_insert(time);
            if time - left < AIM_TIME && aim.leads_to(menu, pos) {
                aims_since = Some(left);
            }
        }
        if let Some(since) = aims_since {
            path.waiting = Some((level, index, since));
        } else if has_open || path.marked[level] != Some(index) {
            path.marked.truncate(level + 1);
            path.marked[level] = Some(index);
            path.waiting = is_menu.then_some((level, index, time));
            // From one open menu to the next there is no wait.
            open = has_open && is_menu;
        } else if is_menu && path.waiting.is_none() {
            path.waiting = Some((level, index, time));
        }
    }
    if let Some((l, i, since)) = path.waiting
        && (l, i) == (level, index)
        && !open
    {
        let is_aiming = level + 1 < path.marked.len();
        let rest = since + if is_aiming { AIM_TIME } else { OPEN_DELAY } - time;
        if rest <= 0.0 {
            path.waiting = None;
            path.marked.truncate(level + 1);
            path.marked[level] = Some(index);
            open = is_menu;
        } else {
            // egui wakes up earlier by the time of one frame.
            context.request_repaint_after_secs((rest + frame_time) as f32);
        }
    }
    if open {
        path.waiting = None;
        path.marked.truncate(level + 1);
        path.marked[level] = Some(index);
        path.marked.push(None);
        path.aim = Some(Aim {
            level,
            from: pos,
            left: None,
        });
    }
}

fn height_of<T>(entry: &Entry<T>) -> f32 {
    match entry {
        Entry::Separator => SEPARATOR,
        _ => ROW,
    }
}

fn menu_size<T>(context: &Context, id: Id, entries: &[Entry<T>]) -> egui::Vec2 {
    let painter = context.layer_painter(egui::LayerId::new(Order::Foreground, id));
    let text_width = |text: &str, font: FontId| {
        let galley = painter.layout_no_wrap(text.to_owned(), font, egui::Color32::PLACEHOLDER);
        galley.size().x
    };
    let mut width: f32 = 130.0;
    let mut height = 2.0 * PADDING;
    for entry in entries {
        height += height_of(entry);
        let text = text_width(&entry.text().replace('&', ""), body());
        let extra = match entry {
            Entry::Item { shortcut, .. } if !shortcut.is_empty() => {
                text_width(shortcut, small()) + 36.0
            }
            Entry::Menu { .. } => 30.0,
            _ => 0.0,
        };
        width = width.max(LEFT + text + extra + 16.0);
    }
    vec2((width + 2.0 * PADDING).ceil(), height)
}

fn paint_entry<T>(
    painter: &Painter,
    theme: &Theme,
    row: Rect,
    entry: &Entry<T>,
    marked: bool,
    keyboard: bool,
) {
    let enabled = entry.can_be_chosen();
    if marked && enabled {
        painter.rect_filled(row, RADIUS, theme.hover);
        if theme.high_contrast {
            painter.rect_stroke(
                row,
                RADIUS,
                Stroke::new(1.0, theme.text),
                StrokeKind::Inside,
            );
        }
    }
    let color = if enabled {
        theme.text
    } else {
        theme.text_disabled
    };
    let left = Rect::from_min_size(row.min, vec2(LEFT - 4.0, row.height()));
    paint_text(
        painter,
        pos2(row.min.x + LEFT, row.center().y),
        entry.text(),
        color,
        keyboard,
    );
    match entry {
        Entry::Item {
            shortcut,
            icon,
            checked,
            ..
        } => {
            if *checked {
                icons::paint(painter, left, Icon::Check, 13.0, color);
            } else if let Some(icon) = icon {
                icons::paint(painter, left, *icon, 16.0, color);
            }
            painter.text(
                pos2(row.max.x - 10.0, row.center().y),
                Align2::RIGHT_CENTER,
                shortcut,
                FontId::new(FONT_SMALL, FontFamily::Proportional),
                if enabled {
                    theme.text_secondary
                } else {
                    theme.text_disabled
                },
            );
        }
        Entry::Menu { .. } => {
            let arrow =
                Rect::from_center_size(pos2(row.max.x - 14.0, row.center().y), vec2(FONT, FONT));
            icons::paint(
                painter,
                arrow,
                Icon::ChevronRight,
                11.0,
                theme.text_secondary,
            );
        }
        Entry::Separator => {}
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        platform::{SystemTheme, TextSmoothing},
        ui::theme::Scheme,
    };
    use egui::Event;

    /// Two entries with menus, the first with another one inside, and a plain one.
    struct Test {
        context: Context,
        theme: Theme,
        entries: Vec<Entry<u8>>,
        path: Path,
        time: f64,
    }

    impl Test {
        fn new() -> Self {
            let plain = || (0..6).map(|n| Entry::new(format!("plain {n}"), n));
            let mut inner: Vec<_> = plain().collect();
            inner.insert(1, Entry::menu("inner", plain().collect()));
            let system = SystemTheme {
                dark: true,
                high_contrast: None,
                accent: egui::Color32::WHITE,
                mica: false,
                text_scale: 1.0,
                animations: false,
                caret_blink: None,
                smoothing: TextSmoothing::default(),
            };
            let mut test = Self {
                context: Context::default(),
                theme: Theme::new(&system, true, Scheme::Standard),
                entries: vec![
                    Entry::menu("first", inner),
                    Entry::menu("second", plain().collect()),
                    Entry::new("third", 9),
                    Entry::new("fourth", 10),
                ],
                path: Path::new(false),
                time: 0.0,
            };
            test.frame(0.0, Vec::new());
            test.frame(0.0, Vec::new());
            test
        }

        fn frame(&mut self, seconds: f64, events: Vec<Event>) {
            self.time += seconds;
            let input = egui::RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(1000.0, 700.0))),
                time: Some(self.time),
                focused: true,
                events,
                ..egui::RawInput::default()
            };
            let anchor = Rect::from_min_size(pos2(10.0, 10.0), vec2(40.0, 20.0));
            let mut output = self.context.run_ui(input, |ui| {
                let (theme, path) = (&self.theme, &mut self.path);
                let id = Id::unique("test");
                show(ui.ctx(), theme, id, anchor, &self.entries, path);
            });
            output.textures_delta.clear();
        }

        /// Moves the mouse there in one frame.
        fn go(&mut self, pos: Pos2) {
            self.frame(0.008, vec![Event::PointerMoved(pos)]);
        }

        fn row(&self, level: usize, index: usize) -> Pos2 {
            let place = self.path.places[level];
            pos2(
                place.min.x + 40.0,
                place.min.y + PADDING + ROW * (index as f32 + 0.5),
            )
        }

        fn rest(&mut self) {
            self.frame(0.25, Vec::new());
        }
    }

    #[test]
    fn marks_follow_the_mouse_at_once() {
        let mut test = Test::new();
        for index in [2, 3, 1, 0, 3] {
            test.go(test.row(0, index));
            assert_eq!(test.path.marked, [Some(index)]);
        }
        test.go(test.row(0, 0));
        test.rest();
        assert_eq!(test.path.marked, [Some(0), None]);
        // Straight down, away from the open menu.
        test.go(test.row(0, 1));
        assert_eq!(test.path.marked, [Some(1), None], "the next menu is there");
        test.go(test.row(0, 3));
        assert_eq!(test.path.marked, [Some(3)]);
    }

    #[test]
    fn menus_in_menus_open_and_close() {
        let mut test = Test::new();
        test.go(test.row(0, 0));
        test.rest();
        // Again and again, because old states must not stay.
        for _ in 0..3 {
            test.go(test.row(1, 1));
            assert_eq!(test.path.marked, [Some(0), Some(1)]);
            test.rest();
            assert_eq!(test.path.marked, [Some(0), Some(1), None]);
            test.go(test.row(2, 4));
            assert_eq!(test.path.marked, [Some(0), Some(1), Some(4)]);
            test.go(test.row(1, 5));
            assert_eq!(test.path.marked, [Some(0), Some(5)]);
            test.go(test.row(1, 1));
            test.rest();
            test.go(test.row(2, 2));
            test.go(test.row(0, 0));
            assert_eq!(test.path.marked, [Some(0), None]);
        }
        test.go(test.row(1, 1));
        test.rest();
        test.go(test.row(2, 2));
        test.go(test.row(0, 2));
        assert_eq!(test.path.marked, [Some(2)]);
        test.go(test.row(0, 0));
        test.rest();
        assert_eq!(test.path.marked, [Some(0), None]);
    }

    #[test]
    fn the_way_to_an_open_menu_crosses_other_entries() {
        let mut test = Test::new();
        test.go(test.row(0, 0));
        test.rest();
        let from = test.row(0, 0);
        let to = test.row(1, 4);
        for step in 1..=10 {
            test.go(from + (to - from) * (step as f32 / 10.0));
            assert_eq!(test.path.marked[0], Some(0), "step {step}");
        }
        assert_eq!(test.path.marked, [Some(0), Some(4)]);

        // Who stops on the way means the entry there.
        test.go(from);
        test.go(from + (to - from) * 0.2);
        assert_eq!(test.path.marked, [Some(0), None]);
        test.rest();
        assert_eq!(test.path.marked, [Some(1), None]);
    }

    #[test]
    fn a_resting_mouse_leaves_the_keyboard_alone() {
        let mut test = Test::new();
        test.go(test.row(0, 2));
        let key = |key| Event::Key {
            key,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: egui::Modifiers::NONE,
        };
        test.frame(0.008, vec![key(Key::ArrowDown)]);
        test.rest();
        assert_eq!(test.path.marked, [Some(3)]);
    }
}
