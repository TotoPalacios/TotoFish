use std::f32::consts::{FRAC_PI_2, TAU};

use egui::{
    pos2, vec2, Align, Align2, Color32, CornerRadius, FontId, Id, Layout, Pos2, Rect, RichText,
    Sense, Shape, Stroke, Ui,
};
use shakmaty::{Color, File, Position, Rank, Square};

use crate::chess_util::parse_fen;
use crate::config::{BoardTheme, ReviewMode};
use crate::models::{ActivityDay, BatchReviewStatus, ClockBucketRow, DiagnosticsData, OpeningBleedRow};
use crate::ui::pieces::PieceTextures;
use crate::ui::theme::{
    board_colors, display_text, palette, studio_action_button, studio_empty_state, Palette,
};

const COLLAPSED_OPENINGS_LIMIT: usize = 5;
const STACK_BREAKPOINT_W: f32 = 860.0;
const FULL_ROW_STACK_W: f32 = 720.0;

pub struct DiagnosticsViewState {
    pub data: Option<DiagnosticsData>,
    pub player_filter: String,
    pub color_filter: String,
    pub time_class_filter: String,
    pub batch_mode: ReviewMode,
    pub batch_limit: usize,
    pub openings_expanded: bool,
    pub selected_time_trouble_idx: usize,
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
            openings_expanded: false,
            selected_time_trouble_idx: 0,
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
    pub open_import: bool,
}

// monochrome + restrained red tokens derived directly from Palette
#[derive(Clone, Copy)]
struct DiagColors {
    is_light: bool,
    surface: Color32,
    nested: Color32,
    nested_hover: Color32,
    track: Color32,
    hairline: Color32,
    text_primary: Color32,
    text_secondary: Color32,
    text_muted: Color32,
    white_bar: Color32,
    black_bar: Color32,
    accent: Color32,
    accent_soft: Color32,
    spark_up: Color32,
    spark_down: Color32,
}

impl DiagColors {
    fn from_palette(p: Palette) -> Self {
        Self {
            is_light: p.is_light,
            surface: p.bg_surface,
            nested: p.bg_nested,
            nested_hover: p.bg_hover,
            track: p.track,
            hairline: p.hairline,
            text_primary: p.text_primary,
            text_secondary: p.text_secondary,
            text_muted: p.text_muted,
            white_bar: p.text_primary,
            black_bar: if p.is_light {
                Color32::from_rgb(0x8A, 0x91, 0x9E)
            } else {
                p.text_muted
            },
            accent: p.accent,
            accent_soft: p.accent_soft,
            spark_up: if p.is_light {
                p.green
            } else {
                Color32::from_rgb(0x34, 0xA8, 0x74)
            },
            spark_down: p.accent,
        }
    }
}

fn bento_card(c: DiagColors) -> egui::Frame {
    egui::Frame::new()
        .fill(c.surface)
        .stroke(Stroke::NONE)
        .corner_radius(CornerRadius::same(12))
        .inner_margin(egui::Margin::same(18))
}

fn card_title(ui: &mut Ui, title: &str, c: DiagColors) {
    ui.label(
        RichText::new(title)
            .color(c.text_primary)
            .size(14.5)
            .strong(),
    );
}

fn draw_hairline(ui: &mut Ui, width: f32, c: DiagColors) {
    let (r, _) = ui.allocate_exact_size(vec2(width.max(10.0), 1.0), Sense::hover());
    ui.painter()
        .rect_filled(r, CornerRadius::ZERO, c.hairline);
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

fn visible_opening_count(total: usize, expanded: bool) -> usize {
    if expanded {
        total
    } else {
        total.min(COLLAPSED_OPENINGS_LIMIT)
    }
}

fn clamped_selection_index(selected: usize, len: usize) -> usize {
    if len == 0 {
        0
    } else {
        selected.min(len - 1)
    }
}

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

fn theme_dot_color(tag: &str, c: DiagColors) -> Color32 {
    let lower = tag.to_ascii_lowercase();
    if lower.contains("mate") || lower.contains("king") || lower.contains("blunder") {
        c.accent
    } else {
        c.text_secondary
    }
}

// splits each win-pct step at 50% so green/red segments stay exact and convex when filled
fn sparkline_curve_segments(win_curve: &[f32]) -> Vec<(f32, f32, f32, f32, bool)> {
    if win_curve.len() < 2 {
        return Vec::new();
    }
    let max_idx = (win_curve.len() - 1) as f32;
    let mut out = Vec::with_capacity(win_curve.len());
    for i in 0..(win_curve.len() - 1) {
        let t0 = i as f32 / max_idx;
        let t1 = (i + 1) as f32 / max_idx;
        let y0 = win_curve[i].clamp(0.0, 100.0);
        let y1 = win_curve[i + 1].clamp(0.0, 100.0);
        let crosses = (y0 > 50.0 && y1 < 50.0) || (y0 < 50.0 && y1 > 50.0);
        if !crosses {
            let above = y0 > 50.0 || y1 > 50.0 || (y0 == 50.0 && y1 == 50.0);
            out.push((t0, y0, t1, y1, above));
        } else {
            let frac = ((50.0 - y0) / (y1 - y0)).clamp(0.0, 1.0);
            let tm = t0 + (t1 - t0) * frac;
            out.push((t0, y0, tm, 50.0, y0 > 50.0));
            out.push((tm, 50.0, t1, y1, y1 > 50.0));
        }
    }
    out
}

fn fit_text_ellipsis(ui: &Ui, text: &str, font: FontId, max_w: f32) -> (String, bool) {
    if max_w <= 12.0 {
        return (String::new(), !text.is_empty());
    }
    let full = ui
        .painter()
        .layout_no_wrap(text.to_string(), font.clone(), Color32::WHITE);
    if full.size().x <= max_w {
        return (text.to_string(), false);
    }
    let chars: Vec<char> = text.chars().collect();
    let mut lo = 0usize;
    let mut hi = chars.len();
    let mut best = String::from("...");
    while lo <= hi {
        let mid = (lo + hi) / 2;
        let mut candidate: String = chars[..mid].iter().collect();
        while candidate.ends_with(' ') {
            candidate.pop();
        }
        candidate.push_str("...");
        let w = ui
            .painter()
            .layout_no_wrap(candidate.clone(), font.clone(), Color32::WHITE)
            .size()
            .x;
        if w <= max_w {
            best = candidate;
            lo = mid + 1;
        } else if mid == 0 {
            break;
        } else {
            hi = mid - 1;
        }
    }
    (best, true)
}

fn draw_side_dot(painter: &egui::Painter, center: Pos2, radius: f32, is_white: bool, c: DiagColors) {
    if is_white {
        painter.circle_filled(center, radius, Color32::from_rgb(0xF4, 0xF4, 0xF5));
        if c.is_light {
            painter.circle_stroke(center, radius, Stroke::new(1.0, c.text_muted));
        }
    } else {
        painter.circle_filled(center, radius, Color32::from_rgb(0x27, 0x27, 0x2A));
        painter.circle_stroke(center, radius, Stroke::new(1.0, c.text_muted));
    }
}

fn paint_editorial_ring(
    ui: &mut Ui,
    diameter: f32,
    fraction: f32,
    stroke_w: f32,
    arc_color: Color32,
    center_value: &str,
    center_sub: &str,
    c: DiagColors,
) {
    let (rect, _) = ui.allocate_exact_size(vec2(diameter, diameter), Sense::hover());
    let painter = ui.painter_at(rect);
    let center = rect.center();
    let radius = (diameter * 0.5) - stroke_w * 0.65;

    painter.circle_stroke(center, radius, Stroke::new(stroke_w, c.track));

    let clamped = fraction.clamp(0.0, 1.0);
    let anim_frac = ui
        .ctx()
        .animate_value_with_time(Id::unique("diag_rev_ring"), clamped, 0.28)
        .clamp(0.0, 1.0);
    if anim_frac > 0.005 {
        let segs = ((anim_frac * 72.0).ceil() as usize).max(8);
        let mut pts = Vec::with_capacity(segs + 1);
        for i in 0..=segs {
            let t = i as f32 / segs as f32;
            let angle = -FRAC_PI_2 + t * anim_frac * TAU;
            pts.push(pos2(
                center.x + radius * angle.cos(),
                center.y + radius * angle.sin(),
            ));
        }
        painter.add(Shape::line(pts.clone(), Stroke::new(stroke_w, arc_color)));
        if let (Some(&start), Some(&end)) = (pts.first(), pts.last()) {
            painter.circle_filled(start, stroke_w * 0.5, arc_color);
            painter.circle_filled(end, stroke_w * 0.5, arc_color);
        }
    }

    painter.text(
        pos2(center.x, center.y - diameter * 0.08),
        Align2::CENTER_CENTER,
        center_value,
        FontId::monospace((diameter * 0.21).clamp(16.0, 23.0)),
        c.text_primary,
    );
    painter.text(
        pos2(center.x, center.y + diameter * 0.16),
        Align2::CENTER_CENTER,
        center_sub,
        FontId::proportional(11.0),
        c.text_muted,
    );
}

fn paint_seven_day_strip(ui: &mut Ui, days: &[ActivityDay], c: DiagColors) {
    let w = ui.available_width().max(160.0);
    let gap = 6.0_f32;
    let count = days.len();
    if count == 0 {
        return;
    }
    let cell_w = ((w - gap * (count.saturating_sub(1) as f32)) / count as f32).max(18.0);
    let cell_h = 42.0_f32;

    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = gap;
        for d in days {
            let (rect, resp) = ui.allocate_exact_size(vec2(cell_w, cell_h), Sense::hover());
            let painter = ui.painter_at(rect);
            painter.rect_filled(rect, CornerRadius::same(6), c.nested);
            painter.text(
                pos2(rect.center().x, rect.top() + 15.0),
                Align2::CENTER_CENTER,
                &d.label,
                FontId::proportional(11.5),
                if d.active {
                    c.text_primary
                } else {
                    c.text_muted
                },
            );
            let bar_w = (cell_w - 14.0).clamp(10.0, 26.0);
            let bar_r = Rect::from_center_size(
                pos2(rect.center().x, rect.bottom() - 10.0),
                vec2(bar_w, 3.5),
            );
            painter.rect_filled(
                bar_r,
                CornerRadius::same(2),
                if d.active { c.accent } else { c.track },
            );
            let tip = if d.active {
                format!("{}: active", d.date)
            } else {
                format!("{}: no activity", d.date)
            };
            resp.on_hover_text(tip);
        }
    });
}

