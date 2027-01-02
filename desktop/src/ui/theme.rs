use std::sync::Arc;

use egui::{
    Color32, CornerRadius, FontData, FontDefinitions, FontFamily, FontId, RichText, Stroke,
    Visuals,
};
use serde::{Deserialize, Serialize};

use crate::config::BoardTheme;

// Editorial Crimson Studio (River Plate dark obsidian) default palette constants
pub const BG_BASE: Color32 = Color32::from_rgb(0x09, 0x09, 0x0A);
pub const BG_SURFACE: Color32 = Color32::from_rgb(0x11, 0x11, 0x11);
pub const BG_ELEVATED: Color32 = Color32::from_rgb(0x18, 0x18, 0x1B);
pub const BG_CHART: Color32 = Color32::from_rgb(0x0D, 0x0D, 0x0F);
pub const BORDER: Color32 = Color32::from_rgb(0x23, 0x25, 0x2B);
pub const BORDER_SUBTLE: Color32 = Color32::from_rgb(0x1A, 0x1B, 0x20);
pub const ACCENT_RED: Color32 = Color32::from_rgb(0xE2, 0x21, 0x1C);
pub const ACCENT_RED_HOVER: Color32 = Color32::from_rgb(0xC9, 0x1B, 0x16);
pub const TEXT_PRIMARY: Color32 = Color32::from_rgb(0xFF, 0xFF, 0xFF);
pub const TEXT_SECONDARY: Color32 = Color32::from_rgb(0xA1, 0xA8, 0xB6);
pub const TEXT_MUTED: Color32 = Color32::from_rgb(0x6E, 0x75, 0x84);
pub const GREEN: Color32 = Color32::from_rgb(0x4A, 0xDE, 0x80);
pub const AMBER: Color32 = Color32::from_rgb(0xD2, 0x99, 0x22);
pub const INFO_BLUE: Color32 = Color32::from_rgb(0x58, 0xA6, 0xFF);

const FONT_DISPLAY_TTF: &[u8] = include_bytes!("../../assets/fonts/SpaceGrotesk.ttf");
const FONT_UI_TTF: &[u8] = include_bytes!("../../assets/fonts/PlusJakartaSans.ttf");
const FONT_MONO_TTF: &[u8] = include_bytes!("../../assets/fonts/JetBrainsMono.ttf");

pub const DISPLAY_FAMILY: &str = "display";

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum UiTheme {
    #[default]
    Dark,
    Light,
}

#[derive(Debug, Clone, Copy)]
pub struct Palette {
    pub is_light: bool,
    pub bg_base: Color32,
    pub bg_surface: Color32,
    pub bg_elevated: Color32,
    pub bg_chart: Color32,
    pub border: Color32,
    pub border_subtle: Color32,
    pub accent: Color32,
    pub accent_hover: Color32,
    pub accent_soft: Color32,
    pub text_primary: Color32,
    pub text_secondary: Color32,
    pub text_muted: Color32,
    pub green: Color32,
    pub amber: Color32,
    pub info_blue: Color32,
}

impl Palette {
    pub fn dark() -> Self {
        Self {
            is_light: false,
            bg_base: BG_BASE,
            bg_surface: BG_SURFACE,
            bg_elevated: BG_ELEVATED,
            bg_chart: BG_CHART,
            border: BORDER,
            border_subtle: BORDER_SUBTLE,
            accent: ACCENT_RED,
            accent_hover: ACCENT_RED_HOVER,
            accent_soft: Color32::from_rgba_unmultiplied(0xE2, 0x21, 0x1C, 36),
            text_primary: TEXT_PRIMARY,
            text_secondary: TEXT_SECONDARY,
            text_muted: TEXT_MUTED,
            green: GREEN,
            amber: AMBER,
            info_blue: INFO_BLUE,
        }
    }

    pub fn light() -> Self {
        Self {
            is_light: true,
            bg_base: Color32::from_rgb(0xF7, 0xF5, 0xF0),
            bg_surface: Color32::from_rgb(0xFF, 0xFF, 0xFF),
            bg_elevated: Color32::from_rgb(0xEF, 0xEC, 0xE4),
            bg_chart: Color32::from_rgb(0xF2, 0xEF, 0xE9),
            border: Color32::from_rgb(0xD6, 0xD1, 0xC7),
            border_subtle: Color32::from_rgb(0xE6, 0xE1, 0xD8),
            accent: Color32::from_rgb(0xD4, 0x1E, 0x19),
            accent_hover: Color32::from_rgb(0xB8, 0x17, 0x13),
            accent_soft: Color32::from_rgba_unmultiplied(0xD4, 0x1E, 0x19, 24),
            text_primary: Color32::from_rgb(0x14, 0x17, 0x1F),
            text_secondary: Color32::from_rgb(0x52, 0x5A, 0x69),
            text_muted: Color32::from_rgb(0x7C, 0x84, 0x94),
            green: Color32::from_rgb(0x16, 0xA3, 0x4A),
            amber: Color32::from_rgb(0xB4, 0x53, 0x09),
            info_blue: Color32::from_rgb(0x25, 0x63, 0xEB),
        }
    }
}

