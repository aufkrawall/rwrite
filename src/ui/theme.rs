//! All colors and sizes. The values for light and dark are those of the controls of Windows 11.

use std::collections::HashMap;

use egui::{
    Color32, Context, CornerRadius, FontFamily, FontId, Margin, Shadow, Stroke, Style as EguiStyle,
    TextStyle, Vec2, Visuals,
    epaint::{FontColorTransferFunction, LcdFilter},
    style::ScrollStyle,
    vec2,
};

use crate::{
    platform::{Hinting, SystemTheme},
    syntax::Style,
    ui::scroll::ScrollColors,
};

pub const MENU_BAR: f32 = 32.0;
pub const TAB_BAR: f32 = 36.0;
pub const TITLE_BAR: f32 = 40.0;
pub const STATUS_BAR: f32 = 26.0;
/// Of buttons and text fields.
pub const CONTROL: f32 = 30.0;
/// Of the symbols in buttons.
pub const ICON: f32 = 16.0;
/// The scroll bar with a small picture of the text.
pub const MINIMAP: f32 = 84.0;
/// On both sides of the picture.
pub const MINIMAP_MARGIN: f32 = 5.0;
/// The height of a line in it, if there is room.
pub const MINIMAP_LINE: f32 = 2.0;
/// The text beside it, where the mouse is: its size compared with the editor, its rows, and how
/// much of the text area it may cover.
pub const PREVIEW_SCALE: f32 = 0.75;
pub const PREVIEW_ROWS: usize = 15;
pub const PREVIEW_WIDTH: f32 = 0.6;
pub const PREVIEW_HEIGHT: f32 = 0.6;
pub const RADIUS: f32 = 4.0;
/// Of menus and dialogs.
pub const RADIUS_LARGE: f32 = 8.0;
pub const FONT: f32 = 14.0;
pub const FONT_SMALL: f32 = 12.0;
/// How strongly hair-thin letters are drawn a second time. Compared with DirectWrite, they are then
/// as strong as those of other fonts.
pub const THIN_FONT_BOOST: f32 = 0.8;

/// The sizes in the toolbar, which the user can choose.
#[derive(Clone, Copy, Debug)]
pub struct ToolbarSize {
    pub icon: f32,
    pub button: Vec2,
    pub height: f32,
    /// The space for a line between buttons.
    pub gap: f32,
}

