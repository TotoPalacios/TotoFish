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
use crate::ui::theme::{
    badge_chip, display_text, grade_meta, palette, primary_button, section_kicker, Palette,
};

const CYAN: Color32 = Color32::from_rgb(0x2D, 0xD4, 0xBF);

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

fn bento_card_frame(p: Palette) -> egui::Frame {
    let fill = if p.is_light {
        p.bg_surface
    } else {
        Color32::from_rgb(0x11, 0x14, 0x1B)
    };
    egui::Frame::new()
        .fill(fill)
        .stroke(Stroke::NONE)
        .corner_radius(CornerRadius::same(14))
        .inner_margin(egui::Margin::same(16))
}

fn bento_subtile_frame(p: Palette) -> egui::Frame {
    let fill = if p.is_light {
        p.bg_elevated
    } else {
        Color32::from_rgb(0x17, 0x1B, 0x24)
    };
    egui::Frame::new()
        .fill(fill)
        .stroke(Stroke::NONE)
        .corner_radius(CornerRadius::same(10))
        .inner_margin(egui::Margin::symmetric(12, 10))
}

fn track_color(p: Palette) -> Color32 {
    if p.is_light {
        Color32::from_rgb(0xE2, 0xDD, 0xD4)
    } else {
        Color32::from_rgb(0x1D, 0x22, 0x2E)
    }
}

fn separator_color(p: Palette) -> Color32 {
    if p.is_light {
        Color32::from_rgba_unmultiplied(0x14, 0x17, 0x1F, 18)
    } else {
        Color32::from_rgba_unmultiplied(0xFF, 0xFF, 0xFF, 14)
    }
}

/// Computes responsive column widths for a single bento row given proportional weights.
fn row_col_widths(avail_w: f32, weights: &[f32], gap: f32) -> Vec<f32> {
    let n = weights.len();
    if n == 0 {
        return Vec::new();
    }
    let usable = (avail_w - gap * (n.saturating_sub(1) as f32)).max(120.0);
    let total_w: f32 = weights.iter().sum::<f32>().max(0.001);
    weights.iter().map(|w| usable * (w / total_w)).collect()
}

/// Paints a circular progress / donut ring with centered metric text.
fn paint_donut_ring(
    ui: &mut Ui,
    diameter: f32,
    fraction: f32,
    stroke_w: f32,
    ring_color: Color32,
    center_value: &str,
    center_sub: &str,
    p: Palette,
) {
    let (rect, _) = ui.allocate_exact_size(vec2(diameter, diameter), Sense::hover());
    let painter = ui.painter_at(rect);
    let center = rect.center();
    let radius = (diameter * 0.5) - stroke_w * 0.6;
    let track = track_color(p);

    painter.circle_stroke(center, radius, Stroke::new(stroke_w, track));

    let clamped = fraction.clamp(0.0, 1.0);
    if clamped > 0.005 {
        let segs = ((clamped * 64.0).ceil() as usize).max(6);
        let mut pts = Vec::with_capacity(segs + 1);
        for i in 0..=segs {
            let t = i as f32 / segs as f32;
            let angle = -FRAC_PI_2 + t * clamped * TAU;
            pts.push(pos2(
                center.x + radius * angle.cos(),
                center.y + radius * angle.sin(),
            ));
        }
        painter.add(Shape::line(pts, Stroke::new(stroke_w, ring_color)));
    }

    if center_sub.is_empty() {
        painter.text(
            center,
            Align2::CENTER_CENTER,
            center_value,
            FontId::monospace((diameter * 0.25).clamp(13.0, 20.0)),
            p.text_primary,
        );
    } else {
        painter.text(
            pos2(center.x, center.y - diameter * 0.09),
            Align2::CENTER_CENTER,
            center_value,
            FontId::monospace((diameter * 0.26).clamp(14.0, 22.0)),
            p.text_primary,
        );
        painter.text(
            pos2(center.x, center.y + diameter * 0.16),
            Align2::CENTER_CENTER,
            center_sub,
            FontId::proportional((diameter * 0.13).clamp(9.0, 11.0)),
            p.text_muted,
        );
    }
}

/// Paints a 3-axis spider/radar chart comparing Opening, Middlegame, and Endgame for White vs Black.
fn paint_phase_radar(
    ui: &mut Ui,
    size: f32,
    white_vals: [Option<f64>; 3],
    black_vals: [Option<f64>; 3],
    p: Palette,
) {
    let (rect, _) = ui.allocate_exact_size(vec2(size, size), Sense::hover());
    let painter = ui.painter_at(rect);
    let center = pos2(rect.center().x, rect.center().y + 6.0);
    let radius = (size * 0.34).max(24.0);
    let angles: [f32; 3] = [-FRAC_PI_2, -FRAC_PI_2 + TAU / 3.0, -FRAC_PI_2 + 2.0 * TAU / 3.0];
    let labels = ["OPN", "MID", "END"];

    let grid_col = separator_color(p);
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
            center.x + (radius + 13.0) * a.cos(),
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
        painter.add(Shape::convex_polygon(
            pts.clone(),
            Color32::from_rgba_unmultiplied(0x58, 0xA6, 0xFF, 52),
            Stroke::new(1.6, p.info_blue),
        ));
    }
    if let Some(pts) = poly_for(white_vals) {
        painter.add(Shape::convex_polygon(
            pts,
            Color32::from_rgba_unmultiplied(0x2D, 0xD4, 0xBF, 56),
            Stroke::new(1.8, CYAN),
        ));
    }
}