fn paint_phase_radar(
    ui: &mut Ui,
    size: f32,
    white_vals: [Option<f64>; 3],
    black_vals: [Option<f64>; 3],
    c: DiagColors,
) {
    let (rect, _) = ui.allocate_exact_size(vec2(size, size), Sense::hover());
    let painter = ui.painter_at(rect);
    let center = pos2(rect.center().x, rect.center().y + 10.0);
    let radius = (size * 0.35).max(38.0);
    // top (opening), bottom-left (middlegame), bottom-right (endgame)
    let angles: [f32; 3] = [-FRAC_PI_2, -FRAC_PI_2 + 2.0 * TAU / 3.0, -FRAC_PI_2 + TAU / 3.0];
    let labels = ["Opening", "Middlegame", "Endgame"];

    for step in [0.33_f32, 0.66, 1.0] {
        let poly: Vec<Pos2> = angles
            .iter()
            .map(|a| {
                pos2(
                    center.x + radius * step * a.cos(),
                    center.y + radius * step * a.sin(),
                )
            })
            .collect();
        painter.add(Shape::closed_line(poly, Stroke::new(1.0, c.hairline)));
    }
    for (idx, a) in angles.iter().enumerate() {
        let tip = pos2(center.x + radius * a.cos(), center.y + radius * a.sin());
        painter.line_segment([center, tip], Stroke::new(1.0, c.hairline));
        let lbl_pos = match idx {
            0 => pos2(center.x, center.y - radius - 14.0),
            1 => pos2(center.x + radius * a.cos() - 6.0, center.y + radius * a.sin() + 14.0),
            _ => pos2(center.x + radius * a.cos() + 6.0, center.y + radius * a.sin() + 14.0),
        };
        painter.text(
            lbl_pos,
            Align2::CENTER_CENTER,
            labels[idx],
            FontId::proportional(10.5),
            c.text_muted,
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
                let frac = (v.unwrap_or(0.0) as f32 / 100.0).clamp(0.08, 1.0);
                pos2(
                    center.x + radius * frac * angles[i].cos(),
                    center.y + radius * frac * angles[i].sin(),
                )
            })
            .collect();
        Some(pts)
    };

    if let Some(pts) = poly_for(black_vals) {
        let fill = Color32::from_rgba_unmultiplied(
            c.black_bar.r(),
            c.black_bar.g(),
            c.black_bar.b(),
            34,
        );
        painter.add(Shape::convex_polygon(pts, fill, Stroke::new(1.5, c.black_bar)));
    }

    if let Some(pts) = poly_for(white_vals) {
        let fill = Color32::from_rgba_unmultiplied(
            c.white_bar.r(),
            c.white_bar.g(),
            c.white_bar.b(),
            30,
        );
        painter.add(Shape::convex_polygon(
            pts.clone(),
            fill,
            Stroke::new(1.8, c.white_bar),
        ));
        for pt in pts {
            painter.circle_filled(pt, 2.5, c.white_bar);
        }
    }
}

fn paint_bar_row(ui: &mut Ui, salt: &str, bucket: &ClockBucketRow, max_pct: f64, c: DiagColors) {
    let w = ui.available_width().max(140.0);
    let (rect, resp) = ui.allocate_exact_size(vec2(w, 26.0), Sense::hover());
    let painter = ui.painter_at(rect);

    let lbl_w = 56.0_f32;
    let val_w = 48.0_f32;
    let bar_x0 = rect.left() + lbl_w;
    let bar_x1 = (rect.right() - val_w - 10.0).max(bar_x0 + 36.0);
    let cy = rect.center().y;

    painter.text(
        pos2(rect.left(), cy),
        Align2::LEFT_CENTER,
        &bucket.label,
        FontId::monospace(11.5),
        c.text_secondary,
    );

    let bar_rect = Rect::from_min_max(pos2(bar_x0, cy - 3.0), pos2(bar_x1, cy + 3.0));
    painter.rect_filled(bar_rect, CornerRadius::same(3), c.track);

    let frac = if max_pct > 0.0 {
        (bucket.blunder_rate_pct / max_pct).clamp(0.0, 1.0) as f32
    } else {
        0.0
    };
    let anim_frac = ui
        .ctx()
        .animate_value_with_time(Id::unique(("diag_bar", salt, &bucket.label)), frac, 0.24)
        .clamp(0.0, 1.0);
    let is_critical = bucket.blunder_rate_pct >= 18.0;
    let bar_color = if is_critical {
        c.accent
    } else if c.is_light {
        c.white_bar
    } else {
        Color32::from_rgb(0xD4, 0xD4, 0xD8)
    };
    if anim_frac > 0.004 {
        let fill_w = (bar_rect.width() * anim_frac).max(5.0);
        painter.rect_filled(
            Rect::from_min_size(bar_rect.min, vec2(fill_w, bar_rect.height())),
            CornerRadius::same(3),
            bar_color,
        );
    }

    painter.text(
        pos2(rect.right(), cy),
        Align2::RIGHT_CENTER,
        format!("{:.1}%", bucket.blunder_rate_pct),
        FontId::monospace(11.5),
        if is_critical {
            c.accent
        } else {
            c.text_primary
        },
    );

    resp.on_hover_text(format!(
        "{} blunders in {} moves",
        bucket.blunders, bucket.moves
    ));
}