impl ToolbarSize {
    pub fn new(percent: f32) -> Self {
        let icon = (ICON * percent / 100.0).round();
        // The space around the symbols grows slower than they do.
        let space = (icon / 2.0 + 8.0).round();
        let button = vec2(icon + space + 2.0, icon + space);
        Self {
            icon,
            button,
            height: button.y + 8.0,
            gap: (icon / 2.0 + 3.0).round(),
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Scheme {
    #[default]
    Standard,
    /// Less contrast.
    Soft,
    /// Paper and lamplight.
    Warm,
    /// Black or white, and strong colors.
    Clear,
}

impl Scheme {
    pub const ALL: [Self; 4] = [Self::Standard, Self::Soft, Self::Warm, Self::Clear];

    pub fn id(self) -> &'static str {
        match self {
            Self::Standard => "standard",
            Self::Soft => "soft",
            Self::Warm => "warm",
            Self::Clear => "clear",
        }
    }

    pub fn name(self) -> &'static str {
        let german = crate::i18n::is_german();
        match self {
            Self::Standard => "Standard",
            Self::Soft if german => "Sanft",
            Self::Soft => "Soft",
            Self::Warm => "Warm",
            Self::Clear if german => "Klar",
            Self::Clear => "Clear",
        }
    }
}

#[derive(Clone, Debug)]
pub struct Theme {
    pub dark: bool,
    pub high_contrast: bool,
    /// Mica is the background of the bars at the top.
    pub mica: bool,
    /// Title bar, menu, toolbar and status bar.
    pub chrome: Color32,
    /// Tabs that are not selected. The selected one has the color of the text area.
    pub tab: Color32,
    /// Around the selected tab, and below the others.
    pub tab_line: Color32,
    /// The text area and the active tab.
    pub content: Color32,
    pub text: Color32,
    pub text_secondary: Color32,
    pub text_disabled: Color32,
    pub control: Color32,
    pub control_hover: Color32,
    pub control_pressed: Color32,
    pub stroke: Color32,
    /// Around fields for text.
    pub stroke_strong: Color32,
    pub divider: Color32,
    /// Over any background.
    pub hover: Color32,
    pub pressed: Color32,
    pub menu: Color32,
    pub menu_stroke: Color32,
    pub card: Color32,
    pub card_stroke: Color32,
    pub dialog: Color32,
    pub dialog_footer: Color32,
    pub smoke: Color32,
    pub accent: Color32,
    pub accent_hover: Color32,
    pub on_accent: Color32,
    pub info: Color32,
    pub warning: Color32,
    pub error: Color32,
    pub editor: EditorColors,
}

#[derive(Clone, Debug)]
pub struct EditorColors {
    pub text: Color32,
    pub gutter: Color32,
    pub gutter_current: Color32,
    pub current_line: Color32,
    pub selection: Color32,
    pub selection_inactive: Color32,
    pub selected_text: Option<Color32>,
    pub found: Color32,
    pub occurrence: Color32,
    pub faint: Color32,
    pub changed: Color32,
    pub saved: Color32,
    pub scroll: ScrollColors,
    pub styles: HashMap<Style, Color32>,
}

const fn rgb(value: u32) -> Color32 {
    Color32::from_rgb((value >> 16) as u8, (value >> 8) as u8, value as u8)
}

fn white(percent: f32) -> Color32 {
    Color32::from_white_alpha((percent * 2.55).round() as u8)
}

fn black(percent: f32) -> Color32 {
    Color32::from_black_alpha((percent * 2.55).round() as u8)
}

/// `part` of `b` over `a`.
fn mix(a: Color32, b: Color32, part: f32) -> Color32 {
    let channel =
        |a: u8, b: u8| (f32::from(a) + (f32::from(b) - f32::from(a)) * part).round() as u8;
    Color32::from_rgb(
        channel(a.r(), b.r()),
        channel(a.g(), b.g()),
        channel(a.b(), b.b()),
    )
}

/// Comment, string, escape, number, keyword, type, function, constant, preprocessor, variable,
/// key, tag, heading, code, link.
type Palette = [u32; 15];

struct SchemeColors {
    background: Color32,
    text: Color32,
    palette: [Color32; 15],
    dark: bool,
    /// Whether the user has changed the brightness or the contrast.
    adjusted: Option<Adjusted>,
}

struct Adjusted {
    /// The background that the colors of the scheme were made for.
    original: Color32,
    contrast: f32,
}

/// The colors of the text area as the user has chosen them. Both numbers are percentages, and 100
/// leaves the scheme as it is.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TextColors {
    pub scheme: Scheme,
    pub brightness: f32,
    pub contrast: f32,
}

impl From<Scheme> for TextColors {
    fn from(scheme: Scheme) -> Self {
        Self {
            scheme,
            brightness: 100.0,
            contrast: 100.0,
        }
    }
}

/// How far 0 or 200 % move the brightness of the background, as a part of the whole range. Moving
/// it, unlike multiplying it, also works for black.
const BRIGHTNESS_RANGE: f32 = 0.25;
/// Text never has less contrast than this, unless the scheme itself does.
const LEAST_CONTRAST: f32 = 2.0;

fn brighter(color: Color32, percent: f32) -> Color32 {
    let change = (percent / 100.0 - 1.0) * BRIGHTNESS_RANGE * 255.0;
    let channel = |value: u8| (f32::from(value) + change).round().clamp(0.0, 255.0) as u8;
    Color32::from_rgb(channel(color.r()), channel(color.g()), channel(color.b()))
}

impl SchemeColors {
    fn new(colors: TextColors, dark: bool) -> Self {
        let (background, text, palette) = scheme_colors(colors.scheme, dark);
        let original = rgb(background);
        let mut result = Self {
            background: brighter(original, colors.brightness),
            text: rgb(text),
            palette: palette.map(rgb),
            dark,
            adjusted: (colors != colors.scheme.into()).then_some(Adjusted {
                original,
                contrast: colors.contrast / 100.0,
            }),
        };
        result.text = result.adjust(result.text);
        result.palette = result.palette.map(|color| result.adjust(color));
        result
    }