pub fn palette(ctx: &egui::Context) -> Palette {
    if ctx.theme() == egui::Theme::Light {
        Palette::light()
    } else {
        Palette::dark()
    }
}

pub fn display_font(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name(DISPLAY_FAMILY.into()))
}

pub fn display_text(text: impl Into<String>, size: f32) -> RichText {
    RichText::new(text).font(display_font(size))
}

pub fn install_fonts(ctx: &egui::Context) {
    let mut fonts = FontDefinitions::default();

    fonts.font_data.insert(
        "plus_jakarta".to_owned(),
        Arc::new(FontData::from_static(FONT_UI_TTF)),
    );
    fonts.font_data.insert(
        "space_grotesk".to_owned(),
        Arc::new(FontData::from_static(FONT_DISPLAY_TTF)),
    );
    fonts.font_data.insert(
        "jetbrains_mono".to_owned(),
        Arc::new(FontData::from_static(FONT_MONO_TTF)),
    );

    fonts
        .families
        .entry(FontFamily::Proportional)
        .or_default()
        .insert(0, "plus_jakarta".to_owned());

    fonts
        .families
        .entry(FontFamily::Monospace)
        .or_default()
        .insert(0, "jetbrains_mono".to_owned());

    let mut display_chain = vec!["space_grotesk".to_owned(), "plus_jakarta".to_owned()];
    if let Some(defaults) = fonts.families.get(&FontFamily::Proportional) {
        for name in defaults {
            if !display_chain.contains(name) {
                display_chain.push(name.clone());
            }
        }
    }
    fonts
        .families
        .insert(FontFamily::Name(DISPLAY_FAMILY.into()), display_chain);

    ctx.set_fonts(fonts);
}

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
            label: "Giga",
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
            label: "Troll",
            glyph: "??",
            color: ACCENT_RED,
            bg: Color32::from_rgba_unmultiplied(0xE2, 0x21, 0x1C, 58),
        },
        "wrong" => GradeMeta {
            label: "Wrong",
            glyph: "X",
            color: ACCENT_RED,
            bg: Color32::from_rgba_unmultiplied(0xE2, 0x21, 0x1C, 58),
        },
        "correct" => GradeMeta {
            label: "Correct",
            glyph: "*",
            color: GREEN,
            bg: Color32::from_rgba_unmultiplied(0x4A, 0xDE, 0x80, 42),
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
    apply_theme(ctx, UiTheme::Dark);
}

pub fn apply_theme(ctx: &egui::Context, theme: UiTheme) {
    let p = match theme {
        UiTheme::Dark => Palette::dark(),
        UiTheme::Light => Palette::light(),
    };
    let egui_theme = match theme {
        UiTheme::Dark => egui::Theme::Dark,
        UiTheme::Light => egui::Theme::Light,
    };
    ctx.set_theme(egui_theme);

    let mut visuals = if p.is_light {
        Visuals::light()
    } else {
        Visuals::dark()
    };
    visuals.dark_mode = !p.is_light;
    visuals.panel_fill = p.bg_base;
    visuals.window_fill = p.bg_surface;
    visuals.faint_bg_color = p.bg_elevated;
    visuals.extreme_bg_color = p.bg_chart;
    visuals.override_text_color = Some(p.text_primary);
    visuals.selection.bg_fill = if p.is_light {
        Color32::from_rgba_unmultiplied(0xD4, 0x1E, 0x19, 36)
    } else {
        Color32::from_rgba_unmultiplied(0xE2, 0x21, 0x1C, 68)
    };
    visuals.selection.stroke = Stroke::new(1.0, p.accent);
    visuals.window_stroke = Stroke::new(1.0, p.border);
    visuals.window_corner_radius = CornerRadius::same(12);
    visuals.menu_corner_radius = CornerRadius::same(10);

    visuals.widgets.noninteractive.bg_fill = p.bg_surface;
    visuals.widgets.noninteractive.bg_stroke = Stroke::NONE;
    visuals.widgets.noninteractive.fg_stroke = Stroke::new(1.0, p.text_secondary);
    visuals.widgets.noninteractive.corner_radius = CornerRadius::same(8);

    visuals.widgets.inactive.bg_fill = p.bg_elevated;
    visuals.widgets.inactive.bg_stroke = Stroke::NONE;
    visuals.widgets.inactive.fg_stroke = Stroke::new(1.0, p.text_primary);
    visuals.widgets.inactive.corner_radius = CornerRadius::same(8);

    visuals.widgets.hovered.bg_fill = if p.is_light {
        Color32::from_rgb(0xE7, 0xE2, 0xD8)
    } else {
        Color32::from_rgb(0x1B, 0x1F, 0x28)
    };
    visuals.widgets.hovered.bg_stroke = Stroke::NONE;
    visuals.widgets.hovered.fg_stroke = Stroke::new(1.0, p.text_primary);
    visuals.widgets.hovered.corner_radius = CornerRadius::same(8);

    visuals.widgets.active.bg_fill = if p.is_light {
        Color32::from_rgb(0xDF, 0xDA, 0xCE)
    } else {
        Color32::from_rgb(0x23, 0x28, 0x34)
    };
    visuals.widgets.active.bg_stroke = Stroke::new(1.0, p.accent);
    visuals.widgets.active.fg_stroke = Stroke::new(1.0, p.text_primary);
    visuals.widgets.active.corner_radius = CornerRadius::same(8);

    ctx.set_visuals_of(egui_theme, visuals);
    ctx.style_mut_of(egui_theme, |style| {
        style.spacing.item_spacing = egui::vec2(8.0, 6.0);
        style.spacing.button_padding = egui::vec2(11.0, 6.0);
        style.spacing.window_margin = egui::Margin::same(16);
        style.spacing.scroll.bar_width = 7.0;
    });
}