/// Paints a single rounded horizontal progress bar row with label and right-aligned value.
fn paint_bar_row(
    ui: &mut Ui,
    label: &str,
    pct: f64,
    max_pct: f64,
    bar_color: Color32,
    p: Palette,
) {
    ui.horizontal(|ui| {
        ui.allocate_ui_with_layout(
            vec2(52.0, 16.0),
            Layout::left_to_right(Align::Center),
            |ui| {
                ui.label(
                    RichText::new(label)
                        .monospace()
                        .color(p.text_secondary)
                        .size(11.0),
                );
            },
        );
        let pct_reserve = 44.0;
        let bar_w = (ui.available_width() - pct_reserve - 8.0).max(40.0);
        let (bar_r, _) = ui.allocate_exact_size(vec2(bar_w, 7.0), Sense::hover());
        let bp = ui.painter_at(bar_r);
        bp.rect_filled(bar_r, CornerRadius::same(4), track_color(p));
        let frac = if max_pct > 0.0 {
            (pct / max_pct).clamp(0.0, 1.0) as f32
        } else {
            0.0
        };
        if frac > 0.0 {
            let fill_w = (bar_r.width() * frac).max(5.0);
            bp.rect_filled(
                Rect::from_min_size(bar_r.min, vec2(fill_w, bar_r.height())),
                CornerRadius::same(4),
                bar_color,
            );
        }
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            ui.label(
                RichText::new(format!("{:.1}%", pct))
                    .monospace()
                    .color(p.text_primary)
                    .size(11.0),
            );
        });
    });
}

fn bucket_severity_color(rate: f64, p: Palette) -> Color32 {
    if rate >= 15.0 {
        p.accent
    } else if rate >= 8.0 {
        p.amber
    } else if rate >= 4.0 {
        p.info_blue
    } else {
        CYAN
    }
}

/// Paints a compact win-probability sparkline derived from a BlownWin record.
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
    painter.rect_filled(rect, CornerRadius::same(8), p.bg_chart);

    let inner = rect.shrink2(vec2(6.0, 6.0));
    if inner.width() <= 8.0 || inner.height() <= 8.0 {
        return;
    }

    // 50% equilibrium dashed reference line
    let mid_y = inner.bottom() - inner.height() * 0.5;
    let dash_col = separator_color(p);
    let mut x = inner.left();
    while x < inner.right() {
        let x2 = (x + 4.0).min(inner.right());
        painter.line_segment([pos2(x, mid_y), pos2(x2, mid_y)], Stroke::new(1.0, dash_col));
        x += 8.0;
    }

    let peak = (peak_win_pct as f32).clamp(50.0, 99.0);
    let post_slip = ((peak_win_pct - slip_win_loss) as f32).clamp(3.0, 95.0);
    let final_pct = if outcome == "draw" { 50.0_f32 } else { 4.0_f32 };
    let pts_pct: [(f32, f32); 5] = [
        (0.0, 52.0),
        (0.28, (52.0 + peak) * 0.5),
        (0.52, peak),
        (0.74, post_slip),
        (1.0, final_pct),
    ];

    let to_pos = |(tx, pct): (f32, f32)| -> Pos2 {
        pos2(
            inner.left() + tx * inner.width(),
            inner.bottom() - (pct / 100.0).clamp(0.0, 1.0) * inner.height(),
        )
    };
    let screen_pts: Vec<Pos2> = pts_pct.into_iter().map(to_pos).collect();

    // Climb segment (teal/cyan) -> peak
    painter.add(Shape::line(
        screen_pts[0..=2].to_vec(),
        Stroke::new(2.0, CYAN),
    ));
    // Collapse segment (coral/red) -> slip -> finish
    painter.add(Shape::line(
        screen_pts[2..].to_vec(),
        Stroke::new(2.2, p.accent),
    ));
    painter.circle_filled(screen_pts[2], 3.0, CYAN);
    painter.circle_filled(screen_pts[3], 3.0, p.accent);
}

/// Paints a compact static chessboard thumbnail for a FEN position.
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
        Color32::from_rgb(0xC8, 0xD0, 0xD8)
    } else {
        Color32::from_rgb(0x8E, 0x9B, 0xA8)
    };
    let dark = Color32::from_rgb(0x46, 0x56, 0x67);

    painter.rect_filled(rect, CornerRadius::same(6), dark);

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