    /// Gives a color the same contrast with the new background as it had with the original one,
    /// times what the user wants. Black and white are the limits.
    fn adjust(&self, color: Color32) -> Color32 {
        let Some(adjusted) = &self.adjusted else {
            return color;
        };
        // Below 1, the color would be on the wrong side of the background.
        let ratio = |color: Color32, background: Color32| {
            let (color, background) = (luminance(color) + 0.05, luminance(background) + 0.05);
            if self.dark {
                color / background
            } else {
                background / color
            }
        };
        let before = ratio(color, adjusted.original);
        let wanted = 1.0 + (before - 1.0) * adjusted.contrast;
        let wanted = wanted.max(LEAST_CONTRAST.min(before));
        let limit = rgb(if self.dark { 0xFFFFFF } else { 0x000000 });
        let end = if ratio(color, self.background) < wanted {
            limit
        } else {
            self.background
        };
        // The contrast changes evenly on the way to `end`, so halving the distance finds it.
        let is_enough = |color| wanted <= ratio(color, self.background);
        let (mut near, mut far) = (0.0, 1.0);
        for _ in 0..10 {
            let middle = (near + far) / 2.0;
            if is_enough(mix(color, end, middle)) == (end == limit) {
                far = middle;
            } else {
                near = middle;
            }
        }
        mix(color, end, if end == limit { far } else { near })
    }
}

/// Background, text and the other colors.
#[rustfmt::skip]
fn scheme_colors(scheme: Scheme, dark: bool) -> (u32, u32, Palette) {
    match (scheme, dark) {
        (Scheme::Standard, true) => (0x272727, 0xFFFFFF, [
            0x9CC79C, 0xF5BA9A, 0xF7DA9C, 0xCBE6BD, 0x8ACBFF, 0x78E2CD, 0xF0F0BC, 0x9ADAFA,
            0xDDB0E8, 0xC2E4FC, 0xB4E0FF, 0x8ACBFF, 0x9AD2FF, 0xE8C3A5, 0x80C8FF,
        ]),
        (Scheme::Standard, false) => (0xFFFFFF, 0x1B1B1B, [
            0x4B7F4B, 0xA3391A, 0xB06A00, 0x116644, 0x0451A5, 0x1F7A8C, 0x795E26, 0x0A5FA8,
            0x8A3A9C, 0x1F4F86, 0x0A5FA8, 0x0451A5, 0x0451A5, 0x8F4A1E, 0x0067C0,
        ]),
        (Scheme::Soft, true) => (0x2B2E33, 0xC3C8CF, [
            0x7C8A78, 0xB9A07E, 0xC9B48B, 0xA9B98F, 0x86A8CC, 0x7FB0A8, 0xBDB48B, 0x8FAFC4,
            0xA892B5, 0xA5BACB, 0x9AB8CF, 0x86A8CC, 0x9AB8D6, 0xB3A088, 0x86AED4,
        ]),
        (Scheme::Soft, false) => (0xF5F6F8, 0x3B4048, [
            0x7A8A76, 0x9A6A48, 0x9A7A3C, 0x5C7A50, 0x4A6E9A, 0x4C7F7A, 0x7F7040, 0x4F7592,
            0x7F6290, 0x54708A, 0x4F7592, 0x4A6E9A, 0x4A6E9A, 0x8A6A4C, 0x3F74B0,
        ]),
        (Scheme::Warm, true) => (0x2A2521, 0xE6D9C6, [
            0x94866F, 0xB5BD68, 0xE0A85C, 0xD79FB4, 0xE58C6C, 0xE3B565, 0xD8C077, 0xD79FB4,
            0x8DB6A5, 0xA3C0B4, 0x8DB6A5, 0xE58C6C, 0xE3B565, 0xC2A878, 0x86B4C9,
        ]),
        (Scheme::Warm, false) => (0xFBF4E6, 0x45392B, [
            0x7F7055, 0x6B7A1E, 0xA8681A, 0x99476B, 0xA8442A, 0x8F6712, 0x7C6320, 0x99476B,
            0x3F7566, 0x4E6E62, 0x3F7566, 0xA8442A, 0x8F6712, 0x84602C, 0x2F6E8F,
        ]),
        (Scheme::Clear, true) => (0x000000, 0xFFFFFF, [
            0x7CCB7C, 0xFFB38A, 0xFFE08A, 0xC5F0A8, 0x7CC4FF, 0x6CE8D0, 0xFFF3A0, 0x9ADCFF,
            0xE6A8F5, 0xC8E8FF, 0xB0E0FF, 0x7CC4FF, 0x9AD2FF, 0xFFC8A0, 0x80C8FF,
        ]),
        (Scheme::Clear, false) => (0xFFFFFF, 0x000000, [
            0x226B22, 0x8F1D00, 0x8A4B00, 0x00533A, 0x003C9E, 0x005B6E, 0x5E4300, 0x004A8C,
            0x6F1385, 0x103C70, 0x004A8C, 0x003C9E, 0x003C9E, 0x73340A, 0x0050B0,
        ]),
    }
}