pub fn card_frame() -> egui::Frame {
    egui::Frame::new()
        .fill(BG_SURFACE)
        .stroke(Stroke::NONE)
        .corner_radius(CornerRadius::same(10))
        .inner_margin(egui::Margin::same(14))
}

pub fn subtle_card_frame() -> egui::Frame {
    egui::Frame::new()
        .fill(BG_ELEVATED)
        .stroke(Stroke::NONE)
        .corner_radius(CornerRadius::same(8))
        .inner_margin(egui::Margin::same(11))
}

pub fn studio_card(p: Palette) -> egui::Frame {
    egui::Frame::new()
        .fill(p.bg_surface)
        .stroke(Stroke::NONE)
        .corner_radius(CornerRadius::same(12))
        .inner_margin(egui::Margin::same(16))
}

pub fn studio_card_elevated(p: Palette) -> egui::Frame {
    egui::Frame::new()
        .fill(p.bg_elevated)
        .stroke(Stroke::NONE)
        .corner_radius(CornerRadius::same(10))
        .inner_margin(egui::Margin::same(12))
}

pub fn primary_button(text: &str) -> egui::Button<'_> {
    egui::Button::new(RichText::new(text).color(Color32::WHITE).strong())
        .fill(ACCENT_RED)
        .stroke(Stroke::new(1.0, ACCENT_RED_HOVER))
        .corner_radius(CornerRadius::same(8))
}

pub fn badge_chip(ui: &mut egui::Ui, label: &str, fg: Color32, bg: Color32) {
    egui::Frame::new()
        .fill(bg)
        .corner_radius(CornerRadius::same(5))
        .inner_margin(egui::Margin::symmetric(7, 2))
        .show(ui, |ui| {
            ui.label(RichText::new(label).color(fg).size(11.0).strong());
        });
}

pub fn section_kicker(ui: &mut egui::Ui, p: Palette, text: &str) {
    ui.label(
        display_text(text.to_uppercase(), 10.5)
            .color(p.text_muted)
            .strong(),
    );
}

pub fn format_duration_ms(ms: u64) -> String {
    let total_sec = (ms as f64 / 1000.0).round() as u64;
    let m = total_sec / 60;
    let s = total_sec % 60;
    format!("{}:{:02}", m, s)
}

pub const THEME_REVEAL_EXPAND_MS: f32 = 320.0;
pub const THEME_REVEAL_SETTLE_MS: f32 = 140.0;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ThemeTransitionPhase {
    Expanding,
    Settling,
    Done,
}

#[derive(Debug, Clone, Copy)]
pub struct ThemeTransition {
    pub origin: egui::Pos2,
    pub target: UiTheme,
    pub started_at: std::time::Instant,
    pub committed: bool,
}

/// Returns the Euclidean distance from `origin` to the farthest viewport corner plus 2px margin.
pub fn theme_transition_max_radius(origin: egui::Pos2, viewport: egui::Rect) -> f32 {
    let corners = [
        viewport.left_top(),
        viewport.right_top(),
        viewport.left_bottom(),
        viewport.right_bottom(),
    ];
    corners
        .into_iter()
        .map(|c| origin.distance(c))
        .fold(0.0_f32, f32::max)
        + 2.0
}