fn paint_blown_win_sparkline(ui: &mut Ui, size: egui::Vec2, win_curve: &[f32], c: DiagColors) {
    let (rect, _) = ui.allocate_exact_size(size, Sense::hover());
    let painter = ui.painter_at(rect);
    let inner = rect.shrink2(vec2(2.0, 4.0));
    if inner.width() <= 8.0 || inner.height() <= 8.0 {
        return;
    }

    let mid_y = inner.bottom() - inner.height() * 0.5;
    painter.line_segment(
        [pos2(inner.left(), mid_y), pos2(inner.right(), mid_y)],
        Stroke::new(1.0, c.hairline),
    );

    let segs = sparkline_curve_segments(win_curve);
    if segs.is_empty() {
        return;
    }

    let to_pos = |t: f32, pct: f32| -> Pos2 {
        pos2(
            inner.left() + t * inner.width(),
            inner.bottom() - (pct / 100.0).clamp(0.0, 1.0) * inner.height(),
        )
    };

    for (t0, y0, t1, y1, above_50) in segs {
        let p0 = to_pos(t0, y0);
        let p1 = to_pos(t1, y1);
        let col = if above_50 { c.spark_up } else { c.spark_down };
        let fill = Color32::from_rgba_unmultiplied(col.r(), col.g(), col.b(), 34);
        painter.add(Shape::convex_polygon(
            vec![pos2(p0.x, mid_y), p0, p1, pos2(p1.x, mid_y)],
            fill,
            Stroke::NONE,
        ));
        painter.line_segment([p0, p1], Stroke::new(1.6, col));
    }
}

fn paint_mini_board(
    ui: &mut Ui,
    size: f32,
    fen: &str,
    orientation: Color,
    pieces: &PieceTextures,
    board_theme: BoardTheme,
) -> Option<egui::Response> {
    let board = parse_fen(fen).ok()?;
    let (rect, resp) = ui.allocate_exact_size(vec2(size, size), Sense::click());
    let painter = ui.painter_at(rect);
    let bc = board_colors(board_theme);

    painter.rect_filled(rect, CornerRadius::same(6), bc.dark);
    let inner = rect.shrink(1.0);
    let sq_sz = inner.width() / 8.0;

    for rank_i in 0..8usize {
        for file_i in 0..8usize {
            let (f, r) = if orientation == Color::White {
                (file_i, 7 - rank_i)
            } else {
                (7 - file_i, rank_i)
            };
            let sq_rect = Rect::from_min_size(
                pos2(
                    inner.left() + file_i as f32 * sq_sz,
                    inner.top() + rank_i as f32 * sq_sz,
                ),
                vec2(sq_sz, sq_sz),
            );
            let is_light = (f + r) % 2 == 1;
            painter.rect_filled(
                sq_rect,
                CornerRadius::ZERO,
                if is_light { bc.light } else { bc.dark },
            );

            let sq = Square::from_coords(File::new(f as u32), Rank::new(r as u32));
            if let Some(piece) = board.board().piece_at(sq) {
                let tex = pieces.get(piece.color, piece.role);
                painter.image(
                    tex.id(),
                    sq_rect.shrink(sq_sz * 0.04),
                    Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)),
                    Color32::WHITE,
                );
            }
        }
    }
    Some(resp)
}

fn paint_bleed_row(ui: &mut Ui, row: &OpeningBleedRow, table_w: f32, c: DiagColors) {
    let (rect, resp) = ui.allocate_exact_size(vec2(table_w, 34.0), Sense::hover());
    let painter = ui.painter_at(rect);
    if resp.hovered() {
        painter.rect_filled(rect, CornerRadius::same(4), c.nested);
    }
    let cy = rect.center().y;

    let x_side = rect.left() + 8.0;
    let x_eco = rect.left() + 24.0;
    let x_name = rect.left() + 68.0;
    let x_blunder = rect.right() - 4.0;
    let x_eval = rect.right() - 78.0;
    let x_wdl = rect.right() - 148.0;
    let max_name_w = (x_wdl - 56.0 - x_name).max(70.0);

    draw_side_dot(&painter, pos2(x_side, cy), 4.2, row.color == "white", c);

    painter.text(
        pos2(x_eco, cy),
        Align2::LEFT_CENTER,
        &row.eco,
        FontId::monospace(11.5),
        c.text_muted,
    );

    let (name_disp, _) = fit_text_ellipsis(ui, &row.opening_name, FontId::proportional(12.5), max_name_w);
    painter.text(
        pos2(x_name, cy),
        Align2::LEFT_CENTER,
        name_disp,
        FontId::proportional(12.5),
        c.text_primary,
    );

    painter.text(
        pos2(x_wdl, cy),
        Align2::RIGHT_CENTER,
        format!("{}/{}/{}", row.wins, row.draws, row.losses),
        FontId::monospace(11.5),
        c.text_secondary,
    );

    let ev_pawns = row.avg_eval_cp_at_exit / 100.0;
    let ev_col = if ev_pawns < -0.5 {
        c.accent
    } else if ev_pawns >= 0.5 {
        c.spark_up
    } else {
        c.text_primary
    };
    painter.text(
        pos2(x_eval, cy),
        Align2::RIGHT_CENTER,
        format!("{:+.2}", ev_pawns),
        FontId::monospace(12.0),
        ev_col,
    );

    let bl_col = if row.blunder_rate_pct >= 18.0 {
        c.accent
    } else {
        c.text_secondary
    };
    painter.text(
        pos2(x_blunder, cy),
        Align2::RIGHT_CENTER,
        format!("{:.1}%", row.blunder_rate_pct),
        FontId::monospace(11.5),
        bl_col,
    );

    painter.line_segment(
        [
            pos2(rect.left(), rect.bottom()),
            pos2(rect.right(), rect.bottom()),
        ],
        Stroke::new(1.0, c.hairline),
    );

    resp.on_hover_text(format!(
        "{} ({})\n{} games  |  {}/{}/{}  |  exit {:+.2}",
        row.opening_name, row.color, row.games, row.wins, row.draws, row.losses, ev_pawns
    ));
}

fn paint_kpi_tile(
    ui: &mut Ui,
    w: f32,
    h: f32,
    value: &str,
    label: &str,
    value_color: Color32,
    c: DiagColors,
) {
    let (rect, _) = ui.allocate_exact_size(vec2(w, h), Sense::hover());
    let painter = ui.painter_at(rect);
    painter.rect_filled(rect, CornerRadius::same(8), c.nested);
    painter.text(
        pos2(rect.left() + 12.0, rect.top() + 20.0),
        Align2::LEFT_CENTER,
        value,
        FontId::monospace(19.0),
        value_color,
    );
    painter.text(
        pos2(rect.left() + 12.0, rect.bottom() - 14.0),
        Align2::LEFT_CENTER,
        label,
        FontId::proportional(11.0),
        c.text_muted,
    );
}

fn paint_plan_tile(
    ui: &mut Ui,
    w: f32,
    h: f32,
    id: Id,
    count: usize,
    label: &str,
    clickable: bool,
    c: DiagColors,
) -> egui::Response {
    let sense = if clickable {
        Sense::click()
    } else {
        Sense::hover()
    };
    let (rect, resp) = ui.allocate_exact_size(vec2(w, h), sense);
    let _ = id;
    let fill = if clickable && resp.hovered() {
        c.nested_hover
    } else {
        c.nested
    };
    let painter = ui.painter_at(rect);
    painter.rect_filled(rect, CornerRadius::same(8), fill);
    painter.text(
        pos2(rect.left() + 12.0, rect.top() + 21.0),
        Align2::LEFT_CENTER,
        count.to_string(),
        FontId::monospace(20.0),
        c.text_primary,
    );
    painter.text(
        pos2(rect.left() + 12.0, rect.bottom() - 14.0),
        Align2::LEFT_CENTER,
        label,
        FontId::proportional(11.0),
        if clickable {
            c.text_secondary
        } else {
            c.text_muted
        },
    );
    if clickable {
        resp.on_hover_cursor(egui::CursorIcon::PointingHand)
    } else {
        resp
    }
}