impl Theme {
    pub fn new(system: &SystemTheme, dark: bool, colors: impl Into<TextColors>) -> Self {
        if let Some(colors) = system.high_contrast {
            return Self::high_contrast(colors);
        }
        let colors = SchemeColors::new(colors.into(), dark);
        let content = colors.background;
        let accent = accent_for(system.accent, system.dark, dark);
        let mut theme = if dark {
            Self {
                dark,
                high_contrast: false,
                mica: false,
                chrome: rgb(0x202020),
                tab: rgb(0x161616),
                tab_line: rgb(0x454545),
                content,
                text: rgb(0xFFFFFF),
                text_secondary: rgb(0xC8C8C8),
                text_disabled: rgb(0x7A7A7A),
                control: white(6.0),
                control_hover: white(9.0),
                control_pressed: white(3.3),
                stroke: white(10.0),
                stroke_strong: white(18.0),
                divider: white(8.4),
                hover: white(6.0),
                pressed: white(4.0),
                menu: rgb(0x2C2C2C),
                menu_stroke: rgb(0x3A3A3A),
                card: white(5.1),
                card_stroke: black(10.0),
                dialog: rgb(0x2B2B2B),
                dialog_footer: rgb(0x202020),
                smoke: black(30.0),
                accent,
                accent_hover: mix(accent, rgb(0x202020), 0.1),
                on_accent: rgb(0x000000),
                info: accent,
                warning: rgb(0xFCE100),
                error: rgb(0xFF99A4),
                editor: editor_colors(&colors, dark, accent),
            }
        } else {
            Self {
                dark,
                high_contrast: false,
                mica: false,
                chrome: rgb(0xF3F3F3),
                tab: rgb(0xE2E2E2),
                tab_line: rgb(0xC4C4C4),
                content,
                text: rgb(0x1B1B1B),
                text_secondary: rgb(0x5D5D5D),
                text_disabled: rgb(0x9B9B9B),
                control: white(70.0),
                control_hover: rgb(0xF6F6F6),
                control_pressed: rgb(0xF0F0F0),
                stroke: black(14.0),
                stroke_strong: black(26.0),
                divider: black(8.0),
                hover: black(3.7),
                pressed: black(2.4),
                menu: rgb(0xF9F9F9),
                menu_stroke: rgb(0xDADADA),
                card: white(70.0),
                card_stroke: black(5.8),
                dialog: rgb(0xFFFFFF),
                dialog_footer: rgb(0xF3F3F3),
                smoke: black(30.0),
                accent,
                accent_hover: mix(accent, rgb(0xFFFFFF), 0.1),
                on_accent: rgb(0xFFFFFF),
                info: accent,
                warning: rgb(0x9D5D00),
                error: rgb(0xC42B1C),
                editor: editor_colors(&colors, dark, accent),
            }
        };
        // Text on the accent color must be readable, whatever the user has chosen.
        if (luminance(theme.accent) > 0.4) != dark {
            theme.on_accent = if dark { rgb(0xFFFFFF) } else { rgb(0x000000) };
        }
        theme
    }

    fn high_contrast(colors: crate::platform::HighContrast) -> Self {
        let crate::platform::HighContrast {
            background,
            text,
            selection,
            selected_text,
            disabled,
            link,
        } = colors;
        Self {
            dark: luminance(background) < 0.5,
            high_contrast: true,
            mica: false,
            chrome: background,
            tab: background,
            tab_line: text,
            content: background,
            text,
            text_secondary: text,
            text_disabled: disabled,
            control: background,
            control_hover: mix(background, selection, 0.4),
            control_pressed: mix(background, selection, 0.6),
            stroke: text,
            stroke_strong: text,
            divider: text,
            hover: selection.gamma_multiply(0.4),
            pressed: selection.gamma_multiply(0.6),
            menu: background,
            menu_stroke: text,
            card: background,
            card_stroke: text,
            dialog: background,
            dialog_footer: background,
            smoke: black(60.0),
            accent: selection,
            accent_hover: selection,
            on_accent: selected_text,
            info: link,
            warning: text,
            error: text,
            editor: EditorColors {
                text,
                gutter: text,
                gutter_current: link,
                current_line: Color32::TRANSPARENT,
                selection,
                selection_inactive: mix(background, selection, 0.5),
                selected_text: Some(selected_text),
                found: mix(background, link, 0.5),
                occurrence: mix(background, link, 0.3),
                faint: disabled,
                changed: link,
                saved: disabled,
                scroll: ScrollColors {
                    track: mix(background, text, 0.2),
                    thumb: text,
                    active: selection,
                    view: selection.gamma_multiply(0.35),
                    view_line: text,
                },
                styles: HashMap::new(),
            },
        }
    }

