use std::f32::consts::{FRAC_PI_2, TAU};

use egui::{
    pos2, vec2, Align, Align2, Color32, CornerRadius, FontId, Layout, Pos2, Rect, RichText, Sense,
    Shape, Stroke, Ui,
};
use shakmaty::{Color, File, Position, Rank, Square};

use crate::chess_util::parse_fen;
use crate::config::ReviewMode;
use crate::models::{BatchReviewStatus, ClockBucketRow, DiagnosticsData};
use crate::ui::pieces::PieceTextures;
use crate::ui::theme::{display_font, display_text, palette, primary_button, Palette};

pub struct DiagnosticsViewState {
    pub data: Option<DiagnosticsData>,
    pub player_filter: String,
    pub color_filter: String,
    pub time_class_filter: String,
    pub batch_mode: ReviewMode,
    pub batch_limit: usize,
    pub dirty: bool,
}

impl Default for DiagnosticsViewState {
    fn default() -> Self {
        Self {
            data: None,
            player_filter: String::new(),
            color_filter: "all".to_string(),
            time_class_filter: "all".to_string(),
            batch_mode: ReviewMode::Fast,
            batch_limit: 25,
            dirty: true,
        }
    }
}

#[derive(Default)]
pub struct DiagnosticsActions {
    pub refresh: bool,
    pub start_batch: Option<(ReviewMode, usize)>,
    pub stop_batch: bool,
    pub inspect_move: Option<(i64, usize)>,
    pub spar_blown_win: Option<(String, String, shakmaty::Color)>,
    pub go_drills: bool,
    pub go_repertoire: bool,
}

// ============================================================================
// Editorial Crimson Studio Surface & Color Tokens (strictly borderless)
// ============================================================================

fn surface_fill(p: Palette) -> Color32 {
    if p.is_light {
        Color32::from_rgb(0xFF, 0xFF, 0xFF)
    } else {
        Color32::from_rgb(0x0E, 0x11, 0x17)
    }
}

fn subtle_fill(p: Palette) -> Color32 {
    if p.is_light {
        Color32::from_rgb(0xF3, 0xF0, 0xEA)
    } else {
        Color32::from_rgb(0x15, 0x19, 0x22)
    }
}

fn track_fill(p: Palette) -> Color32 {
    if p.is_light {
        Color32::from_rgb(0xE8, 0xE4, 0xDC)
    } else {
        Color32::from_rgb(0x1C, 0x21, 0x2C)
    }
}

fn hairline_color(p: Palette) -> Color32 {
    if p.is_light {
        Color32::from_rgba_unmultiplied(0x14, 0x17, 0x1F, 18)
    } else {
        Color32::from_rgba_unmultiplied(0xFF, 0xFF, 0xFF, 15)
    }
}

fn secondary_bar_ink(p: Palette) -> Color32 {
    if p.is_light {
        Color32::from_rgb(0x8A, 0x91, 0x9E)
    } else {
        Color32::from_rgb(0x6E, 0x77, 0x87)
    }
}

fn studio_card(p: Palette) -> egui::Frame {
    egui::Frame::new()
        .fill(surface_fill(p))
        .stroke(Stroke::NONE)
        .corner_radius(CornerRadius::same(16))
        .inner_margin(egui::Margin::same(22))
}

fn card_kicker(ui: &mut Ui, p: Palette, title: &str) {
    ui.label(
        RichText::new(title)
            .color(p.text_muted)
            .size(10.5)
            .strong()
            .extra_letter_spacing(0.9),
    );
}

fn draw_hairline(ui: &mut Ui, width: f32, p: Palette) {
    let (r, _) = ui.allocate_exact_size(vec2(width.max(10.0), 1.0), Sense::hover());
    ui.painter().rect_filled(r, CornerRadius::ZERO, hairline_color(p));
}

fn row_col_widths(avail_w: f32, weights: &[f32], gap: f32) -> Vec<f32> {
    let n = weights.len();
    if n == 0 {
        return Vec::new();
    }
    let usable = (avail_w - gap * (n.saturating_sub(1) as f32)).max(120.0);
    let total_w: f32 = weights.iter().sum::<f32>().max(0.001);
    weights.iter().map(|w| usable * (w / total_w)).collect()
}

// ============================================================================
// Derived Live Metrics (zero mock data)
// ============================================================================

fn combined_avg_acpl(white_acpl: f64, black_acpl: f64) -> f64 {
    match (white_acpl > 0.0, black_acpl > 0.0) {
        (true, true) => ((white_acpl + black_acpl) * 0.5 * 10.0).round() / 10.0,
        (true, false) => white_acpl,
        (false, true) => black_acpl,
        (false, false) => 0.0,
    }
}

fn combined_accuracy(white_acc: f64, black_acc: f64) -> f64 {
    match (white_acc > 0.0, black_acc > 0.0) {
        (true, true) => ((white_acc + black_acc) * 0.5 * 10.0).round() / 10.0,
        (true, false) => white_acc,
        (false, true) => black_acc,
        (false, false) => 0.0,
    }
}

fn win_rate_pct(wins: usize, draws: usize, losses: usize) -> f64 {
    let total = wins + draws + losses;
    if total == 0 {
        0.0
    } else {
        ((wins as f64 / total as f64) * 100.0).round()
    }
}

fn format_theme_label(tag: &str) -> String {
    tag.split('_')
        .filter(|s| !s.is_empty())
        .map(|w| {
            let mut chars = w.chars();
            match chars.next() {
                Some(first) => format!("{}{}", first.to_ascii_uppercase(), chars.as_str()),
                None => String::new(),
            }
        })
        .collect::<Vec<_>>()
        .join(" ")
}

fn theme_dot_color(tag: &str, p: Palette) -> Color32 {
    let lower = tag.to_ascii_lowercase();
    if lower.contains("mate") || lower.contains("king") || lower.contains("blunder") {
        p.accent
    } else if lower.contains("material")
        || lower.contains("hang")
        || lower.contains("fork")
        || lower.contains("pin")
        || lower.contains("tactic")
    {
        p.amber
    } else {
        p.text_secondary
    }
}

fn blunder_spike_color(rate: f64, p: Palette) -> Color32 {
    if rate >= 18.0 {
        p.accent
    } else if rate >= 10.0 {
        p.amber
    } else {
        p.text_primary
    }
}

// ============================================================================
// Bespoke Native Painting Widgets (egui::Painter)
// ============================================================================

/// Paints a sleek editorial accuracy ring with crisp stroke caps and display center text.
fn paint_editorial_ring(
    ui: &mut Ui,
    diameter: f32,
    fraction: f32,
    stroke_w: f32,
    arc_color: Color32,
    center_value: &str,
    center_sub: &str,
    p: Palette,
) {
    let (rect, _) = ui.allocate_exact_size(vec2(diameter, diameter), Sense::hover());
    let painter = ui.painter_at(rect);
    let center = rect.center();
    let radius = (diameter * 0.5) - stroke_w * 0.65;

    painter.circle_stroke(center, radius, Stroke::new(stroke_w, track_fill(p)));

    let clamped = fraction.clamp(0.0, 1.0);
    if clamped > 0.005 {
        let segs = ((clamped * 72.0).ceil() as usize).max(8);
        let mut pts = Vec::with_capacity(segs + 1);
        for i in 0..=segs {
            let t = i as f32 / segs as f32;
            let angle = -FRAC_PI_2 + t * clamped * TAU;
            pts.push(pos2(
                center.x + radius * angle.cos(),
                center.y + radius * angle.sin(),
            ));
        }
        painter.add(Shape::line(pts.clone(), Stroke::new(stroke_w, arc_color)));
        // Crisp rounded endcaps
        if let (Some(&start), Some(&end)) = (pts.first(), pts.last()) {
            painter.circle_filled(start, stroke_w * 0.5, arc_color);
            painter.circle_filled(end, stroke_w * 0.5, arc_color);
        }
    }

    if center_sub.is_empty() {
        painter.text(
            center,
            Align2::CENTER_CENTER,
            center_value,
            display_font((diameter * 0.25).clamp(15.0, 24.0)),
            p.text_primary,
        );
    } else {
        painter.text(
            pos2(center.x, center.y - diameter * 0.09),
            Align2::CENTER_CENTER,
            center_value,
            display_font((diameter * 0.26).clamp(16.0, 24.0)),
            p.text_primary,
        );
        painter.text(
            pos2(center.x, center.y + diameter * 0.17),
            Align2::CENTER_CENTER,
            center_sub,
            FontId::proportional((diameter * 0.125).clamp(9.5, 11.0)),
            p.text_muted,
        );
    }
}