fn paint_side_accuracy_tile(
    ui: &mut Ui,
    w: f32,
    label: &str,
    acc: f64,
    is_white: bool,
    bar_color: Color32,
    c: DiagColors,
) {
    let h = 48.0_f32;
    let (rect, _) = ui.allocate_exact_size(vec2(w, h), Sense::hover());
    let painter = ui.painter_at(rect);
    painter.rect_filled(rect, CornerRadius::same(8), c.nested);

    draw_side_dot(&painter, pos2(rect.left() + 16.0, rect.top() + 17.0), 4.2, is_white, c);
    painter.text(
        pos2(rect.left() + 27.0, rect.top() + 17.0),
        Align2::LEFT_CENTER,
        label,
        FontId::proportional(11.5),
        c.text_secondary,
    );
    painter.text(
        pos2(rect.right() - 12.0, rect.top() + 17.0),
        Align2::RIGHT_CENTER,
        format!("{:.1}%", acc),
        FontId::monospace(12.5),
        c.text_primary,
    );

    let bar_rect = Rect::from_min_max(
        pos2(rect.left() + 12.0, rect.bottom() - 14.0),
        pos2(rect.right() - 12.0, rect.bottom() - 9.0),
    );
    painter.rect_filled(bar_rect, CornerRadius::same(3), c.track);
    let f = (acc as f32 / 100.0).clamp(0.0, 1.0);
    let anim_f = ui
        .ctx()
        .animate_value_with_time(Id::unique(("diag_side_bar", label)), f, 0.24)
        .clamp(0.0, 1.0);
    if anim_f > 0.004 {
        let fill_w = (bar_rect.width() * anim_f).max(4.0);
        painter.rect_filled(
            Rect::from_min_size(bar_rect.min, vec2(fill_w, bar_rect.height())),
            CornerRadius::same(3),
            bar_color,
        );
    }
}

fn render_bucket_column(ui: &mut Ui, subtitle: &str, buckets: &[ClockBucketRow], c: DiagColors) {
    ui.vertical(|ui| {
        ui.label(
            RichText::new(subtitle)
                .color(c.text_muted)
                .size(10.5)
                .strong()
                .extra_letter_spacing(0.8),
        );
        ui.add_space(6.0);
        let max_rate = buckets
            .iter()
            .map(|b| b.blunder_rate_pct)
            .fold(10.0_f64, f64::max);
        for b in buckets {
            paint_bar_row(ui, subtitle, b, max_rate, c);
        }
    });
}

fn render_performance_card(
    ui: &mut Ui,
    data: &DiagnosticsData,
    c: DiagColors,
    min_h: f32,
) {
    bento_card(c).show(ui, |ui| {
        ui.set_min_width(ui.available_width());
        if min_h > 0.0 {
            ui.set_min_height(min_h);
        }

        let rev_frac = if data.overview.total_games > 0 {
            data.overview.reviewed_games as f32 / data.overview.total_games as f32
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
        let avg_acpl = combined_avg_acpl(data.overview.white_acpl, data.overview.black_acpl);

        ui.horizontal(|ui| {
            card_title(ui, "Performance Overview", c);
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                ui.label(
                    RichText::new(format!(
                        "{} / {} reviewed · {}W - {}D - {}L",
                        data.overview.reviewed_games,
                        data.overview.total_games,
                        data.overview.wins,
                        data.overview.draws,
                        data.overview.losses
                    ))
                    .monospace()
                    .color(c.text_secondary)
                    .size(11.5),
                );
            });
        });
        ui.add_space(16.0);

        ui.horizontal_top(|ui| {
            ui.spacing_mut().item_spacing.x = 16.0;
            paint_editorial_ring(
                ui,
                102.0,
                rev_frac,
                8.5,
                c.accent,
                &format!("{:.0}%", (rev_frac * 100.0).round()),
                "Reviewed",
                c,
            );

            let right_w = ui.available_width().max(240.0);
            ui.allocate_ui_with_layout(
                vec2(right_w, 0.0),
                Layout::top_down(Align::Min),
                |ui| {
                    let gap = 8.0_f32;
                    let kpi_w = ((right_w - gap * 3.0) / 4.0).max(58.0);
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = gap;
                        paint_kpi_tile(
                            ui,
                            kpi_w,
                            56.0,
                            &format!("{:.1}%", overall_acc),
                            "Avg accuracy",
                            c.text_primary,
                            c,
                        );
                        paint_kpi_tile(
                            ui,
                            kpi_w,
                            56.0,
                            &format!("{:.0}%", wr),
                            "Win rate",
                            c.text_primary,
                            c,
                        );
                        paint_kpi_tile(
                            ui,
                            kpi_w,
                            56.0,
                            &format!("{:.1}", avg_acpl),
                            "Avg ACPL",
                            c.text_primary,
                            c,
                        );
                        let bl_col = if data.overview.avg_blunders_per_game > 0.0 {
                            c.accent
                        } else {
                            c.text_primary
                        };
                        paint_kpi_tile(
                            ui,
                            kpi_w,
                            56.0,
                            &format!("{:.2}", data.overview.avg_blunders_per_game),
                            "Blunders / game",
                            bl_col,
                            c,
                        );
                    });

                    ui.add_space(8.0);

                    let side_w = ((right_w - gap) / 2.0).max(110.0);
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = gap;
                        paint_side_accuracy_tile(
                            ui,
                            side_w,
                            "White accuracy",
                            data.overview.white_accuracy,
                            true,
                            c.white_bar,
                            c,
                        );
                        paint_side_accuracy_tile(
                            ui,
                            side_w,
                            "Black accuracy",
                            data.overview.black_accuracy,
                            false,
                            c.black_bar,
                            c,
                        );
                    });
                },
            );
        });
    });
}

fn render_todays_plan_card(
    ui: &mut Ui,
    data: &DiagnosticsData,
    c: DiagColors,
    min_h: f32,
    actions: &mut DiagnosticsActions,
) {
    bento_card(c).show(ui, |ui| {
        ui.set_min_width(ui.available_width());
        if min_h > 0.0 {
            ui.set_min_height(min_h);
        }

        ui.horizontal(|ui| {
            card_title(ui, "Today's Plan", c);
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                let active = data.activity.streak > 0;
                egui::Frame::new()
                    .fill(if active { c.accent_soft } else { c.nested })
                    .stroke(Stroke::NONE)
                    .corner_radius(CornerRadius::same(6))
                    .inner_margin(egui::Margin::symmetric(8, 3))
                    .show(ui, |ui| {
                        ui.horizontal(|ui| {
                            ui.spacing_mut().item_spacing.x = 5.0;
                            if active {
                                let (dr, _) =
                                    ui.allocate_exact_size(vec2(6.0, 12.0), Sense::hover());
                                ui.painter().circle_filled(dr.center(), 3.0, c.accent);
                            }
                            ui.label(
                                RichText::new(format!("{}-day streak", data.activity.streak))
                                    .monospace()
                                    .color(if active { c.accent } else { c.text_muted })
                                    .size(11.0)
                                    .strong(),
                            );
                        });
                    });
            });
        });

        ui.add_space(16.0);

        let inner_w = ui.available_width().max(180.0);
        let gap = 8.0_f32;
        let tile_w = ((inner_w - gap * 2.0) / 3.0).max(56.0);
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = gap;
            if paint_plan_tile(
                ui,
                tile_w,
                60.0,
                Id::unique("diag_due_drills"),
                data.activity.due_drills,
                "Due drills ->",
                true,
                c,
            )
            .clicked()
            {
                actions.go_drills = true;
            }
            if paint_plan_tile(
                ui,
                tile_w,
                60.0,
                Id::unique("diag_due_rep"),
                data.activity.due_repertoire_nodes,
                "Repertoire ->",
                true,
                c,
            )
            .clicked()
            {
                actions.go_repertoire = true;
            }
            let _ = paint_plan_tile(
                ui,
                tile_w,
                60.0,
                Id::unique("diag_unrev"),
                data.overview.unreviewed_games,
                "Unreviewed",
                false,
                c,
            );
        });

        ui.add_space(10.0);
        paint_seven_day_strip(ui, &data.activity.days, c);
    });
}