    /// The same with bars that show Mica.
    pub fn with_mica(mut self) -> Self {
        if !self.high_contrast {
            self.mica = true;
            // Shades instead of colors, so that the other tabs show it as well.
            self.tab = if self.dark { black(25.0) } else { black(6.0) };
            self.tab_line = if self.dark { white(16.0) } else { black(18.0) };
        }
        self
    }

    /// What the window has where nothing is drawn.
    pub fn background(&self) -> Color32 {
        if self.mica {
            Color32::TRANSPARENT
        } else {
            self.chrome
        }
    }

    /// The same while another window has the keyboard: the text of the program is paler, and gray
    /// replaces the accent color.
    pub fn without_focus(mut self) -> Self {
        self.editor.selection = self.editor.selection_inactive;
        if self.high_contrast {
            self.editor.scroll.view = Color32::TRANSPARENT;
            self.editor.scroll.view_line = self.text_disabled;
            return self;
        }
        let gray = mix(self.chrome, self.text, 0.6);
        self.accent = gray;
        self.accent_hover = mix(gray, self.chrome, 0.1);
        self.on_accent = rgb(if self.dark { 0x000000 } else { 0xFFFFFF });
        self.text = mix(self.chrome, self.text, 0.68);
        self.text_secondary = mix(self.chrome, self.text_secondary, 0.85);
        let scroll = &mut self.editor.scroll;
        let text = self.editor.text;
        scroll.thumb = mix(self.content, text, 0.5);
        scroll.view = text.gamma_multiply(0.09);
        scroll.view_line = text.gamma_multiply(0.3);
        self
    }