/// Paints a mathematically centered 7-day activity tracker spanning the full available width.
fn paint_seven_day_strip(ui: &mut Ui, days: &[crate::models::ActivityDay], p: Palette) {
    let w = ui.available_width().max(140.0);
    let (rect, _) = ui.allocate_exact_size(vec2(w, 34.0), Sense::hover());
    let painter = ui.painter_at(rect);
    if days.is_empty() {
        return;
    }
    let count = days.len();
    let step = rect.width() / count as f32;
    for (i, d) in days.iter().enumerate() {
        let cx = rect.left() + step * (i as f32 + 0.5);
        let pill_w = (step - 8.0).clamp(18.0, 34.0);
        let pill_r = Rect::from_center_size(pos2(cx, rect.top() + 8.0), vec2(pill_w, 6.0));
        let fill = if d.active { p.accent } else { track_fill(p) };
        painter.rect_filled(pill_r, CornerRadius::same(3), fill);
        painter.text(
            pos2(cx, rect.top() + 24.0),
            Align2::CENTER_CENTER,
            &d.label,
            FontId::proportional(10.5),
            if d.active {
                p.text_primary
            } else {
                p.text_muted
            },
        );
    }
}

/// Paints a refined monochrome + crimson 3-axis spider chart for Opening / Middlegame / Endgame.
fn paint_phase_radar(
    ui: &mut Ui,
    size: f32,
    white_vals: [Option<f64>; 3],
    black_vals: [Option<f64>; 3],
    p: Palette,
) {
    let (rect, _) = ui.allocate_exact_size(vec2(size, size), Sense::hover());
    let painter = ui.painter_at(rect);
    let center = pos2(rect.center().x, rect.center().y + 8.0);
    let radius = (size * 0.36).max(28.0);
    let angles: [f32; 3] = [-FRAC_PI_2, -FRAC_PI_2 + TAU / 3.0, -FRAC_PI_2 + 2.0 * TAU / 3.0];
    let labels = ["OPN", "MID", "END"];

    let grid_col = hairline_color(p);
    for step in [0.33_f32, 0.66, 1.0] {
        let mut poly = Vec::with_capacity(3);
        for a in angles {
            poly.push(pos2(
                center.x + radius * step * a.cos(),
                center.y + radius * step * a.sin(),
            ));
        }
        painter.add(Shape::closed_line(poly, Stroke::new(1.0, grid_col)));
    }
    for (idx, a) in angles.iter().enumerate() {
        let tip = pos2(center.x + radius * a.cos(), center.y + radius * a.sin());
        painter.line_segment([center, tip], Stroke::new(1.0, grid_col));
        let lbl_pos = pos2(
            center.x + (radius + 14.0) * a.cos(),
            center.y + (radius + 12.0) * a.sin(),
        );
        painter.text(
            lbl_pos,
            Align2::CENTER_CENTER,
            labels[idx],
            FontId::proportional(9.5),
            p.text_muted,
        );
    }

    let poly_for = |vals: [Option<f64>; 3]| -> Option<Vec<Pos2>> {
        if vals.iter().all(|v| v.is_none()) {
            return None;
        }
        let pts = vals
            .iter()
            .enumerate()
            .map(|(i, v)| {
                let frac = (v.unwrap_or(0.0) as f32 / 100.0).clamp(0.10, 1.0);
                pos2(
                    center.x + radius * frac * angles[i].cos(),
                    center.y + radius * frac * angles[i].sin(),
                )
            })
            .collect();
        Some(pts)
    };

    let b_stroke = secondary_bar_ink(p);
    let b_fill = Color32::from_rgba_unmultiplied(b_stroke.r(), b_stroke.g(), b_stroke.b(), 36);
    if let Some(pts) = poly_for(black_vals) {
        painter.add(Shape::convex_polygon(pts, b_fill, Stroke::new(1.5, b_stroke)));
    }

    let w_stroke = p.text_primary;
    let w_fill = Color32::from_rgba_unmultiplied(p.accent.r(), p.accent.g(), p.accent.b(), 34);
    if let Some(pts) = poly_for(white_vals) {
        painter.add(Shape::convex_polygon(
            pts.clone(),
            w_fill,
            Stroke::new(1.8, w_stroke),
        ));
        for pt in pts {
            painter.circle_filled(pt, 2.6, p.accent);
        }
    }
}

/// Paints a sleek, minimal horizontal metric bar with right-aligned tabular percentage.
fn paint_compact_bar_row(
    ui: &mut Ui,
    label: &str,
    pct: f64,
    max_pct: f64,
    bar_color: Color32,
    p: Palette,
) {
    let w = ui.available_width().max(120.0);
    let (rect, _) = ui.allocate_exact_size(vec2(w, 22.0), Sense::hover());
    let painter = ui.painter_at(rect);

    let lbl_w = 50.0_f32;
    let val_w = 42.0_f32;
    let bar_x0 = rect.left() + lbl_w;
    let bar_x1 = (rect.right() - val_w - 8.0).max(bar_x0 + 24.0);
    let cy = rect.center().y;

    painter.text(
        pos2(rect.left(), cy),
        Align2::LEFT_CENTER,
        label,
        FontId::monospace(11.0),
        p.text_secondary,
    );

    let bar_rect = Rect::from_min_max(pos2(bar_x0, cy - 3.0), pos2(bar_x1, cy + 3.0));
    painter.rect_filled(bar_rect, CornerRadius::same(3), track_fill(p));

    let frac = if max_pct > 0.0 {
        (pct / max_pct).clamp(0.0, 1.0) as f32
    } else {
        0.0
    };
    if frac > 0.0 {
        let fill_w = (bar_rect.width() * frac).max(5.0);
        painter.rect_filled(
            Rect::from_min_size(bar_rect.min, vec2(fill_w, bar_rect.height())),
            CornerRadius::same(3),
            bar_color,
        );
    }

    let val_col = if pct >= 18.0 {
        p.accent
    } else if pct >= 10.0 {
        p.amber
    } else {
        p.text_primary
    };
    painter.text(
        pos2(rect.right(), cy),
        Align2::RIGHT_CENTER,
        format!("{:.1}%", pct),
        FontId::monospace(11.0),
        val_col,
    );
}

