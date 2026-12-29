use egui::{Color32, CornerRadius, Stroke, Visuals};

use crate::config::BoardTheme;

pub const BG_BASE: Color32 = Color32::from_rgb(0x0D, 0x11, 0x17);
pub const BG_SURFACE: Color32 = Color32::from_rgb(0x16, 0x1B, 0x22);
pub const BG_ELEVATED: Color32 = Color32::from_rgb(0x1C, 0x22, 0x2B);
pub const BG_CHART: Color32 = Color32::from_rgb(0x0F, 0x14, 0x1B);
pub const BORDER: Color32 = Color32::from_rgb(0x30, 0x36, 0x3D);
pub const BORDER_SUBTLE: Color32 = Color32::from_rgb(0x23, 0x29, 0x32);
pub const ACCENT_RED: Color32 = Color32::from_rgb(0xE2, 0x21, 0x1C);
pub const ACCENT_RED_HOVER: Color32 = Color32::from_rgb(0xC9, 0x1B, 0x16);
pub const TEXT_PRIMARY: Color32 = Color32::from_rgb(0xF0, 0xF6, 0xFC);
pub const TEXT_SECONDARY: Color32 = Color32::from_rgb(0x8B, 0x94, 0x9E);
pub const TEXT_MUTED: Color32 = Color32::from_rgb(0x65, 0x6D, 0x76);
pub const GREEN: Color32 = Color32::from_rgb(0x4A, 0xDE, 0x80);
pub const AMBER: Color32 = Color32::from_rgb(0xD2, 0x99, 0x22);
pub const INFO_BLUE: Color32 = Color32::from_rgb(0x58, 0xA6, 0xFF);

#[derive(Debug, Clone, Copy)]
pub struct BoardColors {
    pub light: Color32,
    pub dark: Color32,
    pub last_light: Color32,
    pub last_dark: Color32,
    pub selected: Color32,
}

pub fn board_colors(theme: BoardTheme) -> BoardColors {
    match theme {
        BoardTheme::Slate => BoardColors {
            light: Color32::from_rgb(0x9A, 0xA8, 0xB6),
            dark: Color32::from_rgb(0x4F, 0x61, 0x73),
            last_light: Color32::from_rgb(0xB8, 0xC2, 0x7D),
            last_dark: Color32::from_rgb(0x74, 0x85, 0x4D),
            selected: Color32::from_rgba_unmultiplied(0xE2, 0x21, 0x1C, 90),
        },
        BoardTheme::Graphite => BoardColors {
            light: Color32::from_rgb(0x9C, 0xA3, 0xAF),
            dark: Color32::from_rgb(0x4B, 0x52, 0x5C),
            last_light: Color32::from_rgb(0xB5, 0xBC, 0x84),
            last_dark: Color32::from_rgb(0x73, 0x7F, 0x52),
            selected: Color32::from_rgba_unmultiplied(0xE2, 0x21, 0x1C, 90),
        },
        BoardTheme::Emerald => BoardColors {
            light: Color32::from_rgb(0xB8, 0xC9, 0xBC),
            dark: Color32::from_rgb(0x46, 0x66, 0x55),
            last_light: Color32::from_rgb(0xC6, 0xCE, 0x82),
            last_dark: Color32::from_rgb(0x73, 0x8A, 0x54),
            selected: Color32::from_rgba_unmultiplied(0xE2, 0x21, 0x1C, 90),
        },
    }
}

pub const GRADE_ORDER: &[&str] = &[
    "brilliant",
    "great",
    "best",
    "excellent",
    "good",
    "book",
    "inaccuracy",
    "mistake",
    "missed_win",
    "blunder",
];

#[derive(Debug, Clone, Copy)]
pub struct GradeMeta {
    pub label: &'static str,
    pub glyph: &'static str,
    pub color: Color32,
    pub bg: Color32,
}

pub fn grade_meta(classification: &str) -> GradeMeta {
    match classification {
        "brilliant" => GradeMeta {
            label: "Brilliant",
            glyph: "!!",
            color: Color32::from_rgb(0x2D, 0xD4, 0xBF),
            bg: Color32::from_rgba_unmultiplied(0x2D, 0xD4, 0xBF, 42),
        },
        "great" => GradeMeta {
            label: "Great",
            glyph: "!",
            color: Color32::from_rgb(0x38, 0xBD, 0xF8),
            bg: Color32::from_rgba_unmultiplied(0x38, 0xBD, 0xF8, 42),
        },
        "best" => GradeMeta {
            label: "Best",
            glyph: "*",
            color: GREEN,
            bg: Color32::from_rgba_unmultiplied(0x4A, 0xDE, 0x80, 38),
        },
        "excellent" => GradeMeta {
            label: "Excellent",
            glyph: "+",
            color: Color32::from_rgb(0x86, 0xEF, 0xAC),
            bg: Color32::from_rgba_unmultiplied(0x86, 0xEF, 0xAC, 32),
        },
        "good" => GradeMeta {
            label: "Good",
            glyph: ".",
            color: Color32::from_rgb(0x94, 0xA3, 0xB8),
            bg: Color32::from_rgba_unmultiplied(0x94, 0xA3, 0xB8, 32),
        },
        "book" => GradeMeta {
            label: "Book",
            glyph: "B",
            color: Color32::from_rgb(0xC0, 0xA4, 0x7A),
            bg: Color32::from_rgba_unmultiplied(0xC0, 0xA4, 0x7A, 40),
        },
        "inaccuracy" => GradeMeta {
            label: "Inaccuracy",
            glyph: "?!",
            color: Color32::from_rgb(0xFA, 0xCC, 0x15),
            bg: Color32::from_rgba_unmultiplied(0xFA, 0xCC, 0x15, 42),
        },
        "mistake" => GradeMeta {
            label: "Mistake",
            glyph: "?",
            color: Color32::from_rgb(0xFB, 0x92, 0x3C),
            bg: Color32::from_rgba_unmultiplied(0xFB, 0x92, 0x3C, 42),
        },
        "missed_win" => GradeMeta {
            label: "Missed Win",
            glyph: "-",
            color: Color32::from_rgb(0xF9, 0x73, 0x16),
            bg: Color32::from_rgba_unmultiplied(0xF9, 0x73, 0x16, 42),
        },
        "blunder" => GradeMeta {
            label: "Blunder",
            glyph: "??",
            color: ACCENT_RED,
            bg: Color32::from_rgba_unmultiplied(0xE2, 0x21, 0x1C, 58),
        },
        _ => GradeMeta {
            label: "Move",
            glyph: ".",
            color: TEXT_SECONDARY,
            bg: Color32::from_rgba_unmultiplied(0x8B, 0x94, 0x9E, 30),
        },
    }
}