    /// Everything that egui draws by itself, such as text fields and tooltips.
    pub fn apply(&self, context: &Context, system: &SystemTheme) {
        let smoothing = &system.smoothing;
        let mut visuals = if self.dark {
            Visuals::dark()
        } else {
            Visuals::light()
        };
        visuals.override_text_color = Some(self.text);
        visuals.panel_fill = self.chrome;
        visuals.window_fill = self.menu;
        visuals.extreme_bg_color = self.content;
        visuals.window_stroke = Stroke::new(1.0, self.menu_stroke);
        visuals.window_corner_radius = CornerRadius::same(RADIUS_LARGE as u8);
        visuals.menu_corner_radius = CornerRadius::same(RADIUS_LARGE as u8);
        visuals.popup_shadow = self.shadow();
        visuals.window_shadow = self.shadow();
        visuals.selection.bg_fill = self.editor.selection;
        visuals.selection.stroke = Stroke::new(1.0, self.text);
        visuals.hyperlink_color = self.info;
        visuals.text_cursor.stroke = Stroke::new(1.0, self.text);
        visuals.text_cursor.blink = system.caret_blink.is_some();
        for widget in [
            &mut visuals.widgets.noninteractive,
            &mut visuals.widgets.inactive,
            &mut visuals.widgets.hovered,
            &mut visuals.widgets.active,
            &mut visuals.widgets.open,
        ] {
            widget.corner_radius = CornerRadius::same(RADIUS as u8);
            widget.expansion = 0.0;
            widget.fg_stroke = Stroke::new(1.0, self.text);
            widget.bg_stroke = Stroke::new(1.0, self.stroke);
        }
        let text = &mut visuals.text_options;
        text.color_transfer_function = FontColorTransferFunction::AtBlend;
        text.subpixel = smoothing.subpixel;
        text.cleartype_level = smoothing.cleartype_level;
        // Like the profile "Sharp" of Trusty Task Man: a narrow filter, and strokes that are a
        // little thinner than those of Windows.
        text.lcd_filter = LcdFilter::LIGHT;
        if self.dark {
            text.text_gamma = (smoothing.gamma * 0.72).max(1.0);
            text.text_contrast = 0.0;
            text.text_grayscale_contrast = 0.0;
        } else {
            text.text_gamma = smoothing.gamma;
            text.text_contrast = (smoothing.contrast - 0.5).max(0.0);
            text.text_grayscale_contrast = (smoothing.grayscale_contrast - 0.5).max(0.0);
        }
        text.font_hinting = smoothing.hinting != Hinting::None;
        // Quarters of a pixel keep the gaps between letters even.
        text.subpixel_binning = smoothing.hinting != Hinting::Full;

        let mut style = EguiStyle {
            visuals,
            ..EguiStyle::default()
        };
        style.animation_time = if system.animations { 0.12 } else { 0.0 };
        style.text_styles = [
            (TextStyle::Body, FontId::new(FONT, FontFamily::Proportional)),
            (
                TextStyle::Button,
                FontId::new(FONT, FontFamily::Proportional),
            ),
            (
                TextStyle::Small,
                FontId::new(FONT_SMALL, FontFamily::Proportional),
            ),
            (TextStyle::Heading, FontId::new(20.0, bold())),
            (
                TextStyle::Monospace,
                FontId::new(FONT, FontFamily::Monospace),
            ),
        ]
        .into();
        style.spacing.item_spacing = egui::vec2(8.0, 6.0);
        style.spacing.menu_margin = Margin::symmetric(10, 7);
        style.spacing.scroll = ScrollStyle::floating();
        style.interaction.tooltip_delay = 0.6;
        style.interaction.selectable_labels = false;
        context.set_theme(if self.dark {
            egui::Theme::Dark
        } else {
            egui::Theme::Light
        });
        context.all_styles_mut(|target| *target = style.clone());
        context.options_mut(|options| {
            options.zoom_with_keyboard = false;
            options.input_options.line_scroll_speed = 20.0;
        });
    }

    pub fn shadow(&self) -> Shadow {
        if self.high_contrast {
            return Shadow::NONE;
        }
        Shadow {
            offset: [0, 6],
            blur: 16,
            spread: 0,
            color: black(if self.dark { 34.0 } else { 15.0 }),
        }
    }
}

/// The font for headings.
pub fn bold() -> FontFamily {
    FontFamily::Name("bold".into())
}

fn luminance(color: Color32) -> f32 {
    let linear = egui::Rgba::from(color);
    0.2126 * linear.r() + 0.7152 * linear.g() + 0.0722 * linear.b()
}

fn contrast(a: Color32, b: Color32) -> f32 {
    let (a, b) = (luminance(a) + 0.05, luminance(b) + 0.05);
    a.max(b) / a.min(b)
}

/// As much of the accent color as the text on it allows.
fn selection_color(background: Color32, text: Color32, accent: Color32, dark: bool) -> Color32 {
    let mut part = if dark { 0.38 } else { 0.28 };
    loop {
        let color = mix(background, accent, part);
        if part < 0.1 || 3.6 < contrast(color, text) {
            return color;
        }
        part -= 0.02;
    }
}

/// The system gives a light shade for dark mode and a dark one for light mode. If the program
/// uses the other mode, the shade has to be changed.
fn accent_for(accent: Color32, system_is_dark: bool, dark: bool) -> Color32 {
    match (system_is_dark, dark) {
        (true, false) => mix(accent, rgb(0x000000), 0.45),
        (false, true) => mix(accent, rgb(0xFFFFFF), 0.45),
        _ => accent,
    }
}