/// Paints a bespoke win-probability collapse sparkline with translucent peak/drop fills.
fn paint_blown_win_sparkline(
    ui: &mut Ui,
    size: egui::Vec2,
    peak_win_pct: f64,
    slip_win_loss: f64,
    outcome: &str,
    p: Palette,
) {
    let (rect, _) = ui.allocate_exact_size(size, Sense::hover());
    let painter = ui.painter_at(rect);
    let inner = rect.shrink2(vec2(4.0, 6.0));
    if inner.width() <= 8.0 || inner.height() <= 8.0 {
        return;
    }

    // 50% equilibrium hairline
    let mid_y = inner.bottom() - inner.height() * 0.5;
    painter.line_segment(
        [pos2(inner.left(), mid_y), pos2(inner.right(), mid_y)],
        Stroke::new(1.0, hairline_color(p)),
    );

    let peak = (peak_win_pct as f32).clamp(55.0, 99.0);
    let post_slip = ((peak_win_pct - slip_win_loss) as f32).clamp(4.0, 95.0);
    let final_pct = if outcome == "draw" { 50.0_f32 } else { 5.0_f32 };
    let pts_pct: [(f32, f32); 5] = [
        (0.0, 52.0),
        (0.26, (52.0 + peak) * 0.52),
        (0.50, peak),
        (0.74, post_slip),
        (1.0, final_pct),
    ];

    let to_pos = |(tx, pct): (f32, f32)| -> Pos2 {
        pos2(
            inner.left() + tx * inner.width(),
            inner.bottom() - (pct / 100.0).clamp(0.0, 1.0) * inner.height(),
        )
    };
    let s: Vec<Pos2> = pts_pct.into_iter().map(to_pos).collect();

    // Soft area fill under the winning climb (neutral/emerald tint)
    let climb_area = vec![
        pos2(s[0].x, inner.bottom()),
        s[0],
        s[1],
        s[2],
        pos2(s[2].x, inner.bottom()),
    ];
    painter.add(Shape::convex_polygon(
        climb_area,
        Color32::from_rgba_unmultiplied(p.green.r(), p.green.g(), p.green.b(), 24),
        Stroke::NONE,
    ));

    // Soft crimson area fill under the collapse
    let drop_area = vec![
        pos2(s[2].x, inner.bottom()),
        s[2],
        s[3],
        s[4],
        pos2(s[4].x, inner.bottom()),
    ];
    painter.add(Shape::convex_polygon(
        drop_area,
        Color32::from_rgba_unmultiplied(p.accent.r(), p.accent.g(), p.accent.b(), 28),
        Stroke::NONE,
    ));

    painter.add(Shape::line(s[0..=2].to_vec(), Stroke::new(1.8, p.green)));
    painter.add(Shape::line(s[2..].to_vec(), Stroke::new(2.0, p.accent)));
    painter.circle_filled(s[2], 2.8, p.green);
    painter.circle_filled(s[3], 2.8, p.accent);
}

/// Paints a crisp mini chessboard preview for a critical move position.
fn paint_mini_board(
    ui: &mut Ui,
    size: f32,
    fen: &str,
    orientation: Color,
    pieces: &PieceTextures,
    p: Palette,
) -> bool {
    let Ok(board) = parse_fen(fen) else {
        return false;
    };
    let (rect, _) = ui.allocate_exact_size(vec2(size, size), Sense::hover());
    let painter = ui.painter_at(rect);
    let sq_sz = rect.width() / 8.0;
    let light = if p.is_light {
        Color32::from_rgb(0xD8, 0xD4, 0xCA)
    } else {
        Color32::from_rgb(0x7C, 0x87, 0x94)
    };
    let dark = if p.is_light {
        Color32::from_rgb(0x7A, 0x82, 0x8E)
    } else {
        Color32::from_rgb(0x3B, 0x44, 0x52)
    };

    painter.rect_filled(rect, CornerRadius::same(8), dark);

    for rank_i in 0..8usize {
        for file_i in 0..8usize {
            let (f, r) = if orientation == Color::White {
                (file_i, 7 - rank_i)
            } else {
                (7 - file_i, rank_i)
            };
            let sq_rect = Rect::from_min_size(
                pos2(rect.left() + file_i as f32 * sq_sz, rect.top() + rank_i as f32 * sq_sz),
                vec2(sq_sz, sq_sz),
            );
            let is_light = (f + r) % 2 == 1;
            painter.rect_filled(sq_rect, CornerRadius::ZERO, if is_light { light } else { dark });

            let sq = Square::from_coords(File::new(f as u32), Rank::new(r as u32));
            if let Some(piece) = board.board().piece_at(sq) {
                let tex = pieces.get(piece.color, piece.role);
                painter.image(
                    tex.id(),
                    sq_rect.shrink(sq_sz * 0.05),
                    Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)),
                    Color32::WHITE,
                );
            }
        }
    }
    true
}

/// Paints a pixel-aligned Opening Eval Bleed row so columns never drift or collapse.
fn paint_bleed_row(
    ui: &mut Ui,
    row: &crate::models::OpeningBleedRow,
    table_w: f32,
    p: Palette,
) {
    let (rect, _) = ui.allocate_exact_size(vec2(table_w, 30.0), Sense::hover());
    let painter = ui.painter_at(rect);
    let cy = rect.center().y;

    let x_side = rect.left() + 8.0;
    let x_eco = rect.left() + 34.0;
    let x_name = rect.left() + 76.0;
    let x_blunder = rect.right() - 4.0;
    let x_eval = rect.right() - 68.0;
    let x_wdl = rect.right() - 134.0;
    let max_name_w = (x_wdl - 48.0 - x_name).max(60.0);

    // Minimalist side indicator dot (hollow/stone for White, solid ink for Black)
    let is_w = row.color == "white";
    if is_w {
        painter.circle_filled(pos2(x_side, cy), 4.5, Color32::from_rgb(0xF3, 0xF1, 0xEC));
        painter.circle_stroke(pos2(x_side, cy), 4.5, Stroke::new(1.0, p.text_muted));
    } else {
        painter.circle_filled(pos2(x_side, cy), 4.5, Color32::from_rgb(0x22, 0x26, 0x30));
        if !p.is_light {
            painter.circle_stroke(pos2(x_side, cy), 4.5, Stroke::new(1.0, p.text_muted));
        }
    }

    painter.text(
        pos2(x_eco, cy),
        Align2::LEFT_CENTER,
        &row.eco,
        FontId::monospace(11.5),
        p.text_muted,
    );

    // Truncate opening name cleanly to fit exact column width
    let approx_chars = ((max_name_w / 6.8) as usize).max(10);
    let name_disp = if row.opening_name.chars().count() > approx_chars {
        let mut s: String = row
            .opening_name
            .chars()
            .take(approx_chars.saturating_sub(1))
            .collect();
        s.push_str("..");
        s
    } else {
        row.opening_name.clone()
    };
    painter.text(
        pos2(x_name, cy),
        Align2::LEFT_CENTER,
        name_disp,
        FontId::proportional(12.5),
        p.text_primary,
    );

    painter.text(
        pos2(x_wdl, cy),
        Align2::RIGHT_CENTER,
        format!("{}/{}/{}", row.wins, row.draws, row.losses),
        FontId::monospace(11.5),
        p.text_secondary,
    );

    let ev_pawns = row.avg_eval_cp_at_exit / 100.0;
    let ev_col = if ev_pawns < -0.5 {
        p.accent
    } else if ev_pawns >= 0.2 {
        p.green
    } else {
        p.text_primary
    };
    painter.text(
        pos2(x_eval, cy),
        Align2::RIGHT_CENTER,
        format!("{:+.2}", ev_pawns),
        FontId::monospace(12.0),
        ev_col,
    );

    let bl_col = if row.blunder_rate_pct >= 12.0 {
        p.amber
    } else {
        p.text_secondary
    };
    painter.text(
        pos2(x_blunder, cy),
        Align2::RIGHT_CENTER,
        format!("{:.1}%", row.blunder_rate_pct),
        FontId::monospace(11.5),
        bl_col,
    );

    // Subtle hairline separator
    painter.line_segment(
        [
            pos2(rect.left(), rect.bottom()),
            pos2(rect.right(), rect.bottom()),
        ],
        Stroke::new(1.0, hairline_color(p)),
    );
}

