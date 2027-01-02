use std::sync::Arc;

use egui::{
    Color32, CornerRadius, FontData, FontDefinitions, FontFamily, FontId, RichText, Stroke,
    Visuals,
};
use serde::{Deserialize, Serialize};

use crate::config::BoardTheme;

// option a obsidian studio palette constants (private so views go through palette(ctx))
const BG_BASE: Color32 = Color32::BLACK;
const BG_SURFACE: Color32 = Color32::from_rgb(0x14, 0x14, 0x14);
const BG_ELEVATED: Color32 = Color32::from_rgb(0x1C, 0x1C, 0x1C);
const BG_CHART: Color32 = Color32::from_rgb(0x14, 0x14, 0x14);
const BORDER: Color32 = Color32::from_rgb(0x24, 0x24, 0x24);
const BORDER_SUBTLE: Color32 = Color32::from_rgb(0x1E, 0x1E, 0x1E);
pub const ACCENT_RED: Color32 = Color32::from_rgb(0xE2, 0x21, 0x1C);
pub const ACCENT_RED_HOVER: Color32 = Color32::from_rgb(0xC9, 0x1B, 0x16);
const TEXT_PRIMARY: Color32 = Color32::from_rgb(0xFF, 0xFF, 0xFF);
const TEXT_SECONDARY: Color32 = Color32::from_rgb(0xA1, 0xA1, 0xAA);
const TEXT_MUTED: Color32 = Color32::from_rgb(0x71, 0x71, 0x7A);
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
    pub bg_nested: Color32,
    pub bg_hover: Color32,
    pub bg_chart: Color32,
    pub track: Color32,
    pub hairline: Color32,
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
            bg_nested: BG_ELEVATED,
            bg_hover: Color32::from_rgb(0x24, 0x24, 0x24),
            bg_chart: BG_CHART,
            track: Color32::from_rgb(0x24, 0x24, 0x24),
            hairline: Color32::from_rgba_unmultiplied(0xFF, 0xFF, 0xFF, 15),
            border: BORDER,
            border_subtle: BORDER_SUBTLE,
            accent: ACCENT_RED,
            accent_hover: ACCENT_RED_HOVER,
            accent_soft: Color32::from_rgba_unmultiplied(0xE2, 0x21, 0x1C, 38),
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
            bg_elevated: Color32::from_rgb(0xF2, 0xEF, 0xE9),
            bg_nested: Color32::from_rgb(0xF2, 0xEF, 0xE9),
            bg_hover: Color32::from_rgb(0xE8, 0xE4, 0xDC),
            bg_chart: Color32::from_rgb(0xF2, 0xEF, 0xE9),
            track: Color32::from_rgb(0xE6, 0xE1, 0xD8),
            hairline: Color32::from_rgba_unmultiplied(0x14, 0x17, 0x1F, 18),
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
    visuals.window_stroke = Stroke::new(1.0, p.hairline);
    visuals.window_corner_radius = CornerRadius::same(12);
    visuals.menu_corner_radius = CornerRadius::same(10);

    visuals.widgets.noninteractive.bg_fill = p.bg_surface;
    visuals.widgets.noninteractive.bg_stroke = Stroke::NONE;
    visuals.widgets.noninteractive.fg_stroke = Stroke::new(1.0, p.text_secondary);
    visuals.widgets.noninteractive.corner_radius = CornerRadius::same(8);

    visuals.widgets.inactive.bg_fill = p.bg_nested;
    visuals.widgets.inactive.bg_stroke = Stroke::NONE;
    visuals.widgets.inactive.fg_stroke = Stroke::new(1.0, p.text_primary);
    visuals.widgets.inactive.corner_radius = CornerRadius::same(8);

    visuals.widgets.hovered.bg_fill = p.bg_hover;
    visuals.widgets.hovered.bg_stroke = Stroke::NONE;
    visuals.widgets.hovered.fg_stroke = Stroke::new(1.0, p.text_primary);
    visuals.widgets.hovered.corner_radius = CornerRadius::same(8);

    visuals.widgets.active.bg_fill = p.bg_hover;
    visuals.widgets.active.bg_stroke = Stroke::NONE;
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

pub fn studio_card(p: Palette) -> egui::Frame {
    egui::Frame::new()
        .fill(p.bg_surface)
        .stroke(Stroke::NONE)
        .corner_radius(CornerRadius::same(12))
        .inner_margin(egui::Margin::same(16))
}