/// Samples the circular theme reveal animation at `elapsed_ms`.
/// Returns `(phase, progress_0_to_1, radius_px, alpha_0_to_255)`.
pub fn theme_transition_sample(
    elapsed_ms: f32,
    origin: egui::Pos2,
    viewport: egui::Rect,
) -> (ThemeTransitionPhase, f32, f32, u8) {
    let max_r = theme_transition_max_radius(origin, viewport);
    if elapsed_ms <= 0.0 {
        return (ThemeTransitionPhase::Expanding, 0.0, 0.0, 255);
    }
    if elapsed_ms < THEME_REVEAL_EXPAND_MS {
        let t = (elapsed_ms / THEME_REVEAL_EXPAND_MS).clamp(0.0, 1.0);
        let eased = 1.0 - (1.0 - t).powi(3);
        return (ThemeTransitionPhase::Expanding, eased, max_r * eased, 255);
    }
    let settle_elapsed = elapsed_ms - THEME_REVEAL_EXPAND_MS;
    if settle_elapsed < THEME_REVEAL_SETTLE_MS {
        let st = (settle_elapsed / THEME_REVEAL_SETTLE_MS).clamp(0.0, 1.0);
        let alpha = ((1.0 - st) * 255.0).round().clamp(0.0, 255.0) as u8;
        return (ThemeTransitionPhase::Settling, 1.0, max_r, alpha);
    }
    (ThemeTransitionPhase::Done, 1.0, max_r, 0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn theme_transition_max_radius_covers_farthest_corner() {
        let vp = egui::Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1280.0, 720.0));
        // top-right button must expand past bottom-left corner (0, 720)
        let origin = egui::pos2(1220.0, 24.0);
        let max_r = theme_transition_max_radius(origin, vp);
        assert!(max_r > origin.distance(vp.left_bottom()));
        assert!(max_r > origin.distance(vp.right_top()));
        assert!((max_r - (origin.distance(vp.left_bottom()) + 2.0)).abs() < 1e-3);
    }

    #[test]
    fn theme_transition_progress_radius_and_alpha_bounds() {
        let vp = egui::Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1000.0, 600.0));
        let origin = egui::pos2(950.0, 20.0);
        let max_r = theme_transition_max_radius(origin, vp);

        let (p0, prog0, r0, a0) = theme_transition_sample(-5.0, origin, vp);
        assert_eq!(p0, ThemeTransitionPhase::Expanding);
        assert_eq!(prog0, 0.0);
        assert_eq!(r0, 0.0);
        assert_eq!(a0, 255);

        let (p_zero, prog_zero, r_zero, a_zero) = theme_transition_sample(0.0, origin, vp);
        assert_eq!(p_zero, ThemeTransitionPhase::Expanding);
        assert_eq!(prog_zero, 0.0);
        assert_eq!(r_zero, 0.0);
        assert_eq!(a_zero, 255);

        let (p_early, prog_early, r_early, a_early) =
            theme_transition_sample(THEME_REVEAL_EXPAND_MS * 0.25, origin, vp);
        let (p_mid, prog_mid, r_mid, a_mid) =
            theme_transition_sample(THEME_REVEAL_EXPAND_MS * 0.5, origin, vp);
        assert_eq!(p_early, ThemeTransitionPhase::Expanding);
        assert_eq!(p_mid, ThemeTransitionPhase::Expanding);
        assert!(prog_early > 0.0 && prog_early < prog_mid && prog_mid < 1.0);
        assert!(r_early > 0.0 && r_early < r_mid && r_mid < max_r);
        assert_eq!(a_early, 255);
        assert_eq!(a_mid, 255);

        let (p_edge, prog_edge, r_edge, a_edge) =
            theme_transition_sample(THEME_REVEAL_EXPAND_MS, origin, vp);
        assert_eq!(p_edge, ThemeTransitionPhase::Settling);
        assert_eq!(prog_edge, 1.0);
        assert_eq!(r_edge, max_r);
        assert_eq!(a_edge, 255);

        let (p_settle, prog_settle, r_settle, a_settle) = theme_transition_sample(
            THEME_REVEAL_EXPAND_MS + THEME_REVEAL_SETTLE_MS * 0.5,
            origin,
            vp,
        );
        assert_eq!(p_settle, ThemeTransitionPhase::Settling);
        assert_eq!(prog_settle, 1.0);
        assert_eq!(r_settle, max_r);
        assert!(a_settle > 0 && a_settle < 255);

        let (p_done, prog_done, r_done, a_done) = theme_transition_sample(
            THEME_REVEAL_EXPAND_MS + THEME_REVEAL_SETTLE_MS + 10.0,
            origin,
            vp,
        );
        assert_eq!(p_done, ThemeTransitionPhase::Done);
        assert_eq!(prog_done, 1.0);
        assert_eq!(r_done, max_r);
        assert_eq!(a_done, 0);
    }
}