// ============================================================================
// Main View Entrypoint
// ============================================================================

pub fn render_diagnostics_view(
    ui: &mut Ui,
    st: &mut DiagnosticsViewState,
    batch: &BatchReviewStatus,
    engine_available: bool,
    pieces: &PieceTextures,
) -> DiagnosticsActions {
    let mut actions = DiagnosticsActions::default();
    let p = palette(ui.ctx());

    // ------------------------------------------------------------------------
    // Sleek, calm top filter strip directly on canvas (zero card box/border)
    // ------------------------------------------------------------------------
    ui.add_space(2.0);
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing.x = 10.0;
        let prev_player = st.player_filter.clone();
        let prev_color = st.color_filter.clone();
        let prev_tc = st.time_class_filter.clone();

        ui.label(display_text("Insights", 20.0).color(p.text_primary).strong());
        ui.add_space(10.0);

        let p_label = if !st.player_filter.is_empty() {
            st.player_filter.as_str()
        } else if let Some(first) = st.data.as_ref().and_then(|d| d.players.first()) {
            first.name.as_str()
        } else {
            "No games"
        };
        let has_players = st
            .data
            .as_ref()
            .map(|d| !d.players.is_empty())
            .unwrap_or(false);
        egui::ComboBox::from_id_salt("diag_player")
            .selected_text(p_label)
            .show_ui(ui, |ui| {
                if !has_players {
                    ui.label(RichText::new("No games imported yet.").color(p.text_muted));
                } else if let Some(ref d) = st.data {
                    for pl in &d.players {
                        ui.selectable_value(
                            &mut st.player_filter,
                            pl.name.clone(),
                            format!("{} ({})", pl.name, pl.games),
                        );
                    }
                }
            });

        egui::ComboBox::from_id_salt("diag_color")
            .width(82.0)
            .selected_text(match st.color_filter.as_str() {
                "white" => "White",
                "black" => "Black",
                _ => "All sides",
            })
            .show_ui(ui, |ui| {
                ui.selectable_value(&mut st.color_filter, "all".to_string(), "All sides");
                ui.selectable_value(&mut st.color_filter, "white".to_string(), "White");
                ui.selectable_value(&mut st.color_filter, "black".to_string(), "Black");
            });

        egui::ComboBox::from_id_salt("diag_tc")
            .width(86.0)
            .selected_text(match st.time_class_filter.as_str() {
                "bullet" => "Bullet",
                "blitz" => "Blitz",
                "rapid" => "Rapid",
                "classical" => "Classical",
                _ => "All speeds",
            })
            .show_ui(ui, |ui| {
                for (k, lbl) in [
                    ("all", "All speeds"),
                    ("bullet", "Bullet"),
                    ("blitz", "Blitz"),
                    ("rapid", "Rapid"),
                    ("classical", "Classical"),
                ] {
                    ui.selectable_value(&mut st.time_class_filter, k.to_string(), lbl);
                }
            });

        let refresh_resp = ui
            .add(
                egui::Button::new(RichText::new("Refresh").color(p.text_secondary).size(12.0))
                    .frame(false),
            )
            .on_hover_cursor(egui::CursorIcon::PointingHand);
        if refresh_resp.clicked()
            || prev_player != st.player_filter
            || prev_color != st.color_filter
            || prev_tc != st.time_class_filter
        {
            actions.refresh = true;
        }

        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            ui.spacing_mut().item_spacing.x = 8.0;
            if batch.running {
                if ui.button("Stop Batch").clicked() {
                    actions.stop_batch = true;
                }
            } else {
                if ui
                    .add_enabled(engine_available, primary_button("Batch Review"))
                    .clicked()
                {
                    actions.start_batch = Some((st.batch_mode, st.batch_limit));
                }
                egui::ComboBox::from_id_salt("diag_batch_lim")
                    .width(64.0)
                    .selected_text(if st.batch_limit >= 500 {
                        "All".to_string()
                    } else {
                        st.batch_limit.to_string()
                    })
                    .show_ui(ui, |ui| {
                        ui.selectable_value(&mut st.batch_limit, 10, "10");
                        ui.selectable_value(&mut st.batch_limit, 25, "25");
                        ui.selectable_value(&mut st.batch_limit, 50, "50");
                        ui.selectable_value(&mut st.batch_limit, 500, "All");
                    });
                egui::ComboBox::from_id_salt("diag_batch_mode")
                    .width(82.0)
                    .selected_text(st.batch_mode.label())
                    .show_ui(ui, |ui| {
                        for m in [ReviewMode::Ultra, ReviewMode::Fast, ReviewMode::Strong] {
                            ui.selectable_value(&mut st.batch_mode, m, m.label());
                        }
                    });
                // Quiet inline completion note (no giant stuck banner)
                if batch.done > 0 {
                    let note = if batch.cancelled {
                        format!("Stopped {}/{}", batch.done, batch.total)
                    } else {
                        format!("{}/{} reviewed", batch.done, batch.total)
                    };
                    ui.label(RichText::new(note).color(p.text_muted).size(11.0));
                }
            }
        });
    });

    // Live slim progress bar ONLY while a batch is actively running
    if batch.running {
        ui.add_space(6.0);
        let frac = if batch.total > 0 {
            (batch.done as f32 + (batch.current_ply_pct as f32 / 100.0)) / batch.total as f32
        } else {
            0.0
        };
        let status = format!(
            "Reviewing {}/{}  -  {}  (+{} drills)",
            batch.done,
            batch.total,
            batch.current_label.as_deref().unwrap_or("running"),
            batch.drills_created
        );
        ui.add(egui::ProgressBar::new(frac.clamp(0.0, 1.0)).text(status));
    }

    ui.add_space(10.0);
    draw_hairline(ui, ui.available_width(), p);
    ui.add_space(14.0);

    let Some(ref data) = st.data else {
        ui.label(RichText::new("Loading diagnostics...").color(p.text_muted));
        return actions;
    };

    let gutter = 16.0_f32;

    egui::ScrollArea::vertical()
        .id_salt("diag_scroll")
        .auto_shrink([false, false])
        .show(ui, |ui| {
            let avail_w = ui.available_width().max(760.0);

            // ================================================================
            // ROW 1: HERO PERFORMANCE BAND (Asymmetric 62% Hero | 38% Plan)
            // ================================================================
            let r1_w = row_col_widths(avail_w, &[1.62, 1.0], gutter);
            let r1_min_h = 184.0_f32;
            ui.horizontal_top(|ui| {
                ui.spacing_mut().item_spacing.x = gutter;

                // 1A. Hero Performance Scoreboard
                ui.allocate_ui_with_layout(
                    vec2(r1_w[0], 0.0),
                    Layout::top_down(Align::Min),
                    |ui| {
                        studio_card(p).show(ui, |ui| {
                            ui.set_min_width(ui.available_width());
                            ui.set_min_height(r1_min_h);

                            let rev_frac = if data.overview.total_games > 0 {
                                data.overview.reviewed_games as f32
                                    / data.overview.total_games as f32
                            } else {
                                0.0
                            };
                            let overall_acc = combined_accuracy(
                                data.overview.white_accuracy,
                                data.overview.black_accuracy,
                            );
                            let wr = win_rate_pct(
                                data.overview.wins,
                                data.overview.draws,
                                data.overview.losses,
                            );
                            let avg_acpl = combined_avg_acpl(
                                data.overview.white_acpl,
                                data.overview.black_acpl,
                            );

                            // Top metadata line
                            ui.horizontal(|ui| {
                                card_kicker(ui, p, "PERFORMANCE OVERVIEW");
                                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                    ui.label(
                                        RichText::new(format!(
                                            "{} / {} reviewed  |  {}W - {}D - {}L",
                                            data.overview.reviewed_games,
                                            data.overview.total_games,
                                            data.overview.wins,
                                            data.overview.draws,
                                            data.overview.losses
                                        ))
                                        .monospace()
                                        .color(p.text_secondary)
                                        .size(11.5),
                                    );
                                });
                            });
                            ui.add_space(14.0);

                            // Hero focal row: Reviewed Ring + Oversized Accuracy + 3 Clean KPIs
                            ui.horizontal(|ui| {
                                paint_editorial_ring(
                                    ui,
                                    82.0,
                                    rev_frac,
                                    6.5,
                                    p.accent,
                                    &format!("{:.0}%", (rev_frac * 100.0).round()),
                                    "reviewed",
                                    p,
                                );
                                ui.add_space(22.0);
                                ui.vertical(|ui| {
                                    ui.label(
                                        display_text(format!("{:.1}%", overall_acc), 40.0)
                                            .color(p.text_primary)
                                            .strong(),
                                    );
                                    ui.label(
                                        RichText::new("Average accuracy")
                                            .color(p.text_muted)
                                            .size(11.5),
                                    );
                                });
                                ui.add_space(28.0);

                                ui.columns(3, |cols| {
                                    cols[0].vertical(|ui| {
                                        ui.add_space(4.0);
                                        ui.label(
                                            display_text(format!("{:.0}%", wr), 26.0)
                                                .color(if wr >= 50.0 {
                                                    p.green
                                                } else {
                                                    p.text_primary
                                                })
                                                .strong(),
                                        );
                                        ui.label(
                                            RichText::new("Win rate")
                                                .color(p.text_muted)
                                                .size(11.0),
                                        );
                                    });
                                    cols[1].vertical(|ui| {
                                        ui.add_space(4.0);
                                        ui.label(
                                            display_text(format!("{:.1}", avg_acpl), 26.0)
                                                .color(p.text_primary)
                                                .strong(),
                                        );
                                        ui.label(
                                            RichText::new("Avg ACPL")
                                                .color(p.text_muted)
                                                .size(11.0),
                                        );
                                    });
                                    cols[2].vertical(|ui| {
                                        ui.add_space(4.0);
                                        ui.label(
                                            display_text(
                                                format!(
                                                    "{:.2}",
                                                    data.overview.avg_blunders_per_game
                                                ),
                                                26.0,
                                            )
                                            .color(if data.overview.avg_blunders_per_game >= 1.5 {
                                                p.accent
                                            } else {
                                                p.text_primary
                                            })
                                            .strong(),
                                        );
                                        ui.label(
                                            RichText::new("Blunders / game")
                                                .color(p.text_muted)
                                                .size(11.0),
                                        );
                                    });
                                });
                            });

                            ui.add_space(16.0);
                            draw_hairline(ui, ui.available_width(), p);
                            ui.add_space(12.0);

                            // White vs Black accuracy comparison strip (full width, balanced)
                            ui.columns(2, |cols| {
                                render_side_accuracy_strip(
                                    &mut cols[0],
                                    "White accuracy",
                                    data.overview.white_accuracy,
                                    p.text_primary,
                                    p,
                                );
                                render_side_accuracy_strip(
                                    &mut cols[1],
                                    "Black accuracy",
                                    data.overview.black_accuracy,
                                    secondary_bar_ink(p),
                                    p,
                                );
                            });
                        });
                    },
                );

                // 1B. Today's Plan & 7-Day Rhythm
                ui.allocate_ui_with_layout(
                    vec2(r1_w[1], 0.0),
                    Layout::top_down(Align::Min),
                    |ui| {
                        studio_card(p).show(ui, |ui| {
                            ui.set_min_width(ui.available_width());
                            ui.set_min_height(r1_min_h);

                            ui.horizontal(|ui| {
                                card_kicker(ui, p, "TODAY'S PLAN");
                                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                    let streak_txt = format!("{} day streak", data.activity.streak);
                                    ui.label(
                                        RichText::new(streak_txt)
                                            .color(if data.activity.streak > 0 {
                                                p.accent
                                            } else {
                                                p.text_muted
                                            })
                                            .size(11.5)
                                            .strong(),
                                    );
                                    if data.activity.streak > 0 {
                                        let (dr, _) =
                                            ui.allocate_exact_size(vec2(8.0, 12.0), Sense::hover());
                                        ui.painter().circle_filled(dr.center(), 3.2, p.accent);
                                    }
                                });
                            });
                            ui.add_space(16.0);

                            ui.columns(3, |cols| {
                                cols[0].vertical(|ui| {
                                    let r = ui
                                        .add(
                                            egui::Button::new(
                                                display_text(
                                                    format!("{}", data.activity.due_drills),
                                                    30.0,
                                                )
                                                .color(p.text_primary)
                                                .strong(),
                                            )
                                            .frame(false),
                                        )
                                        .on_hover_cursor(egui::CursorIcon::PointingHand)
                                        .on_hover_text("Open due drills");
                                    if r.clicked() {
                                        actions.go_drills = true;
                                    }
                                    ui.label(
                                        RichText::new("Due drills ->")
                                            .color(p.accent)
                                            .size(11.0),
                                    );
                                });
                                cols[1].vertical(|ui| {
                                    let r = ui
                                        .add(
                                            egui::Button::new(
                                                display_text(
                                                    format!(
                                                        "{}",
                                                        data.activity.due_repertoire_nodes
                                                    ),
                                                    30.0,
                                                )
                                                .color(p.text_primary)
                                                .strong(),
                                            )
                                            .frame(false),
                                        )
                                        .on_hover_cursor(egui::CursorIcon::PointingHand)
                                        .on_hover_text("Open Repertoire");
                                    if r.clicked() {
                                        actions.go_repertoire = true;
                                    }
                                    ui.label(
                                        RichText::new("Repertoire ->")
                                            .color(p.text_secondary)
                                            .size(11.0),
                                    );
                                });
                                cols[2].vertical(|ui| {
                                    ui.label(
                                        display_text(
                                            format!("{}", data.overview.unreviewed_games),
                                            30.0,
                                        )
                                        .color(p.text_secondary)
                                        .strong(),
                                    );
                                    ui.label(
                                        RichText::new("Unreviewed")
                                            .color(p.text_muted)
                                            .size(11.0),
                                    );
                                });
                            });

                            ui.add_space(20.0);
                            draw_hairline(ui, ui.available_width(), p);
                            ui.add_space(12.0);
                            paint_seven_day_strip(ui, &data.activity.days, p);
                        });
                    },
                );
            });

            ui.add_space(gutter);

            // ================================================================
            // ROW 2: DEEP ANALYTICS (Asymmetric 56% Opening Bleed | 44% Phase + Time)
            // ================================================================
            let r2_w = row_col_widths(avail_w, &[1.28, 1.0], gutter);
            let r2_total_h = 336.0_f32;
            ui.horizontal_top(|ui| {
                ui.spacing_mut().item_spacing.x = gutter;

                // 2A. Opening Eval Bleed (Spacious, pixel-aligned editorial table)
                ui.allocate_ui_with_layout(
                    vec2(r2_w[0], 0.0),
                    Layout::top_down(Align::Min),
                    |ui| {
                        studio_card(p).show(ui, |ui| {
                            ui.set_min_width(ui.available_width());
                            ui.set_min_height(r2_total_h);
                            ui.horizontal(|ui| {
                                card_kicker(ui, p, "OPENING EVAL BLEED");
                                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                    ui.label(
                                        RichText::new("Sorted by lowest exit evaluation")
                                            .color(p.text_muted)
                                            .size(11.0),
                                    );
                                });
                            });
                            ui.add_space(12.0);

                            if data.opening_bleed.is_empty() {
                                ui.label(
                                    RichText::new("No reviewed openings yet.")
                                        .color(p.text_muted)
                                        .size(12.5),
                                );
                            } else {
                                let table_w = ui.available_width().max(260.0);
                                // Exact header coordinates matching paint_bleed_row
                                let (hrect, _) =
                                    ui.allocate_exact_size(vec2(table_w, 18.0), Sense::hover());
                                let hp = ui.painter_at(hrect);
                                let hy = hrect.center().y;
                                let hfont = FontId::proportional(10.5);
                                hp.text(pos2(hrect.left() + 34.0, hy), Align2::LEFT_CENTER, "ECO", hfont.clone(), p.text_muted);
                                hp.text(pos2(hrect.left() + 76.0, hy), Align2::LEFT_CENTER, "OPENING", hfont.clone(), p.text_muted);
                                hp.text(pos2(hrect.right() - 134.0, hy), Align2::RIGHT_CENTER, "W/D/L", hfont.clone(), p.text_muted);
                                hp.text(pos2(hrect.right() - 68.0, hy), Align2::RIGHT_CENTER, "EXIT", hfont.clone(), p.text_muted);
                                hp.text(pos2(hrect.right() - 4.0, hy), Align2::RIGHT_CENTER, "BLUNDER", hfont, p.text_muted);
                                hp.line_segment(
                                    [pos2(hrect.left(), hrect.bottom()), pos2(hrect.right(), hrect.bottom())],
                                    Stroke::new(1.0, hairline_color(p)),
                                );

                                egui::ScrollArea::vertical()
                                    .id_salt("diag_bleed_scroll")
                                    .max_height(r2_total_h - 56.0)
                                    .auto_shrink([false, false])
                                    .show(ui, |ui| {
                                        let row_w = ui.available_width().max(260.0);
                                        for row in data.opening_bleed.iter().take(12) {
                                            paint_bleed_row(ui, row, row_w, p);
                                        }
                                    });
                            }
                        });
                    },
                );

                // 2B. Stacked Right Column: Phase Accuracy + Time Pressure
                ui.allocate_ui_with_layout(
                    vec2(r2_w[1], 0.0),
                    Layout::top_down(Align::Min),
                    |ui| {
                        // Top sub-card: Phase Accuracy
                        studio_card(p).show(ui, |ui| {
                            ui.set_min_width(ui.available_width());
                            ui.horizontal(|ui| {
                                card_kicker(ui, p, "PHASE ACCURACY");
                                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                    ui.label(
                                        RichText::new("Black")
                                            .color(secondary_bar_ink(p))
                                            .size(10.5),
                                    );
                                    ui.label(
                                        RichText::new("White")
                                            .color(p.text_primary)
                                            .size(10.5)
                                            .strong(),
                                    );
                                });
                            });
                            ui.add_space(10.0);

                            let w_arr = [
                                data.phase_accuracy.white.opening,
                                data.phase_accuracy.white.middlegame,
                                data.phase_accuracy.white.endgame,
                            ];
                            let b_arr = [
                                data.phase_accuracy.black.opening,
                                data.phase_accuracy.black.middlegame,
                                data.phase_accuracy.black.endgame,
                            ];

                            ui.horizontal(|ui| {
                                paint_phase_radar(ui, 120.0, w_arr, b_arr, p);
                                ui.add_space(14.0);
                                ui.vertical(|ui| {
                                    for (name, wv, bv) in [
                                        ("Opening", w_arr[0], b_arr[0]),
                                        ("Middlegame", w_arr[1], b_arr[1]),
                                        ("Endgame", w_arr[2], b_arr[2]),
                                    ] {
                                        ui.horizontal(|ui| {
                                            ui.label(
                                                RichText::new(name)
                                                    .color(p.text_primary)
                                                    .size(12.0)
                                                    .strong(),
                                            );
                                            ui.with_layout(
                                                Layout::right_to_left(Align::Center),
                                                |ui| {
                                                    ui.label(
                                                        RichText::new(
                                                            bv.map(|v| format!("{:.1}%", v))
                                                                .unwrap_or_else(|| "-".into()),
                                                        )
                                                        .monospace()
                                                        .color(secondary_bar_ink(p))
                                                        .size(11.0),
                                                    );
                                                    ui.label(
                                                        RichText::new("/")
                                                            .color(p.text_muted)
                                                            .size(10.5),
                                                    );
                                                    ui.label(
                                                        RichText::new(
                                                            wv.map(|v| format!("{:.1}%", v))
                                                                .unwrap_or_else(|| "-".into()),
                                                        )
                                                        .monospace()
                                                        .color(p.text_primary)
                                                        .size(11.0)
                                                        .strong(),
                                                    );
                                                },
                                            );
                                        });
                                        let bw = ui.available_width().max(60.0);
                                        for (val_opt, col) in
                                            [(wv, p.text_primary), (bv, secondary_bar_ink(p))]
                                        {
                                            let (br, _) = ui.allocate_exact_size(
                                                vec2(bw, 4.0),
                                                Sense::hover(),
                                            );
                                            let bp = ui.painter_at(br);
                                            bp.rect_filled(
                                                br,
                                                CornerRadius::same(2),
                                                track_fill(p),
                                            );
                                            if let Some(v) = val_opt {
                                                let f = (v as f32 / 100.0).clamp(0.0, 1.0);
                                                if f > 0.0 {
                                                    bp.rect_filled(
                                                        Rect::from_min_size(
                                                            br.min,
                                                            vec2(
                                                                (br.width() * f).max(3.0),
                                                                br.height(),
                                                            ),
                                                        ),
                                                        CornerRadius::same(2),
                                                        col,
                                                    );
                                                }
                                            }
                                            ui.add_space(2.0);
                                        }
                                        ui.add_space(6.0);
                                    }
                                });
                            });
                        });

                        ui.add_space(gutter);

                        // Bottom sub-card: Blunder Rate by Clock & Think Time (2-col side-by-side)
                        studio_card(p).show(ui, |ui| {
                            ui.set_min_width(ui.available_width());
                            card_kicker(ui, p, "BLUNDER RATE BY CLOCK & THINK TIME");
                            ui.add_space(10.0);
                            ui.columns(2, |cols| {
                                render_bucket_column(
                                    &mut cols[0],
                                    "BY CLOCK",
                                    &data.time_trouble.clock_buckets,
                                    p,
                                );
                                render_bucket_column(
                                    &mut cols[1],
                                    "BY THINK TIME",
                                    &data.time_trouble.think_buckets,
                                    p,
                                );
                            });
                        });
                    },
                );
            });

            ui.add_space(gutter);

            // ================================================================
            // ROW 3: ACTIONABLE REVIEW & PATTERNS (3 Balanced Editorial Cards)
            // ================================================================
            let r3_w = row_col_widths(avail_w, &[1.0, 1.05, 1.0], gutter);
            let r3_min_h = 244.0_f32;
            ui.horizontal_top(|ui| {
                ui.spacing_mut().item_spacing.x = gutter;

                // 3A. Worst Time-Trouble Moves (< 60s)
                ui.allocate_ui_with_layout(
                    vec2(r3_w[0], 0.0),
                    Layout::top_down(Align::Min),
                    |ui| {
                        studio_card(p).show(ui, |ui| {
                            ui.set_min_width(ui.available_width());
                            ui.set_min_height(r3_min_h);
                            card_kicker(ui, p, "WORST TIME-TROUBLE MOVES (< 60S)");
                            ui.add_space(12.0);

                            if data.time_trouble.worst_moves.is_empty() {
                                ui.label(
                                    RichText::new("No time-trouble blunders in this filter.")
                                        .color(p.text_muted)
                                        .size(12.5),
                                );
                            } else {
                                let first = &data.time_trouble.worst_moves[0];
                                let orient = if first.color == "black" {
                                    Color::Black
                                } else {
                                    Color::White
                                };
                                ui.horizontal_top(|ui| {
                                    let _ = paint_mini_board(
                                        ui,
                                        104.0,
                                        &first.fen_before,
                                        orient,
                                        pieces,
                                        p,
                                    );
                                    ui.add_space(14.0);
                                    ui.vertical(|ui| {
                                        ui.label(
                                            display_text(
                                                format!("{}. {}", first.move_number, first.san),
                                                20.0,
                                            )
                                            .color(p.text_primary)
                                            .strong(),
                                        );
                                        ui.label(
                                            RichText::new(format!("vs {}", first.opponent))
                                                .color(p.text_secondary)
                                                .size(12.0),
                                        );
                                        ui.add_space(4.0);
                                        ui.label(
                                            RichText::new(format!(
                                                "{:.0}s left  |  -{:.0}% win",
                                                first.clock_seconds, first.win_loss
                                            ))
                                            .monospace()
                                            .color(p.accent)
                                            .size(11.5)
                                            .strong(),
                                        );
                                        ui.add_space(4.0);
                                        ui.label(
                                            RichText::new(&first.headline)
                                                .color(p.text_secondary)
                                                .size(11.5),
                                        );
                                        ui.add_space(6.0);
                                        if ui
                                            .add(
                                                egui::Button::new(
                                                    RichText::new("Inspect move ->")
                                                        .color(p.accent)
                                                        .size(11.5)
                                                        .strong(),
                                                )
                                                .frame(false),
                                            )
                                            .on_hover_cursor(egui::CursorIcon::PointingHand)
                                            .clicked()
                                        {
                                            actions.inspect_move = Some((first.game_id, first.ply));
                                        }
                                    });
                                });

                                if data.time_trouble.worst_moves.len() > 1 {
                                    ui.add_space(12.0);
                                    draw_hairline(ui, ui.available_width(), p);
                                    ui.add_space(6.0);
                                    for m in data.time_trouble.worst_moves.iter().skip(1).take(3) {
                                        ui.horizontal(|ui| {
                                            let left_lbl = format!(
                                                "{}. {} vs {}",
                                                m.move_number, m.san, m.opponent
                                            );
                                            if ui
                                                .add(
                                                    egui::Button::new(
                                                        RichText::new(left_lbl)
                                                            .color(p.text_primary)
                                                            .size(12.0),
                                                    )
                                                    .frame(false),
                                                )
                                                .on_hover_cursor(egui::CursorIcon::PointingHand)
                                                .clicked()
                                            {
                                                actions.inspect_move = Some((m.game_id, m.ply));
                                            }
                                            ui.with_layout(
                                                Layout::right_to_left(Align::Center),
                                                |ui| {
                                                    ui.label(
                                                        RichText::new(format!(
                                                            "{:.0}s  -{:.0}%",
                                                            m.clock_seconds, m.win_loss
                                                        ))
                                                        .monospace()
                                                        .color(p.accent)
                                                        .size(11.0),
                                                    );
                                                },
                                            );
                                        });
                                        ui.add_space(2.0);
                                    }
                                }
                            }
                        });
                    },
                );

                // 3B. Blown Winning Positions (>= 80% Win Chance)
                ui.allocate_ui_with_layout(
                    vec2(r3_w[1], 0.0),
                    Layout::top_down(Align::Min),
                    |ui| {
                        studio_card(p).show(ui, |ui| {
                            ui.set_min_width(ui.available_width());
                            ui.set_min_height(r3_min_h);
                            card_kicker(ui, p, "BLOWN WINNING POSITIONS (>= 80%)");
                            ui.add_space(10.0);

                            if data.blown_wins.is_empty() {
                                ui.label(
                                    RichText::new("No blown wins recorded for this filter.")
                                        .color(p.text_muted)
                                        .size(12.5),
                                );
                            } else {
                                egui::ScrollArea::vertical()
                                    .id_salt("diag_blown_scroll")
                                    .max_height(r3_min_h - 36.0)
                                    .auto_shrink([false, false])
                                    .show(ui, |ui| {
                                        let items: Vec<_> =
                                            data.blown_wins.iter().take(4).collect();
                                        for (idx, bw) in items.iter().enumerate() {
                                            ui.horizontal(|ui| {
                                                let left_w =
                                                    (ui.available_width() - 104.0).max(120.0);
                                                ui.allocate_ui_with_layout(
                                                    vec2(left_w, 0.0),
                                                    Layout::top_down(Align::Min),
                                                    |ui| {
                                                        ui.label(
                                                            RichText::new(format!(
                                                                "vs {} ({}, {})",
                                                                bw.opponent, bw.color, bw.result
                                                            ))
                                                            .color(p.text_primary)
                                                            .size(12.5)
                                                            .strong(),
                                                        );
                                                        ui.label(
                                                            RichText::new(format!(
                                                                "Peak {:.0}% -> {} (-{:.0}%)",
                                                                bw.peak_win_pct,
                                                                bw.slip_san,
                                                                bw.slip_win_loss
                                                            ))
                                                            .monospace()
                                                            .color(p.text_secondary)
                                                            .size(11.0),
                                                        );
                                                        ui.add_space(4.0);
                                                        ui.horizontal(|ui| {
                                                            ui.spacing_mut().item_spacing.x = 10.0;
                                                            if ui
                                                                .add(
                                                                    egui::Button::new(
                                                                        RichText::new("Inspect")
                                                                            .color(p.text_primary)
                                                                            .size(11.5)
                                                                            .strong(),
                                                                    )
                                                                    .fill(subtle_fill(p))
                                                                    .stroke(Stroke::NONE)
                                                                    .corner_radius(
                                                                        CornerRadius::same(6),
                                                                    ),
                                                                )
                                                                .on_hover_cursor(
                                                                    egui::CursorIcon::PointingHand,
                                                                )
                                                                .clicked()
                                                            {
                                                                actions.inspect_move = Some((
                                                                    bw.game_id,
                                                                    bw.slip_ply,
                                                                ));
                                                            }
                                                            if ui
                                                                .add(
                                                                    egui::Button::new(
                                                                        RichText::new("Spar ->")
                                                                            .color(p.accent)
                                                                            .size(11.5)
                                                                            .strong(),
                                                                    )
                                                                    .frame(false),
                                                                )
                                                                .on_hover_cursor(
                                                                    egui::CursorIcon::PointingHand,
                                                                )
                                                                .clicked()
                                                            {
                                                                let col = if bw.color == "black" {
                                                                    Color::Black
                                                                } else {
                                                                    Color::White
                                                                };
                                                                actions.spar_blown_win = Some((
                                                                    bw.fen_at_peak.clone(),
                                                                    format!(
                                                                        "vs {} ({:.0}% peak)",
                                                                        bw.opponent,
                                                                        bw.peak_win_pct
                                                                    ),
                                                                    col,
                                                                ));
                                                            }
                                                        });
                                                    },
                                                );
                                                ui.with_layout(
                                                    Layout::right_to_left(Align::Center),
                                                    |ui| {
                                                        paint_blown_win_sparkline(
                                                            ui,
                                                            vec2(96.0, 50.0),
                                                            bw.peak_win_pct,
                                                            bw.slip_win_loss,
                                                            &bw.outcome,
                                                            p,
                                                        );
                                                    },
                                                );
                                            });
                                            if idx + 1 < items.len() {
                                                ui.add_space(8.0);
                                                draw_hairline(ui, ui.available_width(), p);
                                                ui.add_space(8.0);
                                            }
                                        }
                                    });
                            }
                        });
                    },
                );

                // 3C. Recurring Tactical Themes
                ui.allocate_ui_with_layout(
                    vec2(r3_w[2], 0.0),
                    Layout::top_down(Align::Min),
                    |ui| {
                        studio_card(p).show(ui, |ui| {
                            ui.set_min_width(ui.available_width());
                            ui.set_min_height(r3_min_h);
                            card_kicker(ui, p, "RECURRING TACTICAL THEMES");
                            ui.add_space(10.0);

                            if data.tactical_themes.is_empty() {
                                ui.label(
                                    RichText::new("No tactical motif data yet.")
                                        .color(p.text_muted)
                                        .size(12.5),
                                );
                            } else {
                                egui::ScrollArea::vertical()
                                    .id_salt("diag_themes_scroll")
                                    .max_height(r3_min_h - 36.0)
                                    .auto_shrink([false, false])
                                    .show(ui, |ui| {
                                        let themes: Vec<_> =
                                            data.tactical_themes.iter().take(5).collect();
                                        for (idx, theme) in themes.iter().enumerate() {
                                            let dot_col = theme_dot_color(&theme.tag, p);
                                            ui.horizontal(|ui| {
                                                let (dr, _) = ui.allocate_exact_size(
                                                    vec2(8.0, 14.0),
                                                    Sense::hover(),
                                                );
                                                ui.painter()
                                                    .circle_filled(dr.center(), 3.2, dot_col);
                                                ui.label(
                                                    RichText::new(format_theme_label(&theme.tag))
                                                        .color(p.text_primary)
                                                        .size(12.5)
                                                        .strong(),
                                                );
                                                ui.with_layout(
                                                    Layout::right_to_left(Align::Center),
                                                    |ui| {
                                                        ui.label(
                                                            RichText::new(format!(
                                                                "{}x  |  -{:.1}%",
                                                                theme.count, theme.avg_win_loss
                                                            ))
                                                            .monospace()
                                                            .color(p.text_secondary)
                                                            .size(11.0),
                                                        );
                                                    },
                                                );
                                            });
                                            ui.add_space(4.0);
                                            ui.horizontal_wrapped(|ui| {
                                                ui.spacing_mut().item_spacing = vec2(6.0, 4.0);
                                                for ex in &theme.examples {
                                                    let lbl = format!(
                                                        "{}. {} (-{:.0}%)",
                                                        ex.move_number, ex.san, ex.win_loss
                                                    );
                                                    let chip = egui::Button::new(
                                                        RichText::new(lbl)
                                                            .monospace()
                                                            .color(p.text_secondary)
                                                            .size(11.0),
                                                    )
                                                    .fill(subtle_fill(p))
                                                    .stroke(Stroke::NONE)
                                                    .corner_radius(CornerRadius::same(6));
                                                    if ui
                                                        .add(chip)
                                                        .on_hover_cursor(
                                                            egui::CursorIcon::PointingHand,
                                                        )
                                                        .on_hover_text(format!(
                                                            "vs {} - {}",
                                                            ex.opponent, ex.headline
                                                        ))
                                                        .clicked()
                                                    {
                                                        actions.inspect_move =
                                                            Some((ex.game_id, ex.ply));
                                                    }
                                                }
                                            });
                                            if idx + 1 < themes.len() {
                                                ui.add_space(8.0);
                                                draw_hairline(ui, ui.available_width(), p);
                                                ui.add_space(8.0);
                                            }
                                        }
                                    });
                            }
                        });
                    },
                );
            });

            ui.add_space(16.0);
        });

    actions
}

