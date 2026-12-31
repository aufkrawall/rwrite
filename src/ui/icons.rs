//! The symbols, drawn from lines and simple shapes on a grid of 16 by 16.

use std::f32::consts::{FRAC_PI_2, PI, TAU};

use egui::{Color32, Painter, Pos2, Rect, Shape, Stroke, pos2, vec2};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Icon {
    New,
    Open,
    Save,
    SaveAll,
    Print,
    Undo,
    Redo,
    Cut,
    Copy,
    Paste,
    Find,
    Replace,
    ReplaceAll,
    Settings,
    Close,
    Plus,
    Check,
    ChevronDown,
    ChevronRight,
    ArrowUp,
    ArrowDown,
    Back,
    Info,
    Warning,
    Error,
    Wrap,
    Numbers,
    Whitespace,
    Comment,
    Indent,
    Outdent,
    Bookmark,
    Reload,
    Folder,
    MatchCase,
    WholeWord,
    Wildcards,
    Regex,
    Selection,
    Minimize,
    Maximize,
    Restore,
    ZoomIn,
    ZoomOut,
    Spelling,
    Sort,
    FullScreen,
    Pin,
    Text,
    Pen,
    Keyboard,
    Window,
    Preview,
}

struct Grid<'a> {
    painter: &'a Painter,
    origin: Pos2,
    scale: f32,
    color: Color32,
    width: f32,
}

type Point = (f32, f32);

impl Grid<'_> {
    fn at(&self, (x, y): Point) -> Pos2 {
        self.origin + vec2(x, y) * self.scale
    }

    fn stroke(&self) -> Stroke {
        Stroke::new(self.width, self.color)
    }

    fn line(&self, points: &[Point]) {
        let points = points.iter().map(|point| self.at(*point)).collect();
        self.painter.add(Shape::line(points, self.stroke()));
    }

    fn closed(&self, points: &[Point]) {
        let points = points.iter().map(|point| self.at(*point)).collect();
        self.painter.add(Shape::closed_line(points, self.stroke()));
    }

    fn filled(&self, points: &[Point]) {
        let points = points.iter().map(|point| self.at(*point)).collect();
        self.painter
            .add(Shape::convex_polygon(points, self.color, Stroke::NONE));
    }

    /// Angles go clockwise from the right.
    fn arc(&self, center: Point, radius: f32, from: f32, to: f32) {
        let steps = ((to - from).abs() * 6.0).ceil().max(4.0) as usize;
        let points: Vec<Point> = (0..=steps)
            .map(|step| {
                let angle = from + (to - from) * step as f32 / steps as f32;
                (
                    center.0 + radius * angle.cos(),
                    center.1 + radius * angle.sin(),
                )
            })
            .collect();
        self.line(&points);
    }

    fn circle(&self, center: Point, radius: f32) {
        let radius = radius * self.scale;
        self.painter
            .circle_stroke(self.at(center), radius, self.stroke());
    }

    fn dot(&self, center: Point, radius: f32) {
        self.painter
            .circle_filled(self.at(center), radius * self.scale, self.color);
    }

    fn rect(&self, from: Point, to: Point, radius: f32) {
        let rect = Rect::from_min_max(self.at(from), self.at(to));
        self.painter.rect_stroke(
            rect,
            radius * self.scale,
            self.stroke(),
            egui::StrokeKind::Middle,
        );
    }

    fn letters(&self, center: Point, text: &str, size: f32) {
        self.painter.text(
            self.at(center),
            egui::Align2::CENTER_CENTER,
            text,
            egui::FontId::new(size * self.scale, super::theme::bold()),
            self.color,
        );
    }

    /// A sheet with a folded corner.
    fn sheet(&self) {
        self.closed(&[
            (3.5, 1.5),
            (9.5, 1.5),
            (12.5, 4.5),
            (12.5, 14.5),
            (3.5, 14.5),
        ]);
        self.line(&[(9.5, 1.5), (9.5, 4.5), (12.5, 4.5)]);
    }

    fn lens(&self) {
        self.circle((6.5, 6.5), 4.5);
        self.line(&[(9.8, 9.8), (14.0, 14.0)]);
    }

    /// Text lines from the left edge.
    fn text_lines(&self, lines: &[(f32, f32, f32)]) {
        for (y, from, to) in lines {
            self.line(&[(*from, *y), (*to, *y)]);
        }
    }
}