pub fn studio_card_elevated(p: Palette) -> egui::Frame {
    egui::Frame::new()
        .fill(p.bg_nested)
        .stroke(Stroke::NONE)
        .corner_radius(CornerRadius::same(10))
        .inner_margin(egui::Margin::same(12))
}

pub fn primary_button(text: &str) -> egui::Button<'_> {
    egui::Button::new(RichText::new(text).color(Color32::WHITE).strong())
        .fill(ACCENT_RED)
        .stroke(Stroke::NONE)
        .corner_radius(CornerRadius::same(8))
}

pub fn lerp_color(a: Color32, b: Color32, t: f32) -> Color32 {
    let t = t.clamp(0.0, 1.0);
    let mix = |x: u8, y: u8| -> u8 {
        (x as f32 + (y as f32 - x as f32) * t)
            .round()
            .clamp(0.0, 255.0) as u8
    };
    Color32::from_rgba_unmultiplied(
        mix(a.r(), b.r()),
        mix(a.g(), b.g()),
        mix(a.b(), b.b()),
        mix(a.a(), b.a()),
    )
}

pub fn studio_underline_tabs<T: Copy + PartialEq>(
    ui: &mut egui::Ui,
    id_salt: &str,
    items: &[(T, String)],
    active: T,
    p: Palette,
) -> Option<T> {
    let mut clicked = None;
    let mut target_rect: Option<egui::Rect> = None;

    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing.x = 16.0;
        for (val, label) in items {
            let is_active = *val == active;
            let resp = ui.add(
                egui::Button::new(
                    RichText::new(label)
                        .color(if is_active {
                            p.text_primary
                        } else {
                            p.text_muted
                        })
                        .size(12.2)
                        .strong(),
                )
                .frame(false),
            );
            if resp.hovered() {
                ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
            }
            if is_active {
                target_rect = Some(resp.rect);
            }
            if resp.clicked() {
                clicked = Some(*val);
            }
        }
    });

    if let Some(tr) = target_rect {
        let x = ui
            .ctx()
            .animate_value_with_time(egui::Id::unique((id_salt, "ul_x")), tr.left(), 0.14);
        let w = ui
            .ctx()
            .animate_value_with_time(egui::Id::unique((id_salt, "ul_w")), tr.width(), 0.14);
        let y = tr.bottom() + 3.0;
        ui.painter().line_segment(
            [egui::pos2(x, y), egui::pos2(x + w, y)],
            Stroke::new(2.0, p.text_primary),
        );
    }

    clicked
}

pub fn studio_action_button(
    ui: &mut egui::Ui,
    id_salt: impl std::hash::Hash + std::fmt::Debug,
    label: &str,
    primary: bool,
    p: Palette,
) -> egui::Response {
    let font = FontId::proportional(12.2);
    let galley = ui
        .painter()
        .layout_no_wrap(label.to_string(), font.clone(), Color32::WHITE);
    let pad = egui::vec2(13.0, 6.5);
    let size = egui::vec2((galley.size().x + pad.x * 2.0).max(54.0), galley.size().y + pad.y * 2.0);
    let (rect, resp) = ui.allocate_exact_size(size, egui::Sense::click());
    let hover_t = ui
        .ctx()
        .animate_bool_with_time(egui::Id::unique(("studio_btn_hv", id_salt)), resp.hovered(), 0.12);
    let press_y = if resp.is_pointer_button_down_on() {
        1.0
    } else {
        0.0
    };
    let draw_rect = rect.translate(egui::vec2(0.0, press_y));
    let (base_bg, hover_bg, fg) = if primary {
        (p.accent, p.accent_hover, Color32::WHITE)
    } else {
        (p.bg_nested, p.bg_hover, p.text_primary)
    };
    let bg = lerp_color(base_bg, hover_bg, hover_t);
    ui.painter()
        .rect_filled(draw_rect, CornerRadius::same(8), bg);
    ui.painter().text(
        draw_rect.center(),
        egui::Align2::CENTER_CENTER,
        label,
        font,
        fg,
    );
    if resp.hovered() {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }
    resp
}