fn render_side_accuracy_strip(
    ui: &mut Ui,
    label: &str,
    acc: f64,
    bar_color: Color32,
    p: Palette,
) {
    ui.vertical(|ui| {
        ui.horizontal(|ui| {
            ui.label(RichText::new(label).color(p.text_secondary).size(11.5));
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                ui.label(
                    RichText::new(format!("{:.1}%", acc))
                        .monospace()
                        .color(p.text_primary)
                        .size(12.5)
                        .strong(),
                );
            });
        });
        ui.add_space(4.0);
        let w = ui.available_width().max(60.0);
        let (br, _) = ui.allocate_exact_size(vec2(w, 5.0), Sense::hover());
        let bp = ui.painter_at(br);
        bp.rect_filled(br, CornerRadius::same(3), track_fill(p));
        let f = (acc as f32 / 100.0).clamp(0.0, 1.0);
        if f > 0.0 {
            bp.rect_filled(
                Rect::from_min_size(br.min, vec2((br.width() * f).max(4.0), br.height())),
                CornerRadius::same(3),
                bar_color,
            );
        }
    });
}

fn render_bucket_column(ui: &mut Ui, subtitle: &str, buckets: &[ClockBucketRow], p: Palette) {
    ui.vertical(|ui| {
        ui.label(
            RichText::new(subtitle)
                .color(p.text_muted)
                .size(9.5)
                .strong()
                .extra_letter_spacing(0.8),
        );
        ui.add_space(4.0);
        let max_rate = buckets
            .iter()
            .map(|b| b.blunder_rate_pct)
            .fold(10.0_f64, f64::max);
        for b in buckets {
            let col = blunder_spike_color(b.blunder_rate_pct, p);
            paint_compact_bar_row(ui, &b.label, b.blunder_rate_pct, max_rate, col, p);
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn row_col_widths_match_proportional_budget() {
        let widths = row_col_widths(1032.0, &[1.62, 1.0], 16.0);
        assert_eq!(widths.len(), 2);
        let sum: f32 = widths.iter().sum();
        assert!((sum - 1016.0).abs() < 0.01);
        assert!(widths[0] > widths[1]);
    }

    #[test]
    fn derived_metrics_handle_zero_and_single_side_cleanly() {
        assert_eq!(win_rate_pct(0, 0, 0), 0.0);
        assert_eq!(win_rate_pct(26, 0, 24), 52.0);
        assert_eq!(combined_avg_acpl(50.0, 58.8), 54.4);
        assert_eq!(combined_avg_acpl(42.0, 0.0), 42.0);
        assert_eq!(combined_avg_acpl(0.0, 0.0), 0.0);
        assert_eq!(combined_accuracy(72.7, 72.2), 72.5);
        assert_eq!(combined_accuracy(80.0, 0.0), 80.0);
    }
}