pub fn apply_dark_theme(ctx: &egui::Context) {
    let mut visuals = Visuals::dark();
    visuals.dark_mode = true;
    visuals.panel_fill = BG_BASE;
    visuals.window_fill = BG_SURFACE;
    visuals.faint_bg_color = BG_ELEVATED;
    visuals.extreme_bg_color = BG_CHART;
    visuals.override_text_color = Some(TEXT_PRIMARY);
    visuals.selection.bg_fill = Color32::from_rgba_unmultiplied(0xE2, 0x21, 0x1C, 72);
    visuals.selection.stroke = Stroke::new(1.0, ACCENT_RED);
    visuals.window_stroke = Stroke::new(1.0, BORDER);
    visuals.window_corner_radius = CornerRadius::same(10);
    visuals.menu_corner_radius = CornerRadius::same(8);

    visuals.widgets.noninteractive.bg_fill = BG_SURFACE;
    visuals.widgets.noninteractive.bg_stroke = Stroke::new(1.0, BORDER_SUBTLE);
    visuals.widgets.noninteractive.fg_stroke = Stroke::new(1.0, TEXT_SECONDARY);
    visuals.widgets.noninteractive.corner_radius = CornerRadius::same(6);

    visuals.widgets.inactive.bg_fill = BG_ELEVATED;
    visuals.widgets.inactive.bg_stroke = Stroke::new(1.0, BORDER_SUBTLE);
    visuals.widgets.inactive.fg_stroke = Stroke::new(1.0, TEXT_PRIMARY);
    visuals.widgets.inactive.corner_radius = CornerRadius::same(6);

    visuals.widgets.hovered.bg_fill = Color32::from_rgb(0x25, 0x2C, 0x37);
    visuals.widgets.hovered.bg_stroke = Stroke::new(1.0, BORDER);
    visuals.widgets.hovered.fg_stroke = Stroke::new(1.0, TEXT_PRIMARY);
    visuals.widgets.hovered.corner_radius = CornerRadius::same(6);

    visuals.widgets.active.bg_fill = Color32::from_rgb(0x2E, 0x36, 0x43);
    visuals.widgets.active.bg_stroke = Stroke::new(1.0, ACCENT_RED);
    visuals.widgets.active.fg_stroke = Stroke::new(1.0, TEXT_PRIMARY);
    visuals.widgets.active.corner_radius = CornerRadius::same(6);

    ctx.set_visuals(visuals);
    ctx.style_mut_of(egui::Theme::Dark, |style| {
        style.spacing.item_spacing = egui::vec2(8.0, 6.0);
        style.spacing.button_padding = egui::vec2(10.0, 5.0);
        style.spacing.window_margin = egui::Margin::same(14);
        style.spacing.scroll.bar_width = 7.0;
    });
}

pub fn card_frame() -> egui::Frame {
    egui::Frame::new()
        .fill(BG_SURFACE)
        .stroke(Stroke::new(1.0, BORDER_SUBTLE))
        .corner_radius(CornerRadius::same(8))
        .inner_margin(egui::Margin::same(12))
}

pub fn subtle_card_frame() -> egui::Frame {
    egui::Frame::new()
        .fill(BG_ELEVATED)
        .stroke(Stroke::new(1.0, BORDER_SUBTLE))
        .corner_radius(CornerRadius::same(6))
        .inner_margin(egui::Margin::same(10))
}

pub fn primary_button(text: &str) -> egui::Button<'_> {
    egui::Button::new(egui::RichText::new(text).color(TEXT_PRIMARY).strong())
        .fill(ACCENT_RED)
        .stroke(Stroke::new(1.0, ACCENT_RED_HOVER))
        .corner_radius(CornerRadius::same(6))
}

pub fn badge_chip(ui: &mut egui::Ui, label: &str, fg: Color32, bg: Color32) {
    egui::Frame::new()
        .fill(bg)
        .corner_radius(CornerRadius::same(4))
        .inner_margin(egui::Margin::symmetric(6, 2))
        .show(ui, |ui| {
            ui.label(egui::RichText::new(label).color(fg).size(11.0).strong());
        });
}

pub fn format_duration_ms(ms: u64) -> String {
    let total_sec = (ms as f64 / 1000.0).round() as u64;
    let m = total_sec / 60;
    let s = total_sec % 60;
    format!("{}:{:02}", m, s)
}