fn render_openings_card(
    ui: &mut Ui,
    data: &DiagnosticsData,
    openings_expanded: &mut bool,
    c: DiagColors,
    min_h: f32,
) {
    bento_card(c).show(ui, |ui| {
        ui.set_min_width(ui.available_width());
        if min_h > 0.0 {
            ui.set_min_height(min_h);
        }

        ui.horizontal(|ui| {
            card_title(ui, "Opening Eval Bleed", c);
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                egui::Frame::new()
                    .fill(c.nested)
                    .stroke(Stroke::NONE)
                    .corner_radius(CornerRadius::same(6))
                    .inner_margin(egui::Margin::symmetric(8, 3))
                    .show(ui, |ui| {
                        ui.label(
                            RichText::new("Sorted by lowest exit evaluation")
                                .color(c.text_secondary)
                                .size(11.0),
                        );
                    });
            });
        });
        ui.add_space(12.0);

        if data.opening_bleed.is_empty() {
            ui.label(
                RichText::new("No reviewed openings yet.")
                    .color(c.text_muted)
                    .size(12.5),
            );
            return;
        }

        let table_w = ui.available_width().max(300.0);
        let (hrect, _) = ui.allocate_exact_size(vec2(table_w, 22.0), Sense::hover());
        let hp = ui.painter_at(hrect);
        let hy = hrect.center().y;
        let hfont = FontId::proportional(10.5);
        hp.text(pos2(hrect.left() + 24.0, hy), Align2::LEFT_CENTER, "ECO", hfont.clone(), c.text_muted);
        hp.text(pos2(hrect.left() + 68.0, hy), Align2::LEFT_CENTER, "OPENING", hfont.clone(), c.text_muted);
        hp.text(pos2(hrect.right() - 148.0, hy), Align2::RIGHT_CENTER, "W/D/L", hfont.clone(), c.text_muted);
        hp.text(pos2(hrect.right() - 78.0, hy), Align2::RIGHT_CENTER, "EXIT EVAL", hfont.clone(), c.text_muted);
        hp.text(pos2(hrect.right() - 4.0, hy), Align2::RIGHT_CENTER, "BLUNDER %", hfont, c.text_muted);
        hp.line_segment(
            [pos2(hrect.left(), hrect.bottom()), pos2(hrect.right(), hrect.bottom())],
            Stroke::new(1.0, c.hairline),
        );

        let total = data.opening_bleed.len();
        let shown = visible_opening_count(total, *openings_expanded);
        for row in data.opening_bleed.iter().take(shown) {
            paint_bleed_row(ui, row, table_w, c);
        }

        if total > COLLAPSED_OPENINGS_LIMIT {
            ui.add_space(8.0);
            let lbl = if *openings_expanded {
                "Show top 5 (^ Collapse)".to_string()
            } else {
                format!("View all {} openings (v Expand)", total)
            };
            let btn = egui::Button::new(
                RichText::new(lbl).color(c.text_secondary).size(11.5),
            )
            .fill(c.nested)
            .stroke(Stroke::NONE)
            .corner_radius(CornerRadius::same(6))
            .min_size(vec2(table_w, 28.0));
            if ui
                .add(btn)
                .on_hover_cursor(egui::CursorIcon::PointingHand)
                .clicked()
            {
                *openings_expanded = !*openings_expanded;
            }
        }
    });
}

fn render_phase_accuracy_card(
    ui: &mut Ui,
    data: &DiagnosticsData,
    c: DiagColors,
    min_h: f32,
) {
    bento_card(c).show(ui, |ui| {
        ui.set_min_width(ui.available_width());
        if min_h > 0.0 {
            ui.set_min_height(min_h);
        }

        ui.horizontal(|ui| {
            card_title(ui, "Phase Accuracy", c);
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                ui.spacing_mut().item_spacing.x = 6.0;
                ui.label(RichText::new("Black").color(c.text_secondary).size(11.5));
                let (bd, _) = ui.allocate_exact_size(vec2(10.0, 12.0), Sense::hover());
                draw_side_dot(ui.painter(), bd.center(), 4.0, false, c);
                ui.add_space(6.0);
                ui.label(RichText::new("White").color(c.text_primary).size(11.5));
                let (wd, _) = ui.allocate_exact_size(vec2(10.0, 12.0), Sense::hover());
                draw_side_dot(ui.painter(), wd.center(), 4.0, true, c);
            });
        });
        ui.add_space(16.0);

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

        let avail = ui.available_width().max(260.0);
        let radar_sz = (avail * 0.37).clamp(146.0, 180.0);
        ui.horizontal_top(|ui| {
            ui.spacing_mut().item_spacing.x = 18.0;
            paint_phase_radar(ui, radar_sz, w_arr, b_arr, c);

            let bars_w = ui.available_width().max(110.0);
            ui.allocate_ui_with_layout(
                vec2(bars_w, 0.0),
                Layout::top_down(Align::Min),
                |ui| {
                    ui.spacing_mut().item_spacing.y = 3.0;
                    for (name, wv, bv) in [
                        ("Opening", w_arr[0], b_arr[0]),
                        ("Middlegame", w_arr[1], b_arr[1]),
                        ("Endgame", w_arr[2], b_arr[2]),
                    ] {
                        ui.label(
                            RichText::new(name).color(c.text_secondary).size(12.0),
                        );
                        ui.add_space(2.0);
                        for (bar_i, (val_opt, col)) in [(wv, c.white_bar), (bv, c.black_bar)].into_iter().enumerate() {
                            let (br, _) =
                                ui.allocate_exact_size(vec2(bars_w, 5.0), Sense::hover());
                            let bp = ui.painter_at(br);
                            bp.rect_filled(br, CornerRadius::same(3), c.track);
                            if let Some(v) = val_opt {
                                let f = (v as f32 / 100.0).clamp(0.0, 1.0);
                                let anim_f = ui
                                    .ctx()
                                    .animate_value_with_time(
                                        Id::unique(("diag_phase_bar", name, bar_i)),
                                        f,
                                        0.24,
                                    )
                                    .clamp(0.0, 1.0);
                                if anim_f > 0.004 {
                                    bp.rect_filled(
                                        Rect::from_min_size(
                                            br.min,
                                            vec2((br.width() * anim_f).max(4.0), br.height()),
                                        ),
                                        CornerRadius::same(3),
                                        col,
                                    );
                                }
                            }
                            ui.add_space(1.0);
                        }
                        ui.horizontal(|ui| {
                            ui.label(
                                RichText::new(
                                    wv.map(|v| format!("{:.1}%", v))
                                        .unwrap_or_else(|| "-".into()),
                                )
                                .monospace()
                                .color(c.text_primary)
                                .size(11.5)
                                .strong(),
                            );
                            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                ui.label(
                                    RichText::new(
                                        bv.map(|v| format!("{:.1}%", v))
                                            .unwrap_or_else(|| "-".into()),
                                    )
                                    .monospace()
                                    .color(c.text_secondary)
                                    .size(11.5),
                                );
                            });
                        });
                        ui.add_space(8.0);
                    }
                },
            );
        });
    });
}