fn theme_badge_colors(tag: &str, p: Palette) -> (Color32, Color32) {
    let lower = tag.to_ascii_lowercase();
    if lower.contains("mate") || lower.contains("king") || lower.contains("blunder") {
        (
            p.accent,
            Color32::from_rgba_unmultiplied(0xE2, 0x21, 0x1C, 34),
        )
    } else if lower.contains("material")
        || lower.contains("hang")
        || lower.contains("fork")
        || lower.contains("pin")
        || lower.contains("tactic")
    {
        (
            p.amber,
            Color32::from_rgba_unmultiplied(0xD2, 0x99, 0x22, 34),
        )
    } else {
        (CYAN, Color32::from_rgba_unmultiplied(0x2D, 0xD4, 0xBF, 32))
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

fn combined_avg_acpl(white_acpl: f64, black_acpl: f64) -> f64 {
    match (white_acpl > 0.0, black_acpl > 0.0) {
        (true, true) => ((white_acpl + black_acpl) * 0.5 * 10.0).round() / 10.0,
        (true, false) => white_acpl,
        (false, true) => black_acpl,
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

pub fn render_diagnostics_view(
    ui: &mut Ui,
    st: &mut DiagnosticsViewState,
    batch: &BatchReviewStatus,
    engine_available: bool,
    pieces: &PieceTextures,
) -> DiagnosticsActions {
    let mut actions = DiagnosticsActions::default();
    let p = palette(ui.ctx());

    // 1. Clean borderless filter & batch review strip
    bento_card_frame(p)
        .inner_margin(egui::Margin::symmetric(14, 10))
        .show(ui, |ui| {
            ui.horizontal_wrapped(|ui| {
                let prev_player = st.player_filter.clone();
                let prev_color = st.color_filter.clone();
                let prev_tc = st.time_class_filter.clone();

                ui.label(RichText::new("Player:").color(p.text_secondary).size(12.0));
                let p_label = if !st.player_filter.is_empty() {
                    st.player_filter.as_str()
                } else if let Some(first) = st.data.as_ref().and_then(|d| d.players.first()) {
                    first.name.as_str()
                } else {
                    "No games yet"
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

                ui.label(RichText::new("Color:").color(p.text_secondary).size(12.0));
                egui::ComboBox::from_id_salt("diag_color")
                    .selected_text(match st.color_filter.as_str() {
                        "white" => "White",
                        "black" => "Black",
                        _ => "All",
                    })
                    .show_ui(ui, |ui| {
                        ui.selectable_value(&mut st.color_filter, "all".to_string(), "All");
                        ui.selectable_value(&mut st.color_filter, "white".to_string(), "White");
                        ui.selectable_value(&mut st.color_filter, "black".to_string(), "Black");
                    });

                ui.label(RichText::new("Time:").color(p.text_secondary).size(12.0));
                egui::ComboBox::from_id_salt("diag_tc")
                    .selected_text(match st.time_class_filter.as_str() {
                        "bullet" => "Bullet",
                        "blitz" => "Blitz",
                        "rapid" => "Rapid",
                        "classical" => "Classical",
                        _ => "All",
                    })
                    .show_ui(ui, |ui| {
                        for (k, lbl) in [
                            ("all", "All"),
                            ("bullet", "Bullet"),
                            ("blitz", "Blitz"),
                            ("rapid", "Rapid"),
                            ("classical", "Classical"),
                        ] {
                            ui.selectable_value(&mut st.time_class_filter, k.to_string(), lbl);
                        }
                    });

                if ui.button("Refresh").clicked()
                    || prev_player != st.player_filter
                    || prev_color != st.color_filter
                    || prev_tc != st.time_class_filter
                {
                    actions.refresh = true;
                }

                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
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
                            .width(68.0)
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
                            .width(86.0)
                            .selected_text(st.batch_mode.label())
                            .show_ui(ui, |ui| {
                                for m in [ReviewMode::Ultra, ReviewMode::Fast, ReviewMode::Strong] {
                                    ui.selectable_value(&mut st.batch_mode, m, m.label());
                                }
                            });
                    }
                });
            });

            if batch.running || batch.done > 0 {
                ui.add_space(6.0);
                let frac = if batch.total > 0 {
                    (batch.done as f32 + (batch.current_ply_pct as f32 / 100.0))
                        / batch.total as f32
                } else {
                    0.0
                };
                let status = if batch.running {
                    format!(
                        "Batch {} {}/{}  |  {}  |  +{} drills",
                        batch.mode,
                        batch.done,
                        batch.total,
                        batch.current_label.as_deref().unwrap_or("running"),
                        batch.drills_created
                    )
                } else if batch.cancelled {
                    format!("Batch stopped at {}/{}", batch.done, batch.total)
                } else {
                    format!(
                        "Batch complete: {}/{} reviewed (+{} drills)",
                        batch.done, batch.total, batch.drills_created
                    )
                };
                ui.add(egui::ProgressBar::new(frac.clamp(0.0, 1.0)).text(status));
            }
        });

    ui.add_space(12.0);
    let Some(ref data) = st.data else {
        ui.label(RichText::new("Loading diagnostics...").color(p.text_muted));
        return actions;
    };

    let gutter = 12.0_f32;

    egui::ScrollArea::vertical()
        .id_salt("diag_scroll")
        .auto_shrink([false, false])
        .show(ui, |ui| {
            let avail_w = ui.available_width().max(720.0);

            // ================================================================
            // ROW 1: KPI Summary (3 Equal Cards)
            // ================================================================
            let r1_w = row_col_widths(avail_w, &[1.0, 1.0, 1.0], gutter);
            let r1_min_h = 152.0_f32;
            ui.horizontal_top(|ui| {
                ui.spacing_mut().item_spacing.x = gutter;

                // Card 1.1: Today's Plan
                ui.allocate_ui_with_layout(
                    vec2(r1_w[0], 0.0),
                    Layout::top_down(Align::Min),
                    |ui| {
                        bento_card_frame(p).show(ui, |ui| {
                            ui.set_min_width(ui.available_width());
                            ui.set_min_height(r1_min_h);
                            section_kicker(ui, p, "TODAY'S PLAN");
                            ui.add_space(10.0);

                            ui.horizontal(|ui| {
                                let streak_frac =
                                    (data.activity.streak.min(7) as f32 / 7.0).clamp(0.0, 1.0);
                                paint_donut_ring(
                                    ui,
                                    74.0,
                                    streak_frac,
                                    6.5,
                                    p.accent,
                                    &format!("{}", data.activity.streak),
                                    "Streak",
                                    p,
                                );
                                ui.add_space(12.0);
                                ui.columns(3, |cols| {
                                    cols[0].vertical(|ui| {
                                        let resp = ui
                                            .add(
                                                egui::Button::new(
                                                    display_text(
                                                        format!("{}", data.activity.due_drills),
                                                        22.0,
                                                    )
                                                    .color(p.text_primary)
                                                    .strong(),
                                                )
                                                .frame(false),
                                            )
                                            .on_hover_cursor(egui::CursorIcon::PointingHand)
                                            .on_hover_text("Open due drills");
                                        if resp.clicked() {
                                            actions.go_drills = true;
                                        }
                                        ui.label(
                                            RichText::new("Due Drills")
                                                .color(p.text_muted)
                                                .size(10.5),
                                        );
                                    });
                                    cols[1].vertical(|ui| {
                                        let resp = ui
                                            .add(
                                                egui::Button::new(
                                                    display_text(
                                                        format!(
                                                            "{}",
                                                            data.activity.due_repertoire_nodes
                                                        ),
                                                        22.0,
                                                    )
                                                    .color(p.text_primary)
                                                    .strong(),
                                                )
                                                .frame(false),
                                            )
                                            .on_hover_cursor(egui::CursorIcon::PointingHand)
                                            .on_hover_text("Open Repertoire");
                                        if resp.clicked() {
                                            actions.go_repertoire = true;
                                        }
                                        ui.label(
                                            RichText::new("Due Rep")
                                                .color(p.text_muted)
                                                .size(10.5),
                                        );
                                    });
                                    cols[2].vertical(|ui| {
                                        ui.label(
                                            display_text(
                                                format!("{}", data.overview.unreviewed_games),
                                                22.0,
                                            )
                                            .color(p.text_secondary)
                                            .strong(),
                                        );
                                        ui.label(
                                            RichText::new("Unreviewed")
                                                .color(p.text_muted)
                                                .size(10.5),
                                        );
                                    });
                                });
                            });

                            ui.add_space(12.0);
                            // Compact 7-day dot tracker
                            ui.horizontal(|ui| {
                                ui.spacing_mut().item_spacing.x = 8.0;
                                for d in &data.activity.days {
                                    ui.vertical_centered(|ui| {
                                        let (dot_r, _) =
                                            ui.allocate_exact_size(vec2(18.0, 12.0), Sense::hover());
                                        let col = if d.active {
                                            p.accent
                                        } else {
                                            track_color(p)
                                        };
                                        ui.painter().circle_filled(dot_r.center(), 4.5, col);
                                        ui.label(
                                            RichText::new(&d.label)
                                                .color(if d.active {
                                                    p.text_primary
                                                } else {
                                                    p.text_muted
                                                })
                                                .size(9.5),
                                        );
                                    });
                                }
                            });
                        });
                    },
                );

                // Card 1.2: Games Reviewed
                ui.allocate_ui_with_layout(
                    vec2(r1_w[1], 0.0),
                    Layout::top_down(Align::Min),
                    |ui| {
                        bento_card_frame(p).show(ui, |ui| {
                            ui.set_min_width(ui.available_width());
                            ui.set_min_height(r1_min_h);
                            section_kicker(ui, p, "GAMES REVIEWED");
                            ui.add_space(10.0);

                            let rev_frac = if data.overview.total_games > 0 {
                                data.overview.reviewed_games as f32
                                    / data.overview.total_games as f32
                            } else {
                                0.0
                            };
                            ui.horizontal(|ui| {
                                paint_donut_ring(
                                    ui,
                                    66.0,
                                    rev_frac,
                                    6.0,
                                    CYAN,
                                    &format!("{:.0}%", (rev_frac * 100.0).round()),
                                    "",
                                    p,
                                );
                                ui.add_space(12.0);
                                ui.vertical(|ui| {
                                    ui.label(
                                        display_text(
                                            format!(
                                                "{} / {}",
                                                data.overview.reviewed_games,
                                                data.overview.total_games
                                            ),
                                            24.0,
                                        )
                                        .color(p.text_primary)
                                        .strong(),
                                    );
                                    ui.add_space(4.0);
                                    badge_chip(
                                        ui,
                                        &format!(
                                            "{}W - {}D - {}L",
                                            data.overview.wins,
                                            data.overview.draws,
                                            data.overview.losses
                                        ),
                                        p.text_secondary,
                                        track_color(p),
                                    );
                                });
                            });

                            ui.add_space(12.0);
                            let wr = win_rate_pct(
                                data.overview.wins,
                                data.overview.draws,
                                data.overview.losses,
                            );
                            let avg_acpl = combined_avg_acpl(
                                data.overview.white_acpl,
                                data.overview.black_acpl,
                            );
                            ui.columns(2, |cols| {
                                bento_subtile_frame(p).show(&mut cols[0], |ui| {
                                    ui.set_min_width(ui.available_width());
                                    ui.label(
                                        RichText::new("WIN RATE").color(p.text_muted).size(9.5).strong(),
                                    );
                                    ui.label(
                                        RichText::new(format!("{:.0}%", wr))
                                            .monospace()
                                            .color(if wr >= 50.0 { CYAN } else { p.text_primary })
                                            .size(16.0)
                                            .strong(),
                                    );
                                });
                                bento_subtile_frame(p).show(&mut cols[1], |ui| {
                                    ui.set_min_width(ui.available_width());
                                    ui.label(
                                        RichText::new("AVG ACPL").color(p.text_muted).size(9.5).strong(),
                                    );
                                    ui.label(
                                        RichText::new(format!("{:.1}", avg_acpl))
                                            .monospace()
                                            .color(p.text_primary)
                                            .size(16.0)
                                            .strong(),
                                    );
                                });
                            });
                        });
                    },
                );

                // Card 1.3: Accuracy Overview
                ui.allocate_ui_with_layout(
                    vec2(r1_w[2], 0.0),
                    Layout::top_down(Align::Min),
                    |ui| {
                        bento_card_frame(p).show(ui, |ui| {
                            ui.set_min_width(ui.available_width());
                            ui.set_min_height(r1_min_h);
                            section_kicker(ui, p, "ACCURACY OVERVIEW");
                            ui.add_space(14.0);

                            ui.columns(3, |cols| {
                                // White accuracy
                                cols[0].vertical(|ui| {
                                    ui.label(
                                        RichText::new("WHITE")
                                            .color(p.text_muted)
                                            .size(10.0)
                                            .strong(),
                                    );
                                    ui.add_space(4.0);
                                    ui.label(
                                        display_text(
                                            format!("{:.1}%", data.overview.white_accuracy),
                                            22.0,
                                        )
                                        .color(p.text_primary)
                                        .strong(),
                                    );
                                    ui.label(
                                        RichText::new("ACC").color(CYAN).size(10.0).strong(),
                                    );
                                    ui.add_space(8.0);
                                    let w = ui.available_width().max(40.0);
                                    let (br, _) =
                                        ui.allocate_exact_size(vec2(w, 5.0), Sense::hover());
                                    let bp = ui.painter_at(br);
                                    bp.rect_filled(br, CornerRadius::same(3), track_color(p));
                                    let f = (data.overview.white_accuracy as f32 / 100.0)
                                        .clamp(0.0, 1.0);
                                    if f > 0.0 {
                                        bp.rect_filled(
                                            Rect::from_min_size(
                                                br.min,
                                                vec2((br.width() * f).max(4.0), br.height()),
                                            ),
                                            CornerRadius::same(3),
                                            CYAN,
                                        );
                                    }
                                });

                                // Center elevated sub-tile: Blunders / Game avg
                                bento_subtile_frame(p).show(&mut cols[1], |ui| {
                                    ui.set_min_width(ui.available_width());
                                    ui.vertical_centered(|ui| {
                                        ui.add_space(4.0);
                                        ui.label(
                                            display_text(
                                                format!("{:.2}", data.overview.avg_blunders_per_game),
                                                24.0,
                                            )
                                            .color(if data.overview.avg_blunders_per_game >= 1.5 {
                                                p.accent
                                            } else {
                                                p.text_primary
                                            })
                                            .strong(),
                                        );
                                        ui.add_space(2.0);
                                        ui.label(
                                            RichText::new("Blunders / Game")
                                                .color(p.text_secondary)
                                                .size(10.0),
                                        );
                                        ui.label(
                                            RichText::new("avg").color(p.text_muted).size(9.5),
                                        );
                                    });
                                });

                                // Black accuracy
                                cols[2].vertical(|ui| {
                                    ui.label(
                                        RichText::new("BLACK")
                                            .color(p.text_muted)
                                            .size(10.0)
                                            .strong(),
                                    );
                                    ui.add_space(4.0);
                                    ui.label(
                                        display_text(
                                            format!("{:.1}%", data.overview.black_accuracy),
                                            22.0,
                                        )
                                        .color(p.text_primary)
                                        .strong(),
                                    );
                                    ui.label(
                                        RichText::new("ACC")
                                            .color(p.info_blue)
                                            .size(10.0)
                                            .strong(),
                                    );
                                    ui.add_space(8.0);
                                    let w = ui.available_width().max(40.0);
                                    let (br, _) =
                                        ui.allocate_exact_size(vec2(w, 5.0), Sense::hover());
                                    let bp = ui.painter_at(br);
                                    bp.rect_filled(br, CornerRadius::same(3), track_color(p));
                                    let f = (data.overview.black_accuracy as f32 / 100.0)
                                        .clamp(0.0, 1.0);
                                    if f > 0.0 {
                                        bp.rect_filled(
                                            Rect::from_min_size(
                                                br.min,
                                                vec2((br.width() * f).max(4.0), br.height()),
                                            ),
                                            CornerRadius::same(3),
                                            p.info_blue,
                                        );
                                    }
                                });
                            });
                        });
                    },
                );
            });

            ui.add_space(gutter);

            // ================================================================
            // ROW 2: Deep Analytics (Narrow | Wide | Medium)
            // ================================================================
            let r2_w = row_col_widths(avail_w, &[0.95, 1.35, 1.0], gutter);
            let r2_min_h = 248.0_f32;
            ui.horizontal_top(|ui| {
                ui.spacing_mut().item_spacing.x = gutter;

                // Card 2.1: Phase Accuracy (Radar + Dual Comparison Bars)
                ui.allocate_ui_with_layout(
                    vec2(r2_w[0], 0.0),
                    Layout::top_down(Align::Min),
                    |ui| {
                        bento_card_frame(p).show(ui, |ui| {
                            ui.set_min_width(ui.available_width());
                            ui.set_min_height(r2_min_h);
                            ui.horizontal(|ui| {
                                section_kicker(ui, p, "PHASE ACCURACY");
                                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                    ui.label(RichText::new("Black").color(p.info_blue).size(10.0));
                                    ui.label(RichText::new("White").color(CYAN).size(10.0));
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
                                let radar_sz = (ui.available_width() * 0.42).clamp(108.0, 142.0);
                                paint_phase_radar(ui, radar_sz, w_arr, b_arr, p);
                                ui.add_space(8.0);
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
                                                    .size(11.5)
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
                                                        .color(p.info_blue)
                                                        .size(10.5),
                                                    );
                                                    ui.label(
                                                        RichText::new("/")
                                                            .color(p.text_muted)
                                                            .size(10.0),
                                                    );
                                                    ui.label(
                                                        RichText::new(
                                                            wv.map(|v| format!("{:.1}%", v))
                                                                .unwrap_or_else(|| "-".into()),
                                                        )
                                                        .monospace()
                                                        .color(CYAN)
                                                        .size(10.5),
                                                    );
                                                },
                                            );
                                        });
                                        // Thin dual-color comparison bars
                                        let bw = ui.available_width().max(48.0);
                                        for (val_opt, col) in [(wv, CYAN), (bv, p.info_blue)] {
                                            let (br, _) = ui.allocate_exact_size(
                                                vec2(bw, 4.0),
                                                Sense::hover(),
                                            );
                                            let bp = ui.painter_at(br);
                                            bp.rect_filled(
                                                br,
                                                CornerRadius::same(2),
                                                track_color(p),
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
                                        ui.add_space(8.0);
                                    }
                                });
                            });
                        });
                    },
                );

                // Card 2.2: Opening Eval Bleed (Wide Table)
                ui.allocate_ui_with_layout(
                    vec2(r2_w[1], 0.0),
                    Layout::top_down(Align::Min),
                    |ui| {
                        bento_card_frame(p).show(ui, |ui| {
                            ui.set_min_width(ui.available_width());
                            ui.set_min_height(r2_min_h);
                            section_kicker(ui, p, "OPENING EVAL BLEED");
                            ui.add_space(8.0);

                            if data.opening_bleed.is_empty() {
                                ui.label(
                                    RichText::new("No reviewed openings yet.")
                                        .color(p.text_muted)
                                        .size(12.0),
                                );
                            } else {
                                egui::ScrollArea::vertical()
                                    .id_salt("diag_bleed_scroll")
                                    .max_height(r2_min_h - 32.0)
                                    .auto_shrink([false, false])
                                    .show(ui, |ui| {
                                        let table_w = ui.available_width();
                                        let desc_w = (table_w - 280.0).max(90.0);
                                        let sep = separator_color(p);

                                        // Header row
                                        ui.horizontal(|ui| {
                                            for (lbl, w) in [
                                                ("Color", 52.0),
                                                ("ECO", 38.0),
                                                ("Description", desc_w),
                                                ("W/D/L", 54.0),
                                                ("Exit Eval", 62.0),
                                                ("Blunder %", 62.0),
                                            ] {
                                                ui.allocate_ui_with_layout(
                                                    vec2(w, 16.0),
                                                    Layout::left_to_right(Align::Center),
                                                    |ui| {
                                                        ui.label(
                                                            RichText::new(lbl)
                                                                .color(p.text_muted)
                                                                .size(10.5)
                                                                .strong(),
                                                        );
                                                    },
                                                );
                                            }
                                        });
                                        let hr = ui.allocate_exact_size(
                                            vec2(table_w, 1.0),
                                            Sense::hover(),
                                        );
                                        ui.painter().rect_filled(hr.0, CornerRadius::ZERO, sep);

                                        for row in data.opening_bleed.iter().take(12) {
                                            ui.add_space(4.0);
                                            ui.horizontal(|ui| {
                                                ui.allocate_ui_with_layout(
                                                    vec2(52.0, 20.0),
                                                    Layout::left_to_right(Align::Center),
                                                    |ui| {
                                                        let is_w = row.color == "white";
                                                        let (fg, bg) = if is_w {
                                                            (
                                                                p.text_primary,
                                                                Color32::from_rgba_unmultiplied(
                                                                    0xFF, 0xFF, 0xFF, 22,
                                                                ),
                                                            )
                                                        } else {
                                                            (
                                                                p.text_secondary,
                                                                Color32::from_rgba_unmultiplied(
                                                                    0x00, 0x00, 0x00, 75,
                                                                ),
                                                            )
                                                        };
                                                        badge_chip(ui, &row.color, fg, bg);
                                                    },
                                                );
                                                ui.allocate_ui_with_layout(
                                                    vec2(38.0, 20.0),
                                                    Layout::left_to_right(Align::Center),
                                                    |ui| {
                                                        ui.label(
                                                            RichText::new(&row.eco)
                                                                .monospace()
                                                                .color(p.text_secondary)
                                                                .size(11.0),
                                                        );
                                                    },
                                                );
                                                ui.allocate_ui_with_layout(
                                                    vec2(desc_w, 20.0),
                                                    Layout::left_to_right(Align::Center),
                                                    |ui| {
                                                        ui.add(
                                                            egui::Label::new(
                                                                RichText::new(&row.opening_name)
                                                                    .color(p.text_primary)
                                                                    .size(11.5),
                                                            )
                                                            .truncate(),
                                                        );
                                                    },
                                                );
                                                ui.allocate_ui_with_layout(
                                                    vec2(54.0, 20.0),
                                                    Layout::left_to_right(Align::Center),
                                                    |ui| {
                                                        ui.label(
                                                            RichText::new(format!(
                                                                "{}/{}/{}",
                                                                row.wins, row.draws, row.losses
                                                            ))
                                                            .monospace()
                                                            .color(p.text_secondary)
                                                            .size(11.0),
                                                        );
                                                    },
                                                );
                                                let ev_pawns = row.avg_eval_cp_at_exit / 100.0;
                                                let ev_col = if ev_pawns < -0.5 {
                                                    p.accent
                                                } else if ev_pawns >= 0.0 {
                                                    p.green
                                                } else {
                                                    p.text_secondary
                                                };
                                                ui.allocate_ui_with_layout(
                                                    vec2(62.0, 20.0),
                                                    Layout::left_to_right(Align::Center),
                                                    |ui| {
                                                        ui.label(
                                                            RichText::new(format!(
                                                                "{:+.2}",
                                                                ev_pawns
                                                            ))
                                                            .monospace()
                                                            .color(ev_col)
                                                            .size(11.5)
                                                            .strong(),
                                                        );
                                                    },
                                                );
                                                ui.allocate_ui_with_layout(
                                                    vec2(62.0, 20.0),
                                                    Layout::left_to_right(Align::Center),
                                                    |ui| {
                                                        ui.label(
                                                            RichText::new(format!(
                                                                "{:.1}%",
                                                                row.blunder_rate_pct
                                                            ))
                                                            .monospace()
                                                            .color(if row.blunder_rate_pct >= 12.0 {
                                                                p.amber
                                                            } else {
                                                                p.text_secondary
                                                            })
                                                            .size(11.0),
                                                        );
                                                    },
                                                );
                                            });
                                            ui.add_space(3.0);
                                            let sr = ui.allocate_exact_size(
                                                vec2(table_w, 1.0),
                                                Sense::hover(),
                                            );
                                            ui.painter().rect_filled(sr.0, CornerRadius::ZERO, sep);
                                        }
                                    });
                            }
                        });
                    },
                );

                // Card 2.3: Blunder Rate by Clock & Think Time (Stacked)
                ui.allocate_ui_with_layout(
                    vec2(r2_w[2], 0.0),
                    Layout::top_down(Align::Min),
                    |ui| {
                        bento_card_frame(p).show(ui, |ui| {
                            ui.set_min_width(ui.available_width());
                            ui.set_min_height(r2_min_h);
                            section_kicker(ui, p, "BLUNDER RATE BY CLOCK & THINK TIME");
                            ui.add_space(10.0);

                            render_bucket_section(
                                ui,
                                "BY CLOCK",
                                &data.time_trouble.clock_buckets,
                                p,
                            );
                            ui.add_space(10.0);
                            render_bucket_section(
                                ui,
                                "BY THINK TIME",
                                &data.time_trouble.think_buckets,
                                p,
                            );
                        });
                    },
                );
            });

            ui.add_space(gutter);

            // ================================================================
            // ROW 3: Actionable Review & Patterns (3 Equal Cards)
            // ================================================================
            let r3_w = row_col_widths(avail_w, &[1.0, 1.0, 1.0], gutter);
            let r3_min_h = 224.0_f32;
            ui.horizontal_top(|ui| {
                ui.spacing_mut().item_spacing.x = gutter;

                // Card 3.1: Worst Time-Trouble Moves (< 60s)
                ui.allocate_ui_with_layout(
                    vec2(r3_w[0], 0.0),
                    Layout::top_down(Align::Min),
                    |ui| {
                        bento_card_frame(p).show(ui, |ui| {
                            ui.set_min_width(ui.available_width());
                            ui.set_min_height(r3_min_h);
                            section_kicker(ui, p, "WORST TIME-TROUBLE MOVES (< 60S)");
                            ui.add_space(10.0);

                            if data.time_trouble.worst_moves.is_empty() {
                                ui.label(
                                    RichText::new("No time-trouble blunders recorded for this filter.")
                                        .color(p.text_muted)
                                        .size(12.0),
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
                                        96.0,
                                        &first.fen_before,
                                        orient,
                                        pieces,
                                        p,
                                    );
                                    ui.add_space(10.0);
                                    ui.vertical(|ui| {
                                        let meta = grade_meta(&first.classification);
                                        let title = format!(
                                            "{}. {} vs {}",
                                            first.move_number, first.san, first.opponent
                                        );
                                        if ui
                                            .add(
                                                egui::Button::new(
                                                    RichText::new(title)
                                                        .color(p.text_primary)
                                                        .size(13.0)
                                                        .strong(),
                                                )
                                                .frame(false),
                                            )
                                            .on_hover_cursor(egui::CursorIcon::PointingHand)
                                            .clicked()
                                        {
                                            actions.inspect_move = Some((first.game_id, first.ply));
                                        }
                                        ui.label(
                                            RichText::new(format!(
                                                "{:.0}s left, -{:.0}% win",
                                                first.clock_seconds, first.win_loss
                                            ))
                                            .monospace()
                                            .color(meta.color)
                                            .size(11.0),
                                        );
                                        ui.add_space(4.0);
                                        ui.label(
                                            RichText::new(&first.headline)
                                                .color(p.text_secondary)
                                                .size(11.5),
                                        );
                                        ui.add_space(6.0);
                                        badge_chip(
                                            ui,
                                            "Danger",
                                            p.accent,
                                            Color32::from_rgba_unmultiplied(0xE2, 0x21, 0x1C, 36),
                                        );
                                    });
                                });

                                if data.time_trouble.worst_moves.len() > 1 {
                                    ui.add_space(10.0);
                                    for m in data.time_trouble.worst_moves.iter().skip(1).take(3) {
                                        let meta = grade_meta(&m.classification);
                                        let lbl = format!(
                                            "{}. {} vs {} ({:.0}s, -{:.0}%)",
                                            m.move_number,
                                            m.san,
                                            m.opponent,
                                            m.clock_seconds,
                                            m.win_loss
                                        );
                                        if ui
                                            .add(
                                                egui::Button::new(
                                                    RichText::new(lbl)
                                                        .color(meta.color)
                                                        .size(11.0),
                                                )
                                                .frame(false),
                                            )
                                            .on_hover_cursor(egui::CursorIcon::PointingHand)
                                            .clicked()
                                        {
                                            actions.inspect_move = Some((m.game_id, m.ply));
                                        }
                                    }
                                }
                            }
                        });
                    },
                );

                // Card 3.2: Blown Winning Positions (>= 80% Win Chance)
                ui.allocate_ui_with_layout(
                    vec2(r3_w[1], 0.0),
                    Layout::top_down(Align::Min),
                    |ui| {
                        bento_card_frame(p).show(ui, |ui| {
                            ui.set_min_width(ui.available_width());
                            ui.set_min_height(r3_min_h);
                            section_kicker(ui, p, "BLOWN WINNING POSITIONS (>= 80%)");
                            ui.add_space(10.0);

                            if data.blown_wins.is_empty() {
                                ui.label(
                                    RichText::new("No blown wins recorded for this filter.")
                                        .color(p.text_muted)
                                        .size(12.0),
                                );
                            } else {
                                egui::ScrollArea::vertical()
                                    .id_salt("diag_blown_scroll")
                                    .max_height(r3_min_h - 32.0)
                                    .auto_shrink([false, false])
                                    .show(ui, |ui| {
                                        for bw in data.blown_wins.iter().take(5) {
                                            bento_subtile_frame(p).show(ui, |ui| {
                                                ui.set_min_width(ui.available_width());
                                                ui.horizontal(|ui| {
                                                    let left_w =
                                                        (ui.available_width() - 96.0).max(120.0);
                                                    ui.allocate_ui_with_layout(
                                                        vec2(left_w, 0.0),
                                                        Layout::top_down(Align::Min),
                                                        |ui| {
                                                            ui.label(
                                                                RichText::new(format!(
                                                                    "vs {} ({}, {})",
                                                                    bw.opponent,
                                                                    bw.color,
                                                                    bw.result
                                                                ))
                                                                .color(p.text_primary)
                                                                .size(12.0)
                                                                .strong(),
                                                            );
                                                            ui.label(
                                                                RichText::new(format!(
                                                                    "Peak {:.0}% -> Slip {} (-{:.0}%)",
                                                                    bw.peak_win_pct,
                                                                    bw.slip_san,
                                                                    bw.slip_win_loss
                                                                ))
                                                                .monospace()
                                                                .color(p.text_secondary)
                                                                .size(10.5),
                                                            );
                                                            ui.add_space(4.0);
                                                            ui.horizontal(|ui| {
                                                                if ui.small_button("Inspect").clicked() {
                                                                    actions.inspect_move = Some((
                                                                        bw.game_id,
                                                                        bw.slip_ply,
                                                                    ));
                                                                }
                                                                if ui.small_button("Spar").clicked() {
                                                                    let col = if bw.color == "black"
                                                                    {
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
                                                                vec2(86.0, 48.0),
                                                                bw.peak_win_pct,
                                                                bw.slip_win_loss,
                                                                &bw.outcome,
                                                                p,
                                                            );
                                                        },
                                                    );
                                                });
                                            });
                                            ui.add_space(6.0);
                                        }
                                    });
                            }
                        });
                    },
                );

                // Card 3.3: Recurring Tactical Themes
                ui.allocate_ui_with_layout(
                    vec2(r3_w[2], 0.0),
                    Layout::top_down(Align::Min),
                    |ui| {
                        bento_card_frame(p).show(ui, |ui| {
                            ui.set_min_width(ui.available_width());
                            ui.set_min_height(r3_min_h);
                            section_kicker(ui, p, "RECURRING TACTICAL THEMES");
                            ui.add_space(10.0);

                            if data.tactical_themes.is_empty() {
                                ui.label(
                                    RichText::new("No tactical motif data yet.")
                                        .color(p.text_muted)
                                        .size(12.0),
                                );
                            } else {
                                egui::ScrollArea::vertical()
                                    .id_salt("diag_themes_scroll")
                                    .max_height(r3_min_h - 32.0)
                                    .auto_shrink([false, false])
                                    .show(ui, |ui| {
                                        for theme in data.tactical_themes.iter().take(6) {
                                            let (fg, bg) = theme_badge_colors(&theme.tag, p);
                                            ui.horizontal_wrapped(|ui| {
                                                badge_chip(
                                                    ui,
                                                    &format_theme_label(&theme.tag),
                                                    fg,
                                                    bg,
                                                );
                                                ui.label(
                                                    RichText::new(format!(
                                                        "{}x, avg -{:.1}% win",
                                                        theme.count, theme.avg_win_loss
                                                    ))
                                                    .monospace()
                                                    .color(p.text_secondary)
                                                    .size(10.5),
                                                );
                                            });
                                            ui.add_space(4.0);
                                            ui.horizontal_wrapped(|ui| {
                                                ui.spacing_mut().item_spacing = vec2(5.0, 4.0);
                                                for ex in &theme.examples {
                                                    let lbl = format!(
                                                        "{}. {} vs {} (-{:.0}%)",
                                                        ex.move_number,
                                                        ex.san,
                                                        ex.opponent,
                                                        ex.win_loss
                                                    );
                                                    let chip = egui::Button::new(
                                                        RichText::new(lbl)
                                                            .color(p.text_secondary)
                                                            .size(10.5),
                                                    )
                                                    .fill(track_color(p))
                                                    .stroke(Stroke::NONE)
                                                    .corner_radius(CornerRadius::same(6));
                                                    if ui
                                                        .add(chip)
                                                        .on_hover_cursor(
                                                            egui::CursorIcon::PointingHand,
                                                        )
                                                        .clicked()
                                                    {
                                                        actions.inspect_move =
                                                            Some((ex.game_id, ex.ply));
                                                    }
                                                }
                                            });
                                            ui.add_space(8.0);
                                        }
                                    });
                            }
                        });
                    },
                );
            });
        });

    actions
}