fn editor_colors(colors: &SchemeColors, dark: bool, accent: Color32) -> EditorColors {
    let (background, text) = (colors.background, colors.text);
    let [
        comment,
        string,
        escape,
        number,
        keyword,
        kind,
        function,
        constant,
        preprocessor,
        variable,
        key,
        tag,
        heading,
        code,
        link,
    ] = colors.palette;
    let (added, removed, warning, error) = if dark {
        (0x8CCB8C, 0xF09A9A, 0xF0CB6C, 0xFF8A8A)
    } else {
        (0x1F7A1F, 0xB3261E, 0x8A5A00, 0xB3261E)
    };
    let [added, removed, warning, error] =
        [added, removed, warning, error].map(|color| colors.adjust(rgb(color)));
    EditorColors {
        text,
        gutter: mix(background, text, 0.42),
        gutter_current: mix(background, text, 0.85),
        current_line: mix(background, text, if dark { 0.05 } else { 0.035 }),
        selection: selection_color(background, text, accent, dark),
        selection_inactive: mix(background, text, 0.16),
        selected_text: None,
        found: mix(
            background,
            rgb(if dark { 0xC98A1E } else { 0xFFC83D }),
            0.55,
        ),
        occurrence: mix(background, text, 0.14),
        faint: mix(background, text, 0.17),
        changed: rgb(if dark { 0xD6A33A } else { 0xE0A100 }),
        saved: rgb(if dark { 0x5FA35F } else { 0x6BB06B }),
        scroll: ScrollColors {
            track: mix(background, text, if dark { 0.09 } else { 0.06 }),
            thumb: mix(background, text, 0.62),
            active: mix(background, text, 0.85),
            view: accent.gamma_multiply(0.18),
            view_line: accent.gamma_multiply(0.75),
        },
        styles: [
            (Style::Comment, comment),
            (Style::String, string),
            (Style::Escape, escape),
            (Style::Number, number),
            (Style::Keyword, keyword),
            (Style::Type, kind),
            (Style::Function, function),
            (Style::Constant, constant),
            (Style::Preprocessor, preprocessor),
            (Style::Variable, variable),
            (Style::Key, key),
            (Style::Tag, tag),
            (Style::Heading, heading),
            (Style::Strong, heading),
            (Style::Emphasis, text),
            (Style::Code, code),
            (Style::Link, link),
            (Style::Added, added),
            (Style::Removed, removed),
            (Style::Warning, warning),
            (Style::Error, error),
        ]
        .into(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::platform::TextSmoothing;

    #[test]
    fn text_is_sharp_and_keeps_the_choice_of_the_system() {
        use egui::epaint::text::SubpixelMode;
        let context = Context::default();
        let mut system = SystemTheme {
            dark: true,
            high_contrast: None,
            accent: rgb(0x60CDFF),
            mica: false,
            text_scale: 1.0,
            animations: true,
            caret_blink: None,
            smoothing: TextSmoothing::default(),
        };
        for dark in [false, true] {
            for subpixel in [SubpixelMode::Off, SubpixelMode::Rgb, SubpixelMode::Bgr] {
                system.smoothing.subpixel = subpixel;
                Theme::new(&system, dark, Scheme::Standard).apply(&context, &system);
                let text = context.global_style().visuals.text_options;
                assert_eq!(
                    (text.subpixel, text.lcd_filter),
                    (subpixel, LcdFilter::LIGHT)
                );
                assert_eq!(text.text_contrast, 0.0);
                assert!(text.font_hinting && text.subpixel_binning);
                assert_eq!(text.text_gamma < 1.5, dark);
            }
        }
    }

    fn system(dark: bool) -> SystemTheme {
        SystemTheme {
            dark,
            high_contrast: None,
            accent: rgb(if dark { 0x60CDFF } else { 0x005FB8 }),
            mica: false,
            text_scale: 1.0,
            animations: true,
            caret_blink: None,
            smoothing: TextSmoothing::default(),
        }
    }

    #[test]
    fn brightness_and_contrast_do_not_get_in_each_others_way() {
        for (dark, scheme) in [false, true]
            .into_iter()
            .flat_map(|dark| Scheme::ALL.map(|scheme| (dark, scheme)))
        {
            let theme = |brightness, contrast| {
                let colors = TextColors {
                    scheme,
                    brightness,
                    contrast,
                };
                Theme::new(&system(dark), dark, colors)
            };
            let what = format!("{scheme:?}, dark {dark}");
            let usual = theme(100.0, 100.0);
            let same = Theme::new(&system(dark), dark, scheme);
            assert_eq!(usual.content, same.content);
            assert_eq!(usual.editor.styles, same.editor.styles);

            // The colors, with their contrast.
            let all = |theme: &Theme| {
                let mut all: Vec<_> = theme.editor.styles.iter().collect();
                all.sort_by_key(|(style, _)| **style as u8);
                let styles = all.into_iter().map(|(_, color)| *color);
                std::iter::once(theme.editor.text)
                    .chain(styles)
                    .map(|color| (color, contrast(color, theme.content)))
                    .collect::<Vec<_>>()
            };
            let limit = if dark { Color32::WHITE } else { Color32::BLACK };
            for brightness in [0.0, 50.0, 150.0, 200.0] {
                let changed = theme(brightness, 100.0);
                let is_brighter = luminance(usual.content) < luminance(changed.content);
                let is_limit = [Color32::BLACK, Color32::WHITE].contains(&usual.content);
                assert!(is_brighter == (100.0 < brightness) || is_limit, "{what}");
                for ((_, before), (color, after)) in all(&usual).into_iter().zip(all(&changed)) {
                    let is_kept = (after / before - 1.0).abs() < 0.06;
                    assert!(
                        is_kept || color == limit && after < before,
                        "{what}, brightness {brightness}: {before} to {after}, {color:?}"
                    );
                }
            }
            for brightness in [0.0, 100.0, 200.0] {
                let steps = [50.0, 100.0, 150.0, 200.0].map(|c| all(&theme(brightness, c)));
                for pair in steps.windows(2) {
                    for ((_, less), (color, more)) in pair[0].iter().zip(&pair[1]) {
                        assert!(less < more || *color == limit, "{what}: {less} to {more}");
                        assert!(1.9 < *less, "{what}: {less} cannot be read");
                    }
                }
            }
        }
        // The user has chosen the colors of high contrast for all programs.
        let mut system = system(true);
        system.high_contrast = Some(crate::platform::HighContrast {
            background: Color32::BLACK,
            text: Color32::YELLOW,
            selection: Color32::BLUE,
            selected_text: Color32::WHITE,
            disabled: Color32::GREEN,
            link: Color32::RED,
        });
        let colors = TextColors {
            scheme: Scheme::Standard,
            brightness: 200.0,
            contrast: 50.0,
        };
        let theme = Theme::new(&system, true, colors);
        assert_eq!(
            (theme.content, theme.editor.text),
            (Color32::BLACK, Color32::YELLOW)
        );
    }

    /// Text must stay readable in every scheme, whatever accent color the user has.
    #[test]
    fn all_colors_can_be_read() {
        let mut bad = Vec::new();
        for dark in [false, true] {
            for accent in [
                0x60CDFF, 0x005FB8, 0xFFB900, 0x107C10, 0xE81123, 0x000000, 0xFFFFFF,
            ] {
                let system = SystemTheme {
                    dark,
                    high_contrast: None,
                    accent: rgb(accent),
                    mica: false,
                    text_scale: 1.0,
                    animations: true,
                    caret_blink: None,
                    smoothing: TextSmoothing::default(),
                };
                for scheme in Scheme::ALL {
                    let theme = Theme::new(&system, dark, scheme);
                    let pale = theme.clone().without_focus();
                    let mut check = |what: String, a, b, least| {
                        let found = contrast(a, b);
                        if found < least {
                            bad.push(format!(
                                "{what}: {found:.2} < {least}, {scheme:?}, dark {dark}, accent {accent:06x}"
                            ));
                        }
                    };
                    let least = if scheme == Scheme::Soft { 3.0 } else { 4.0 };
                    check("pale text".into(), pale.text, pale.chrome, 5.0);
                    check("pale secondary".into(), pale.text_secondary, pale.tab, 3.5);
                    check("pale accent".into(), pale.on_accent, pale.accent, 4.0);
                    let editor = &theme.editor;
                    for (style, color) in &editor.styles {
                        check(format!("{style:?}"), *color, theme.content, least);
                    }
                    check("text".into(), editor.text, theme.content, 5.0);
                    check("selected".into(), editor.text, editor.selection, 3.5);
                    check("gutter".into(), editor.gutter, theme.content, 2.0);
                    let scroll = editor.scroll;
                    check("scroll bar".into(), scroll.thumb, scroll.track, 3.0);
                    check(
                        "scroll bar, active".into(),
                        scroll.active,
                        scroll.track,
                        3.0,
                    );
                    check("accent".into(), theme.on_accent, theme.accent, 4.0);
                    check("secondary".into(), theme.text_secondary, theme.chrome, 4.5);
                    check("tab".into(), theme.text_secondary, theme.tab, 4.5);
                    check("tab line".into(), theme.tab_line, theme.chrome, 1.5);
                }
            }
        }
        assert!(bad.is_empty(), "{}", bad.join("\n"));
    }
}