fn render_time_trouble_card(
    ui: &mut Ui,
    data: &DiagnosticsData,
    selected_time_trouble_idx: &mut usize,
    pieces: &PieceTextures,
    board_theme: BoardTheme,
    c: DiagColors,
    min_h: f32,
    actions: &mut DiagnosticsActions,
) {
    bento_card(c).show(ui, |ui| {
        ui.set_min_width(ui.available_width());
        if min_h > 0.0 {
            ui.set_min_height(min_h);
        }

        card_title(ui, "Worst Time-Trouble Moves (< 60s)", c);
        ui.add_space(14.0);

        let worst = &data.time_trouble.worst_moves;
        if worst.is_empty() {
            ui.label(
                RichText::new("No time-trouble blunders in this filter.")
                    .color(c.text_muted)
                    .size(12.5),
            );
            return;
        }

        let sel_idx = clamped_selection_index(*selected_time_trouble_idx, worst.len());
        let featured = &worst[sel_idx];
        let orient = if featured.color == "black" {
            Color::Black
        } else {
            Color::White
        };

        ui.horizontal_top(|ui| {
            ui.spacing_mut().item_spacing.x = 14.0;
            if let Some(board_resp) = paint_mini_board(
                ui,
                144.0,
                &featured.fen_before,
                orient,
                pieces,
                board_theme,
            ) {
                if board_resp
                    .on_hover_cursor(egui::CursorIcon::PointingHand)
                    .on_hover_text("Inspect move")
                    .clicked()
                {
                    actions.inspect_move = Some((featured.game_id, featured.ply));
                }
            } else {
                egui::Frame::new()
                    .fill(c.nested)
                    .corner_radius(CornerRadius::same(6))
                    .inner_margin(egui::Margin::same(12))
                    .show(ui, |ui| {
                        ui.label(
                            RichText::new(format!("{}. {}", featured.move_number, featured.san))
                                .monospace()
                                .color(c.text_primary)
                                .size(13.0)
                                .strong(),
                        );
                    });
            }

            ui.vertical(|ui| {
                ui.label(
                    RichText::new(format!(
                        "{}. {} vs {}",
                        featured.move_number, featured.san, featured.opponent
                    ))
                    .color(c.text_primary)
                    .size(14.0)
                    .strong(),
                );
                ui.add_space(4.0);
                ui.label(
                    RichText::new(format!(
                        "{:.0}s left · -{:.0}% win",
                        featured.clock_seconds, featured.win_loss
                    ))
                    .monospace()
                    .color(c.accent)
                    .size(12.0)
                    .strong(),
                );
                ui.add_space(6.0);
                ui.label(
                    RichText::new(&featured.headline)
                        .color(c.text_secondary)
                        .size(12.0),
                );
                ui.add_space(10.0);
                let inspect_btn = egui::Button::new(
                    RichText::new("Inspect move ->")
                        .color(c.text_primary)
                        .size(12.0)
                        .strong(),
                )
                .fill(c.nested)
                .stroke(Stroke::NONE)
                .corner_radius(CornerRadius::same(6));
                if ui
                    .add(inspect_btn)
                    .on_hover_cursor(egui::CursorIcon::PointingHand)
                    .clicked()
                {
                    actions.inspect_move = Some((featured.game_id, featured.ply));
                }
            });
        });

        if worst.len() > 1 {
            ui.add_space(12.0);
            draw_hairline(ui, ui.available_width(), c);
            ui.add_space(6.0);

            let row_w = ui.available_width().max(200.0);
            for (idx, m) in worst
                .iter()
                .enumerate()
                .filter(|(i, _)| *i != sel_idx)
                .take(4)
            {
                let (rect, resp) = ui.allocate_exact_size(vec2(row_w, 28.0), Sense::click());
                let painter = ui.painter_at(rect);
                if resp.hovered() {
                    painter.rect_filled(rect, CornerRadius::same(6), c.nested);
                }
                let cy = rect.center().y;
                let right_txt = format!("({:.0}s left · -{:.0}%)", m.clock_seconds, m.win_loss);
                let right_w = painter
                    .layout_no_wrap(right_txt.clone(), FontId::monospace(11.0), c.text_secondary)
                    .size()
                    .x;
                let left_max = (row_w - right_w - 22.0).max(80.0);
                let left_raw = format!("{}. {} vs {}", m.move_number, m.san, m.opponent);
                let (left_disp, _) =
                    fit_text_ellipsis(ui, &left_raw, FontId::proportional(12.0), left_max);
                painter.text(
                    pos2(rect.left() + 6.0, cy),
                    Align2::LEFT_CENTER,
                    left_disp,
                    FontId::proportional(12.0),
                    c.text_secondary,
                );
                painter.text(
                    pos2(rect.right() - 6.0, cy),
                    Align2::RIGHT_CENTER,
                    right_txt,
                    FontId::monospace(11.0),
                    c.text_muted,
                );
                if resp
                    .on_hover_cursor(egui::CursorIcon::PointingHand)
                    .on_hover_text("Preview position")
                    .clicked()
                {
                    *selected_time_trouble_idx = idx;
                }
            }
        }
    });
}

fn render_blown_wins_card(
    ui: &mut Ui,
    data: &DiagnosticsData,
    c: DiagColors,
    min_h: f32,
    actions: &mut DiagnosticsActions,
) {
    bento_card(c).show(ui, |ui| {
        ui.set_min_width(ui.available_width());
        if min_h > 0.0 {
            ui.set_min_height(min_h);
        }

        card_title(ui, "Blown Winning Positions (>= 80%)", c);
        ui.add_space(12.0);

        if data.blown_wins.is_empty() {
            ui.label(
                RichText::new("No blown wins recorded for this filter.")
                    .color(c.text_muted)
                    .size(12.5),
            );
            return;
        }

        let items: Vec<_> = data.blown_wins.iter().take(5).collect();
        for (idx, bw) in items.iter().enumerate() {
            let row_w = ui.available_width().max(240.0);
            let spark_w = 84.0_f32;
            let actions_w = 122.0_f32;
            let mid_w = (row_w - spark_w - actions_w - 24.0).max(100.0);

            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 12.0;
                paint_blown_win_sparkline(ui, vec2(spark_w, 34.0), &bw.win_curve, c);

                ui.allocate_ui_with_layout(
                    vec2(mid_w, 0.0),
                    Layout::top_down(Align::Min),
                    |ui| {
                        let title_raw = format!("vs {} ({}, {})", bw.opponent, bw.color, bw.result);
                        let (title_disp, _) = fit_text_ellipsis(
                            ui,
                            &title_raw,
                            FontId::proportional(12.5),
                            mid_w,
                        );
                        ui.label(
                            RichText::new(title_disp)
                                .color(c.text_primary)
                                .size(12.5)
                                .strong(),
                        )
                        .on_hover_text(format!("{}\n{}", title_raw, bw.opening_name));

                        ui.horizontal(|ui| {
                            ui.spacing_mut().item_spacing.x = 4.0;
                            ui.label(
                                RichText::new(format!(
                                    "Peak {:.0}% -> {}",
                                    bw.peak_win_pct, bw.slip_san
                                ))
                                .monospace()
                                .color(c.text_secondary)
                                .size(11.5),
                            );
                            ui.label(
                                RichText::new(format!("(-{:.0}%)", bw.slip_win_loss))
                                    .monospace()
                                    .color(c.accent)
                                    .size(11.5),
                            );
                        });
                    },
                );

                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    ui.spacing_mut().item_spacing.x = 6.0;
                    let spar_btn = egui::Button::new(
                        RichText::new("Spar ->")
                            .color(c.text_primary)
                            .size(11.5)
                            .strong(),
                    )
                    .fill(c.nested)
                    .stroke(Stroke::NONE)
                    .corner_radius(CornerRadius::same(6));
                    if ui
                        .add(spar_btn)
                        .on_hover_cursor(egui::CursorIcon::PointingHand)
                        .clicked()
                    {
                        let col = if bw.color == "black" {
                            Color::Black
                        } else {
                            Color::White
                        };
                        actions.spar_blown_win = Some((
                            bw.fen_at_peak.clone(),
                            format!("vs {} ({:.0}% peak)", bw.opponent, bw.peak_win_pct),
                            col,
                        ));
                    }

                    let ins_btn = egui::Button::new(
                        RichText::new("Inspect")
                            .color(c.text_secondary)
                            .size(11.5)
                            .strong(),
                    )
                    .fill(c.nested)
                    .stroke(Stroke::NONE)
                    .corner_radius(CornerRadius::same(6));
                    if ui
                        .add(ins_btn)
                        .on_hover_cursor(egui::CursorIcon::PointingHand)
                        .clicked()
                    {
                        actions.inspect_move = Some((bw.game_id, bw.slip_ply));
                    }
                });
            });

            if idx + 1 < items.len() {
                ui.add_space(2.0);
                draw_hairline(ui, ui.available_width(), c);
                ui.add_space(2.0);
            }
        }
    });
}