fn render_bucket_section(ui: &mut Ui, subtitle: &str, buckets: &[ClockBucketRow], p: Palette) {
    ui.label(
        RichText::new(subtitle)
            .color(p.text_muted)
            .size(9.5)
            .strong(),
    );
    ui.add_space(4.0);
    let max_rate = buckets
        .iter()
        .map(|b| b.blunder_rate_pct)
        .fold(10.0_f64, f64::max);
    for b in buckets {
        let col = bucket_severity_color(b.blunder_rate_pct, p);
        paint_bar_row(ui, &b.label, b.blunder_rate_pct, max_rate, col, p);
        ui.add_space(2.0);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn row_col_widths_match_proportional_budget() {
        let widths = row_col_widths(1024.0, &[0.95, 1.35, 1.0], 12.0);
        assert_eq!(widths.len(), 3);
        let sum: f32 = widths.iter().sum();
        assert!((sum - 1000.0).abs() < 0.01);
        assert!(widths[1] > widths[2] && widths[2] > widths[0]);
    }

    #[test]
    fn derived_metrics_handle_zero_and_single_side_cleanly() {
        assert_eq!(win_rate_pct(0, 0, 0), 0.0);
        assert_eq!(win_rate_pct(3, 0, 2), 60.0);
        assert_eq!(combined_avg_acpl(50.0, 58.8), 54.4);
        assert_eq!(combined_avg_acpl(42.0, 0.0), 42.0);
        assert_eq!(combined_avg_acpl(0.0, 0.0), 0.0);
    }
}