/// `rect` is the whole area; the symbol is in its middle.
pub fn paint(painter: &Painter, rect: Rect, icon: Icon, size: f32, color: Color32) {
    // On whole pixels, straight lines stay sharp.
    let pixels = painter.pixels_per_point();
    let snap = |value: f32| (value * pixels).round() / pixels;
    let corner = rect.center() - vec2(size, size) / 2.0;
    let width = (size / 16.0 * 1.15 * pixels).round().max(1.0) / pixels;
    let g = Grid {
        painter,
        origin: pos2(snap(corner.x), snap(corner.y)),
        scale: size / 16.0,
        color,
        width,
    };
    match icon {
        Icon::New => g.sheet(),
        Icon::Open => {
            g.line(&[
                (1.5, 12.5),
                (1.5, 3.5),
                (6.0, 3.5),
                (7.5, 5.5),
                (12.5, 5.5),
                (12.5, 7.5),
            ]);
            g.closed(&[(1.5, 13.0), (4.0, 7.5), (15.0, 7.5), (12.5, 13.0)]);
        }
        Icon::Folder => g.closed(&[
            (1.5, 13.0),
            (1.5, 3.0),
            (6.0, 3.0),
            (7.5, 5.0),
            (14.5, 5.0),
            (14.5, 13.0),
        ]),
        Icon::Save => {
            g.closed(&[
                (2.0, 2.0),
                (11.5, 2.0),
                (14.0, 4.5),
                (14.0, 14.0),
                (2.0, 14.0),
            ]);
            g.line(&[(5.0, 2.0), (5.0, 5.5), (10.5, 5.5), (10.5, 2.0)]);
            g.line(&[(4.5, 14.0), (4.5, 9.0), (11.5, 9.0), (11.5, 14.0)]);
        }
        Icon::SaveAll => {
            g.closed(&[
                (1.5, 4.5),
                (9.5, 4.5),
                (11.5, 6.5),
                (11.5, 14.5),
                (1.5, 14.5),
            ]);
            g.line(&[(3.8, 14.5), (3.8, 10.5), (9.2, 10.5), (9.2, 14.5)]);
            g.line(&[(4.5, 1.5), (12.3, 1.5), (14.5, 3.7), (14.5, 11.5)]);
        }
        Icon::Print => {
            g.line(&[(4.5, 5.5), (4.5, 1.5), (11.5, 1.5), (11.5, 5.5)]);
            g.line(&[
                (4.0, 11.5),
                (1.5, 11.5),
                (1.5, 5.5),
                (14.5, 5.5),
                (14.5, 11.5),
                (12.0, 11.5),
            ]);
            g.closed(&[(4.5, 9.5), (11.5, 9.5), (11.5, 14.5), (4.5, 14.5)]);
        }
        Icon::Undo | Icon::Redo => {
            let flip = |(x, y): Point| {
                if icon == Icon::Undo {
                    (x, y)
                } else {
                    (16.0 - x, y)
                }
            };
            let points = |points: &[Point]| points.iter().map(|p| flip(*p)).collect::<Vec<_>>();
            g.line(&points(&[(5.5, 2.0), (2.0, 5.5), (5.5, 9.0)]));
            let mut curve = vec![(2.0, 5.5), (9.5, 5.5)];
            curve.extend((0..=10).map(|step| {
                let angle = -FRAC_PI_2 + PI * step as f32 / 10.0;
                (9.5 + 4.25 * angle.cos(), 9.75 + 4.25 * angle.sin())
            }));
            curve.push((6.0, 14.0));
            g.line(&points(&curve));
        }
        Icon::Cut => {
            g.circle((4.0, 12.0), 2.1);
            g.circle((12.0, 12.0), 2.1);
            g.line(&[(5.2, 10.3), (11.5, 1.5)]);
            g.line(&[(10.8, 10.3), (4.5, 1.5)]);
        }
        Icon::Copy => {
            g.rect((5.5, 1.5), (13.5, 11.0), 1.5);
            g.line(&[
                (3.0, 4.5),
                (2.5, 5.0),
                (2.5, 14.0),
                (10.0, 14.0),
                (10.5, 13.5),
            ]);
        }
        Icon::Paste => {
            g.line(&[
                (5.0, 3.0),
                (2.5, 3.0),
                (2.5, 14.5),
                (13.5, 14.5),
                (13.5, 3.0),
                (11.0, 3.0),
            ]);
            g.rect((5.0, 1.5), (11.0, 4.5), 1.0);
            g.text_lines(&[(8.0, 5.0, 11.0), (11.0, 5.0, 9.0)]);
        }
        Icon::Find => g.lens(),
        Icon::ZoomIn | Icon::ZoomOut => {
            g.lens();
            g.line(&[(4.5, 6.5), (8.5, 6.5)]);
            if icon == Icon::ZoomIn {
                g.line(&[(6.5, 4.5), (6.5, 8.5)]);
            }
        }
        Icon::Replace | Icon::ReplaceAll => {
            g.line(&[(2.0, 7.0), (2.0, 4.5), (3.0, 3.5), (13.5, 3.5)]);
            g.line(&[(11.0, 1.0), (13.5, 3.5), (11.0, 6.0)]);
            g.line(&[(14.0, 9.0), (14.0, 11.5), (13.0, 12.5), (2.5, 12.5)]);
            g.line(&[(5.0, 10.0), (2.5, 12.5), (5.0, 15.0)]);
            if icon == Icon::ReplaceAll {
                g.line(&[(5.5, 8.0), (10.5, 8.0)]);
            }
        }
        Icon::Settings => {
            // A gear with eight teeth.
            let points: Vec<Point> = (0..32)
                .map(|step| {
                    let radius = if step % 4 < 2 { 6.9 } else { 5.1 };
                    let angle = TAU * (step as f32 - 0.5) / 32.0;
                    (8.0 + radius * angle.cos(), 8.0 + radius * angle.sin())
                })
                .collect();
            g.closed(&points);
            g.circle((8.0, 8.0), 2.2);
        }
        Icon::Close => {
            g.line(&[(3.5, 3.5), (12.5, 12.5)]);
            g.line(&[(12.5, 3.5), (3.5, 12.5)]);
        }
        Icon::Plus => {
            g.line(&[(8.0, 2.5), (8.0, 13.5)]);
            g.line(&[(2.5, 8.0), (13.5, 8.0)]);
        }
        Icon::Check => g.line(&[(2.5, 8.5), (6.2, 12.2), (13.5, 4.5)]),
        Icon::ChevronDown => g.line(&[(3.5, 6.0), (8.0, 10.5), (12.5, 6.0)]),
        Icon::ChevronRight => g.line(&[(6.0, 3.5), (10.5, 8.0), (6.0, 12.5)]),
        Icon::ArrowUp => {
            g.line(&[(8.0, 13.5), (8.0, 2.5)]);
            g.line(&[(3.5, 7.0), (8.0, 2.5), (12.5, 7.0)]);
        }
        Icon::ArrowDown => {
            g.line(&[(8.0, 2.5), (8.0, 13.5)]);
            g.line(&[(3.5, 9.0), (8.0, 13.5), (12.5, 9.0)]);
        }
        Icon::Back => {
            g.line(&[(13.5, 8.0), (2.5, 8.0)]);
            g.line(&[(7.0, 3.5), (2.5, 8.0), (7.0, 12.5)]);
        }
        Icon::Info => {
            g.circle((8.0, 8.0), 6.4);
            g.line(&[(8.0, 7.3), (8.0, 11.5)]);
            g.dot((8.0, 5.0), 0.9);
        }
        Icon::Warning => {
            g.closed(&[(8.0, 1.8), (14.8, 13.8), (1.2, 13.8)]);
            g.line(&[(8.0, 6.3), (8.0, 9.8)]);
            g.dot((8.0, 11.8), 0.8);
        }
        Icon::Error => {
            g.circle((8.0, 8.0), 6.4);
            g.line(&[(5.7, 5.7), (10.3, 10.3)]);
            g.line(&[(10.3, 5.7), (5.7, 10.3)]);
        }
        Icon::Wrap => {
            g.line(&[(1.5, 3.0), (14.5, 3.0)]);
            g.line(&[(1.5, 8.0), (12.0, 8.0)]);
            g.arc((12.0, 10.25), 2.25, -FRAC_PI_2, FRAC_PI_2);
            g.line(&[(12.0, 12.5), (8.0, 12.5)]);
            g.line(&[(10.0, 10.5), (8.0, 12.5), (10.0, 14.5)]);
            g.line(&[(1.5, 12.5), (5.0, 12.5)]);
        }
        Icon::Numbers => {
            g.line(&[(1.8, 3.0), (3.0, 2.0), (3.0, 6.5)]);
            g.line(&[
                (1.5, 10.0),
                (3.7, 10.0),
                (3.7, 11.5),
                (1.5, 14.0),
                (4.0, 14.0),
            ]);
            g.text_lines(&[(4.0, 6.5, 14.5), (8.0, 6.5, 14.5), (12.0, 6.5, 14.5)]);
        }
        Icon::Whitespace => {
            g.line(&[(9.5, 14.0), (9.5, 2.0), (14.0, 2.0)]);
            g.line(&[(12.5, 14.0), (12.5, 2.0)]);
            g.arc((9.5, 5.25), 3.25, FRAC_PI_2, PI + FRAC_PI_2);
            g.line(&[(9.5, 2.0), (6.5, 2.0)]);
        }
        Icon::Comment => {
            g.closed(&[
                (1.5, 2.5),
                (14.5, 2.5),
                (14.5, 11.5),
                (7.5, 11.5),
                (4.5, 14.3),
                (4.5, 11.5),
                (1.5, 11.5),
            ]);
            g.text_lines(&[(5.7, 4.5, 11.5), (8.3, 4.5, 9.0)]);
        }
        Icon::Indent | Icon::Outdent => {
            g.text_lines(&[
                (2.5, 1.5, 14.5),
                (6.2, 7.5, 14.5),
                (9.8, 7.5, 14.5),
                (13.5, 1.5, 14.5),
            ]);
            if icon == Icon::Indent {
                g.filled(&[(1.5, 5.2), (4.8, 8.0), (1.5, 10.8)]);
            } else {
                g.filled(&[(4.8, 5.2), (4.8, 10.8), (1.5, 8.0)]);
            }
        }
        Icon::Bookmark => g.closed(&[
            (4.0, 1.8),
            (12.0, 1.8),
            (12.0, 14.2),
            (8.0, 10.8),
            (4.0, 14.2),
        ]),
        Icon::Reload => {
            g.arc((8.0, 8.0), 5.7, -0.3, 1.6 * PI);
            g.line(&[(13.8, 2.2), (13.6, 6.3), (9.6, 5.9)]);
        }
        Icon::MatchCase => g.letters((8.0, 8.0), "Aa", 13.0),
        Icon::WholeWord => {
            g.letters((8.0, 6.3), "ab", 11.5);
            g.line(&[(1.5, 10.5), (1.5, 13.5), (14.5, 13.5), (14.5, 10.5)]);
        }
        Icon::Wildcards => g.letters((8.0, 8.0), "*?", 13.0),
        Icon::Regex => {
            g.dot((3.5, 12.0), 1.4);
            for turn in 0..3 {
                let angle = PI * turn as f32 / 3.0 + FRAC_PI_2;
                let (x, y) = (3.8 * angle.cos(), 3.8 * angle.sin());
                g.line(&[(10.0 - x, 6.0 - y), (10.0 + x, 6.0 + y)]);
            }
        }
        Icon::Selection => {
            g.text_lines(&[(3.0, 1.5, 14.5), (13.0, 1.5, 9.0)]);
            g.rect((1.5, 6.0), (14.5, 10.0), 0.8);
            g.line(&[(4.0, 8.0), (12.0, 8.0)]);
        }
        Icon::Minimize => g.line(&[(3.0, 8.0), (13.0, 8.0)]),
        Icon::Maximize => g.rect((3.0, 3.0), (13.0, 13.0), 1.5),
        Icon::Restore => {
            g.rect((3.0, 5.0), (11.0, 13.0), 1.5);
            g.line(&[(5.5, 3.0), (11.5, 3.0), (13.0, 4.5), (13.0, 10.5)]);
        }
        Icon::Spelling => {
            g.letters((7.0, 5.5), "abc", 10.0);
            g.line(&[(5.0, 11.5), (7.8, 14.3), (13.8, 8.3)]);
        }
        Icon::Sort => {
            g.text_lines(&[
                (3.0, 7.0, 14.5),
                (6.7, 7.0, 12.5),
                (10.4, 7.0, 10.5),
                (14.0, 7.0, 8.7),
            ]);
            g.line(&[(3.5, 2.0), (3.5, 13.8)]);
            g.line(&[(1.2, 11.5), (3.5, 13.8), (5.8, 11.5)]);
        }
        Icon::FullScreen => {
            for (x, y) in [(1.0, 1.0), (-1.0, 1.0), (1.0, -1.0), (-1.0, -1.0)] {
                let point = |a: f32, b: f32| (8.0 - x * a, 8.0 - y * b);
                g.line(&[point(6.0, 2.5), point(6.0, 6.0), point(2.5, 6.0)]);
            }
        }
        Icon::Pin => {
            g.closed(&[
                (5.5, 1.8),
                (10.5, 1.8),
                (10.0, 6.5),
                (12.5, 9.5),
                (3.5, 9.5),
                (6.0, 6.5),
            ]);
            g.line(&[(8.0, 9.5), (8.0, 14.5)]);
        }
        Icon::Text => {
            g.line(&[(2.5, 4.5), (2.5, 2.5), (13.5, 2.5), (13.5, 4.5)]);
            g.line(&[(8.0, 2.5), (8.0, 13.5)]);
            g.line(&[(5.8, 13.5), (10.2, 13.5)]);
        }
        Icon::Pen => {
            g.closed(&[
                (2.0, 14.0),
                (3.0, 10.3),
                (11.0, 2.3),
                (13.7, 5.0),
                (5.7, 13.0),
            ]);
            g.line(&[(9.2, 4.1), (11.9, 6.8)]);
        }
        Icon::Keyboard => {
            g.rect((1.0, 3.5), (15.0, 12.5), 1.5);
            for x in [4.0, 6.7, 9.3, 12.0] {
                g.dot((x, 6.3), 0.7);
            }
            g.line(&[(5.0, 9.7), (11.0, 9.7)]);
        }
        Icon::Preview => {
            // An eye.
            g.arc((8.0, 14.0), 9.2, -PI * 0.785, -PI * 0.215);
            g.arc((8.0, 2.0), 9.2, PI * 0.215, PI * 0.785);
            g.circle((8.0, 8.0), 2.0);
        }
        Icon::Window => {
            g.rect((1.5, 2.5), (14.5, 13.5), 1.5);
            g.line(&[(1.5, 5.7), (14.5, 5.7)]);
        }
    }
}