fn render_clock_think_card(
    ui: &mut Ui,
    data: &DiagnosticsData,
    avail_w: f32,
    c: DiagColors,
) {
    bento_card(c).show(ui, |ui| {
        ui.set_min_width(ui.available_width());
        card_title(ui, "Blunder Rate by Clock & Think Time", c);
        ui.add_space(14.0);

        if avail_w < FULL_ROW_STACK_W {
            render_bucket_column(ui, "BY CLOCK", &data.time_trouble.clock_buckets, c);
            ui.add_space(14.0);
            render_bucket_column(ui, "BY THINK TIME", &data.time_trouble.think_buckets, c);
        } else {
            let inner_w = ui.available_width().max(300.0);
            let cols = row_col_widths(inner_w, &[1.0, 1.0], 28.0);
            ui.horizontal_top(|ui| {
                ui.spacing_mut().item_spacing.x = 28.0;
                ui.allocate_ui_with_layout(vec2(cols[0], 0.0), Layout::top_down(Align::Min), |ui| {
                    render_bucket_column(ui, "BY CLOCK", &data.time_trouble.clock_buckets, c);
                });
                ui.allocate_ui_with_layout(vec2(cols[1], 0.0), Layout::top_down(Align::Min), |ui| {
                    render_bucket_column(ui, "BY THINK TIME", &data.time_trouble.think_buckets, c);
                });
            });
        }
    });
}

fn render_tactical_themes_card(
    ui: &mut Ui,
    data: &DiagnosticsData,
    avail_w: f32,
    c: DiagColors,
    actions: &mut DiagnosticsActions,
) {
    bento_card(c).show(ui, |ui| {
        ui.set_min_width(ui.available_width());
        card_title(ui, "Recurring Tactical Themes", c);
        ui.add_space(12.0);

        if data.tactical_themes.is_empty() {
            ui.label(
                RichText::new("No tactical motif data yet.")
                    .color(c.text_muted)
                    .size(12.5),
            );
            return;
        }

        let themes: Vec<_> = data.tactical_themes.iter().take(8).collect();
        let draw_theme = |ui: &mut Ui,
                          theme: &crate::models::TacticalThemeRow,
                          actions: &mut DiagnosticsActions| {
            let dot_col = theme_dot_color(&theme.tag, c);
            ui.horizontal(|ui| {
                let (dr, _) = ui.allocate_exact_size(vec2(8.0, 14.0), Sense::hover());
                ui.painter().circle_filled(dr.center(), 3.2, dot_col);
                ui.label(
                    RichText::new(format_theme_label(&theme.tag))
                        .color(c.text_primary)
                        .size(13.0)
                        .strong(),
                );
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    ui.label(
                        RichText::new(format!(
                            "{}x · avg -{:.1}% win",
                            theme.count, theme.avg_win_loss
                        ))
                        .monospace()
                        .color(c.text_secondary)
                        .size(11.5),
                    );
                });
            });
            ui.add_space(6.0);
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing = vec2(6.0, 6.0);
                for ex in &theme.examples {
                    let lbl = format!(
                        "{}. {} vs {} (-{:.0}%)",
                        ex.move_number, ex.san, ex.opponent, ex.win_loss
                    );
                    let chip = egui::Button::new(
                        RichText::new(lbl)
                            .monospace()
                            .color(c.text_secondary)
                            .size(11.0),
                    )
                    .fill(c.nested)
                    .stroke(Stroke::NONE)
                    .corner_radius(CornerRadius::same(6));
                    if ui
                        .add(chip)
                        .on_hover_cursor(egui::CursorIcon::PointingHand)
                        .on_hover_text(&ex.headline)
                        .clicked()
                    {
                        actions.inspect_move = Some((ex.game_id, ex.ply));
                    }
                }
            });
        };

        if avail_w < FULL_ROW_STACK_W {
            for (i, theme) in themes.iter().enumerate() {
                draw_theme(ui, theme, actions);
                if i + 1 < themes.len() {
                    ui.add_space(12.0);
                }
            }
        } else {
            let inner_w = ui.available_width().max(300.0);
            let cols = row_col_widths(inner_w, &[1.0, 1.0], 24.0);
            for chunk in themes.chunks(2) {
                ui.horizontal_top(|ui| {
                    ui.spacing_mut().item_spacing.x = 24.0;
                    for (ci, theme) in chunk.iter().enumerate() {
                        ui.allocate_ui_with_layout(
                            vec2(cols[ci], 0.0),
                            Layout::top_down(Align::Min),
                            |ui| {
                                draw_theme(ui, theme, actions);
                            },
                        );
                    }
                });
                ui.add_space(14.0);
            }
        }
    });
}