pub fn studio_empty_state(
    ui: &mut egui::Ui,
    id_salt: &str,
    title: &str,
    body: &str,
    cta_label: Option<&str>,
    p: Palette,
) -> bool {
    let mut clicked = false;
    studio_card(p).show(ui, |ui| {
        ui.set_min_width(ui.available_width());
        ui.label(display_text(title, 15.5).color(p.text_primary).strong());
        ui.add_space(4.0);
        ui.label(RichText::new(body).color(p.text_muted).size(12.0));
        if let Some(cta) = cta_label {
            ui.add_space(10.0);
            if studio_action_button(ui, (id_salt, "empty_cta"), cta, true, p).clicked() {
                clicked = true;
            }
        }
    });
    clicked
}

pub fn modal_open_alpha(ctx: &egui::Context, id_salt: &str, open: bool) -> f32 {
    ctx.animate_bool_with_time(egui::Id::unique((id_salt, "modal_open")), open, 0.15)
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

    #[test]
    fn lerp_color_interpolates_bounds_and_midpoint() {
        let a = Color32::from_rgb(0, 100, 200);
        let b = Color32::from_rgb(100, 200, 0);
        assert_eq!(lerp_color(a, b, -1.0), a);
        assert_eq!(lerp_color(a, b, 0.0), a);
        assert_eq!(lerp_color(a, b, 1.0), b);
        assert_eq!(lerp_color(a, b, 2.0), b);
        assert_eq!(lerp_color(a, b, 0.5), Color32::from_rgb(50, 150, 100));
    }

    fn collect_rs_files(dir: &std::path::Path, out: &mut Vec<std::path::PathBuf>) {
        let Ok(entries) = std::fs::read_dir(dir) else {
            return;
        };
        for entry in entries.flatten() {
            let path = entry.path();
            if path.is_dir() {
                collect_rs_files(&path, out);
            } else if path.extension().and_then(|e| e.to_str()) == Some("rs") {
                out.push(path);
            }
        }
    }

    fn contains_ident(line: &str, ident: &str) -> bool {
        let mut search_from = 0;
        while let Some(pos) = line[search_from..].find(ident) {
            let abs = search_from + pos;
            let before = line[..abs].chars().next_back();
            let after = line[abs + ident.len()..].chars().next();
            let is_ident_char = |c: char| c.is_ascii_alphanumeric() || c == '_';
            if !before.is_some_and(is_ident_char) && !after.is_some_and(is_ident_char) {
                return true;
            }
            search_from = abs + ident.len();
        }
        false
    }

    #[test]
    fn token_contract_blocks_hardcoded_dark_constants_and_card_strokes() {
        let ui_root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src/ui");
        let mut files = Vec::new();
        collect_rs_files(&ui_root, &mut files);
        files.sort();
        assert!(!files.is_empty());

        let banned_idents = [
            "BG_BASE",
            "BG_SURFACE",
            "BG_ELEVATED",
            "BG_CHART",
            "BORDER",
            "BORDER_SUBTLE",
            "TEXT_PRIMARY",
            "TEXT_SECONDARY",
            "TEXT_MUTED",
            "card_frame",
            "subtle_card_frame",
        ];
        // explicit allowlist for intentional board/window/home hairline frames
        let stroke_allowlist = ["home_view.rs", "board.rs", "modals.rs", "app.rs"];

        let mut violations = Vec::new();
        for path in files {
            let fname = path
                .file_name()
                .and_then(|n| n.to_str())
                .unwrap_or_default()
                .to_string();
            if fname == "theme.rs" || fname == "pieces.rs" {
                continue;
            }
            let src = std::fs::read_to_string(&path).unwrap();
            let prod_src = src.split("#[cfg(test)]").next().unwrap_or(&src);
            for (idx, raw_line) in prod_src.lines().enumerate() {
                let line = raw_line.split("//").next().unwrap_or("");
                for ident in banned_idents {
                    if contains_ident(line, ident) {
                        violations.push(format!("{}:{} uses banned token `{}`", fname, idx + 1, ident));
                    }
                }
                if !stroke_allowlist.contains(&fname.as_str())
                    && (line.contains(".stroke(egui::Stroke::new(")
                        || line.contains(".stroke(Stroke::new("))
                {
                    violations.push(format!("{}:{} adds a container stroke", fname, idx + 1));
                }
            }
        }
        assert!(
            violations.is_empty(),
            "design-token contract violations:\n{}",
            violations.join("\n")
        );
    }
}