pub fn render_diagnostics_view(
    ui: &mut Ui,
    st: &mut DiagnosticsViewState,
    batch: &BatchReviewStatus,
    engine_available: bool,
    pieces: &PieceTextures,
    board_theme: BoardTheme,
) -> DiagnosticsActions {
    let mut actions = DiagnosticsActions::default();
    let p = palette(ui.ctx());
    let c = DiagColors::from_palette(p);

    ui.label(
        display_text("Insights", 22.0)
            .color(c.text_primary)
            .strong(),
    );
    ui.label(
        RichText::new("Performance analytics & tactical overview")
            .color(c.text_muted)
            .size(12.0),
    );
    ui.add_space(10.0);

    // scope borderless tonal dropdowns to the insights filter toolbar
    ui.scope(|ui| {
        let vis = &mut ui.style_mut().visuals;
        vis.widgets.inactive.bg_fill = c.nested;
        vis.widgets.inactive.bg_stroke = Stroke::NONE;
        vis.widgets.hovered.bg_fill = c.nested_hover;
        vis.widgets.hovered.bg_stroke = Stroke::NONE;
        vis.widgets.active.bg_fill = c.nested_hover;
        vis.widgets.active.bg_stroke = Stroke::NONE;

        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing.x = 8.0;
            let prev_player = st.player_filter.clone();
            let prev_color = st.color_filter.clone();
            let prev_tc = st.time_class_filter.clone();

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
                        ui.label(RichText::new("No games imported yet.").color(c.text_muted));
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
                .width(88.0)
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
                .width(96.0)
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

            let refresh_btn = egui::Button::new(
                RichText::new("Refresh")
                    .color(c.text_secondary)
                    .size(12.0),
            )
            .fill(c.nested)
            .stroke(Stroke::NONE)
            .corner_radius(CornerRadius::same(8));
            let refresh_resp = ui
                .add(refresh_btn)
                .on_hover_cursor(egui::CursorIcon::PointingHand);
            if refresh_resp.clicked()
                || prev_player != st.player_filter
                || prev_color != st.color_filter
                || prev_tc != st.time_class_filter
            {
                actions.refresh = true;
                st.selected_time_trouble_idx = 0;
            }

            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                ui.spacing_mut().item_spacing.x = 8.0;
                if batch.running {
                    if ui.button("Stop Batch").clicked() {
                        actions.stop_batch = true;
                    }
                } else {
                    ui.add_enabled_ui(engine_available, |ui| {
                        if studio_action_button(ui, "diag_batch_review", "Batch Review", true, p)
                            .clicked()
                        {
                            actions.start_batch = Some((st.batch_mode, st.batch_limit));
                        }
                    });
                    egui::ComboBox::from_id_salt("diag_batch_lim")
                        .width(62.0)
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
                        .width(80.0)
                        .selected_text(st.batch_mode.label())
                        .show_ui(ui, |ui| {
                            for m in [ReviewMode::Ultra, ReviewMode::Fast, ReviewMode::Strong] {
                                ui.selectable_value(&mut st.batch_mode, m, m.label());
                            }
                        });
                    if batch.done > 0 {
                        let note = if batch.cancelled {
                            format!("Stopped {}/{}", batch.done, batch.total)
                        } else {
                            format!("{}/{} reviewed", batch.done, batch.total)
                        };
                        ui.label(
                            RichText::new(note)
                                .monospace()
                                .color(c.text_muted)
                                .size(11.5),
                        );
                    }
                }
            });
        });
    });

    if batch.running {
        ui.add_space(8.0);
        let frac = if batch.total > 0 {
            (batch.done as f32 + (batch.current_ply_pct as f32 / 100.0)) / batch.total as f32
        } else {
            0.0
        };
        let status = format!(
            "Reviewing {}/{} - {} (+{} drills)",
            batch.done,
            batch.total,
            batch.current_label.as_deref().unwrap_or("running"),
            batch.drills_created
        );
        ui.add(egui::ProgressBar::new(frac.clamp(0.0, 1.0)).text(status));
    }

    ui.add_space(14.0);

    let batch_mode = st.batch_mode;
    let batch_limit = st.batch_limit;
    let DiagnosticsViewState {
        data,
        openings_expanded,
        selected_time_trouble_idx,
        ..
    } = st;
    let Some(ref data) = data else {
        ui.label(RichText::new("Loading insights...").color(c.text_muted));
        return actions;
    };

    if data.overview.total_games == 0 {
        if studio_empty_state(
            ui,
            "diag_no_games",
            "No games imported yet",
            "Sync your account or import a PGN file to populate performance analytics and opening insights.",
            Some("Import Games"),
            p,
        ) {
            actions.open_import = true;
        }
        return actions;
    }

    if data.overview.reviewed_games == 0 && !batch.running {
        let cta = if engine_available {
            Some("Run Batch Review")
        } else {
            None
        };
        if studio_empty_state(
            ui,
            "diag_no_reviews",
            "Ready to analyze your games",
            "You have imported games waiting for engine review. Run Batch Review to unlock accuracy, opening bleed, and blunder patterns.",
            cta,
            p,
        ) {
            actions.start_batch = Some((batch_mode, batch_limit));
        }
        ui.add_space(12.0);
    }

    let gutter = 14.0_f32;
    egui::ScrollArea::vertical()
        .id_salt("diag_scroll")
        .auto_shrink([false, false])
        .show(ui, |ui| {
            let avail_w = ui.available_width().max(320.0);
            let stacked = avail_w < STACK_BREAKPOINT_W;

            // row 1: performance overview (~65%) | today's plan (~35%)
            if stacked {
                render_performance_card(ui, data, c, 0.0);
                ui.add_space(gutter);
                render_todays_plan_card(ui, data, c, 0.0, &mut actions);
            } else {
                let r1_w = row_col_widths(avail_w, &[0.65, 0.35], gutter);
                let r1_min_h = 164.0;
                ui.horizontal_top(|ui| {
                    ui.spacing_mut().item_spacing.x = gutter;
                    ui.allocate_ui_with_layout(
                        vec2(r1_w[0], 0.0),
                        Layout::top_down(Align::Min),
                        |ui| render_performance_card(ui, data, c, r1_min_h),
                    );
                    ui.allocate_ui_with_layout(
                        vec2(r1_w[1], 0.0),
                        Layout::top_down(Align::Min),
                        |ui| render_todays_plan_card(ui, data, c, r1_min_h, &mut actions),
                    );
                });
            }

            ui.add_space(gutter);

            // row 2: opening eval bleed (50%) | phase accuracy (50%)
            if stacked {
                render_openings_card(ui, data, openings_expanded, c, 0.0);
                ui.add_space(gutter);
                render_phase_accuracy_card(ui, data, c, 0.0);
            } else {
                let r2_w = row_col_widths(avail_w, &[1.0, 1.0], gutter);
                let r2_min_h = if data.opening_bleed.len() > COLLAPSED_OPENINGS_LIMIT {
                    286.0
                } else {
                    242.0
                };
                ui.horizontal_top(|ui| {
                    ui.spacing_mut().item_spacing.x = gutter;
                    ui.allocate_ui_with_layout(
                        vec2(r2_w[0], 0.0),
                        Layout::top_down(Align::Min),
                        |ui| render_openings_card(ui, data, openings_expanded, c, r2_min_h),
                    );
                    ui.allocate_ui_with_layout(
                        vec2(r2_w[1], 0.0),
                        Layout::top_down(Align::Min),
                        |ui| render_phase_accuracy_card(ui, data, c, r2_min_h),
                    );
                });
            }

            ui.add_space(gutter);

            // row 3: worst time-trouble moves (50%) | blown winning positions (50%)
            if stacked {
                render_time_trouble_card(
                    ui,
                    data,
                    selected_time_trouble_idx,
                    pieces,
                    board_theme,
                    c,
                    0.0,
                    &mut actions,
                );
                ui.add_space(gutter);
                render_blown_wins_card(ui, data, c, 0.0, &mut actions);
            } else {
                let r3_w = row_col_widths(avail_w, &[1.0, 1.0], gutter);
                let r3_min_h = if data.time_trouble.worst_moves.is_empty()
                    && data.blown_wins.is_empty()
                {
                    0.0
                } else {
                    306.0
                };
                ui.horizontal_top(|ui| {
                    ui.spacing_mut().item_spacing.x = gutter;
                    ui.allocate_ui_with_layout(
                        vec2(r3_w[0], 0.0),
                        Layout::top_down(Align::Min),
                        |ui| {
                            render_time_trouble_card(
                                ui,
                                data,
                                selected_time_trouble_idx,
                                pieces,
                                board_theme,
                                c,
                                r3_min_h,
                                &mut actions,
                            );
                        },
                    );
                    ui.allocate_ui_with_layout(
                        vec2(r3_w[1], 0.0),
                        Layout::top_down(Align::Min),
                        |ui| render_blown_wins_card(ui, data, c, r3_min_h, &mut actions),
                    );
                });
            }

            ui.add_space(gutter);

            // row 4: blunder rate by clock & think time (full width)
            render_clock_think_card(ui, data, avail_w, c);

            ui.add_space(gutter);

            // row 5: recurring tactical themes (full width, preserved existing analytics)
            render_tactical_themes_card(ui, data, avail_w, c, &mut actions);

            ui.add_space(20.0);
        });

    actions
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn row_col_widths_match_proportional_budget() {
        let widths = row_col_widths(1014.0, &[0.65, 0.35], 14.0);
        assert_eq!(widths.len(), 2);
        let sum: f32 = widths.iter().sum();
        assert!((sum - 1000.0).abs() < 0.01);
        assert!((widths[0] - 650.0).abs() < 0.01);
        assert!((widths[1] - 350.0).abs() < 0.01);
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

    #[test]
    fn opening_expand_and_time_trouble_selection_helpers() {
        assert_eq!(visible_opening_count(0, false), 0);
        assert_eq!(visible_opening_count(3, false), 3);
        assert_eq!(visible_opening_count(5, false), 5);
        assert_eq!(visible_opening_count(10, false), 5);
        assert_eq!(visible_opening_count(10, true), 10);

        assert_eq!(clamped_selection_index(2, 0), 0);
        assert_eq!(clamped_selection_index(1, 4), 1);
        assert_eq!(clamped_selection_index(9, 4), 3);
    }

    #[test]
    fn sparkline_segments_split_at_midline_and_guard_short_curves() {
        assert!(sparkline_curve_segments(&[]).is_empty());
        assert!(sparkline_curve_segments(&[60.0]).is_empty());

        let segs = sparkline_curve_segments(&[80.0, 20.0, 50.0]);
        assert_eq!(segs.len(), 3);
        assert!(segs[0].4);
        assert!((segs[0].3 - 50.0).abs() < 0.001);
        assert!(!segs[1].4);
        assert!((segs[1].1 - 50.0).abs() < 0.001);
        assert!((segs[1].0 - 0.25).abs() < 0.001);
        assert!(!segs[2].4);
        assert!((segs[2].3 - 50.0).abs() < 0.001);
    }
}
