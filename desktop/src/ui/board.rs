use std::collections::BTreeMap;
use std::time::{Duration, Instant};

use egui::{
    Align2, Color32, CornerRadius, FontId, Id, Pos2, Rect, Sense, Shape, Stroke, StrokeKind, Ui,
    Vec2,
};
use shakmaty::{Color, File, Position, Rank, Role, Square};

use crate::analysis::scoring::eval_to_win_pct;
use crate::chess_util::{
    format_clock, format_eval, is_promotion_move, legal_dests, material_diff, parse_fen, split_uci,
};
use crate::config::BoardTheme;
use crate::ui::pieces::PieceTextures;
use crate::ui::theme::{
    board_colors, grade_meta, ACCENT_RED, BORDER, GREEN, INFO_BLUE, TEXT_PRIMARY,
};

const WHEEL_STEP_THRESHOLD: f32 = 24.0;
const WHEEL_COOLDOWN_MS: u64 = 35;

/// Normalizes notched mouse wheels and high-resolution trackpad deltas into at most one move step.
/// Positive `delta_y` (scroll up) returns `-1` (previous move); negative returns `+1` (next move).
pub fn consume_wheel_delta(accum: &mut f32, delta_y: f32) -> i32 {
    if delta_y == 0.0 || !delta_y.is_finite() {
        return 0;
    }
    if *accum != 0.0 && accum.signum() != delta_y.signum() {
        *accum = 0.0;
    }
    *accum += delta_y;
    if *accum >= WHEEL_STEP_THRESHOLD {
        *accum = 0.0;
        -1
    } else if *accum <= -WHEEL_STEP_THRESHOLD {
        *accum = 0.0;
        1
    } else {
        0
    }
}

#[derive(Debug, Clone)]
pub struct PlayerStrip<'a> {
    pub name: &'a str,
    pub elo: Option<i32>,
    pub clock: Option<f64>,
    pub accuracy: Option<f64>,
    pub color: Color,
}

#[derive(Debug, Clone)]
pub struct BoardArrow {
    pub from: Square,
    pub to: Square,
    pub color: Color32,
}

impl BoardArrow {
    pub fn from_uci(uci: &str, color: Color32) -> Option<Self> {
        let (from, to) = split_uci(uci)?;
        Some(Self { from, to, color })
    }
}

#[derive(Debug, Clone)]
pub struct PendingMove {
    pub from: Square,
    pub to: Square,
    pub promotion: Option<Role>,
}

#[derive(Debug, Default)]
pub struct BoardInteraction {
    pub selected: Option<Square>,
    pub dragging_from: Option<Square>,
    pub drag_pos: Option<Pos2>,
    pub right_drag_start: Option<Square>,
    pub user_highlights: Vec<Square>,
    pub user_arrows: Vec<(Square, Square)>,
    pub pending_promo: Option<(Square, Square)>,
    pub last_fen: String,
    pub wheel_accum: f32,
    pub wheel_last_step: Option<Instant>,
}

impl BoardInteraction {
    pub fn clear_annotations(&mut self) {
        self.selected = None;
        self.dragging_from = None;
        self.drag_pos = None;
        self.right_drag_start = None;
        self.user_highlights.clear();
        self.user_arrows.clear();
        self.pending_promo = None;
    }

    fn sync_fen(&mut self, fen: &str) {
        if self.last_fen != fen {
            self.last_fen = fen.to_string();
            self.selected = None;
            self.dragging_from = None;
            self.drag_pos = None;
            self.pending_promo = None;
            self.user_highlights.clear();
            self.user_arrows.clear();
        }
    }
}

pub struct BoardProps<'a> {
    pub id_salt: &'a str,
    pub fen: &'a str,
    pub orientation: Color,
    pub theme: BoardTheme,
    pub last_move: Option<(Square, Square)>,
    pub highlights: &'a [(Square, Color32)],
    pub arrows: &'a [BoardArrow],
    pub eval_cp: Option<i32>,
    pub eval_mate: Option<i32>,
    pub show_eval_bar: bool,
    pub grade_badge: Option<(Square, &'a str)>,
    pub white_player: PlayerStrip<'a>,
    pub black_player: PlayerStrip<'a>,
    pub can_move: bool,
    pub is_exploring: bool,
    pub can_prev: bool,
    pub can_next: bool,
    pub show_autoplay: bool,
    pub is_playing: bool,
    pub autoplay_speed_label: Option<&'a str>,
    pub max_board_size: f32,
}

#[derive(Debug, Default)]
pub struct BoardActions {
    pub user_move: Option<PendingMove>,
    pub first: bool,
    pub prev: bool,
    pub next: bool,
    pub last: bool,
    pub flip: bool,
    pub toggle_play: bool,
    pub cycle_speed: bool,
    pub exit_variation: bool,
}

fn sq_to_screen(sq: Square, rect: Rect, sq_size: f32, orientation: Color) -> Rect {
    let f = sq.file() as usize;
    let r = sq.rank() as usize;
    let (col, row) = if orientation == Color::White {
        (f, 7 - r)
    } else {
        (7 - f, r)
    };
    Rect::from_min_size(
        Pos2::new(rect.left() + col as f32 * sq_size, rect.top() + row as f32 * sq_size),
        Vec2::splat(sq_size),
    )
}

fn screen_to_sq(pos: Pos2, rect: Rect, sq_size: f32, orientation: Color) -> Option<Square> {
    if !rect.contains(pos) {
        return None;
    }
    let col = ((pos.x - rect.left()) / sq_size).floor() as i32;
    let row = ((pos.y - rect.top()) / sq_size).floor() as i32;
    if !(0..8).contains(&col) || !(0..8).contains(&row) {
        return None;
    }
    let (f, r) = if orientation == Color::White {
        (col as usize, (7 - row) as usize)
    } else {
        ((7 - col) as usize, row as usize)
    };
    Some(Square::from_coords(File::ALL[f], Rank::ALL[r]))
}

fn paint_arrow(painter: &egui::Painter, from: Pos2, to: Pos2, sq_size: f32, color: Color32) {
    let vec = to - from;
    let len = vec.length();
    if len < 4.0 {
        return;
    }
    let dir = vec / len;
    let perp = Vec2::new(-dir.y, dir.x);
    let head_len = (sq_size * 0.34).min(len * 0.55);
    let head_w = sq_size * 0.24;
    let shaft_w = sq_size * 0.14;
    let shaft_end = to - dir * head_len;
    let start = from + dir * (sq_size * 0.14);

    let shaft = vec![
        start + perp * (shaft_w * 0.5),
        shaft_end + perp * (shaft_w * 0.5),
        shaft_end - perp * (shaft_w * 0.5),
        start - perp * (shaft_w * 0.5),
    ];
    painter.add(Shape::convex_polygon(shaft, color, Stroke::NONE));
    let head = vec![
        to,
        shaft_end + perp * head_w,
        shaft_end - perp * head_w,
    ];
    painter.add(Shape::convex_polygon(head, color, Stroke::NONE));
}

fn render_eval_bar(ui: &mut Ui, height: f32, cp: Option<i32>, mate: Option<i32>, flipped: bool) {
    let pal = crate::ui::theme::palette(ui.ctx());
    let width = 34.0;
    let (rect, _) = ui.allocate_exact_size(Vec2::new(width, height), Sense::hover());
    let painter = ui.painter_at(rect);
    let white_pct = (eval_to_win_pct(cp, mate) / 100.0).clamp(0.03, 0.97) as f32;

    // Outer sleek dark capsule (borderless pure studio surface)
    let capsule_bg = if pal.is_light {
        pal.bg_surface
    } else {
        pal.bg_surface
    };
    painter.rect_filled(rect, CornerRadius::same(8), capsule_bg);

    let label = format_eval(cp, mate);
    painter.text(
        Pos2::new(rect.center().x, rect.top() + 14.0),
        Align2::CENTER_CENTER,
        &label,
        FontId::monospace(9.5),
        pal.text_primary,
    );

    let track = Rect::from_min_max(
        Pos2::new(rect.left() + 8.0, rect.top() + 26.0),
        Pos2::new(rect.right() - 8.0, rect.bottom() - 24.0),
    );
    let dark_col = Color32::from_rgb(0x1C, 0x21, 0x2B);
    let light_col = Color32::from_rgb(0xEC, 0xEF, 0xF4);

    painter.rect_filled(track, CornerRadius::same(4), dark_col);
    let wh = track.height() * white_pct;
    let w_rect = if flipped {
        Rect::from_min_size(track.min, Vec2::new(track.width(), wh))
    } else {
        Rect::from_min_max(Pos2::new(track.left(), track.bottom() - wh), track.max)
    };
    painter.rect_filled(w_rect, CornerRadius::same(4), light_col);

    let pct_lbl = format!("{:.0}%", white_pct * 100.0);
    painter.text(
        Pos2::new(rect.center().x, rect.bottom() - 12.0),
        Align2::CENTER_CENTER,
        pct_lbl,
        FontId::monospace(8.5),
        pal.text_muted,
    );
}

fn render_player_strip(ui: &mut Ui, width: f32, p: &PlayerStrip<'_>, mat_lead: i32) {
    let pal = crate::ui::theme::palette(ui.ctx());
    ui.allocate_ui_with_layout(
        Vec2::new(width, 30.0),
        egui::Layout::left_to_right(egui::Align::Center),
        |ui| {
            let swatch_color = if p.color == Color::White {
                Color32::from_rgb(0xF3, 0xF5, 0xF8)
            } else {
                Color32::from_rgb(0x20, 0x26, 0x30)
            };
            let (sr, _) = ui.allocate_exact_size(Vec2::splat(11.0), Sense::hover());
            ui.painter().rect_filled(sr, CornerRadius::same(3), swatch_color);
            ui.label(
                egui::RichText::new(p.name)
                    .color(pal.text_primary)
                    .strong()
                    .size(13.0),
            );
            if let Some(elo) = p.elo {
                ui.label(
                    egui::RichText::new(elo.to_string())
                        .color(pal.text_muted)
                        .monospace()
                        .size(11.5),
                );
            }
            if mat_lead > 0 {
                ui.label(
                    egui::RichText::new(format!("+{}", mat_lead))
                        .color(pal.text_secondary)
                        .monospace()
                        .size(11.5),
                );
            }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if let Some(clk) = p.clock {
                    let text = format_clock(Some(clk));
                    if !text.is_empty() {
                        let low = clk < 30.0;
                        egui::Frame::new()
                            .fill(if low { pal.accent_soft } else { pal.bg_elevated })
                            .stroke(Stroke::NONE)
                            .corner_radius(CornerRadius::same(6))
                            .inner_margin(egui::Margin::symmetric(8, 3))
                            .show(ui, |ui| {
                                ui.label(
                                    egui::RichText::new(text)
                                        .monospace()
                                        .color(if low { pal.accent } else { pal.text_primary })
                                        .size(12.0),
                                );
                            });
                    }
                }
                if let Some(acc) = p.accuracy {
                    egui::Frame::new()
                        .fill(pal.bg_elevated)
                        .stroke(Stroke::NONE)
                        .corner_radius(CornerRadius::same(6))
                        .inner_margin(egui::Margin::symmetric(7, 3))
                        .show(ui, |ui| {
                            ui.label(
                                egui::RichText::new(format!("{:.1}%", acc))
                                    .monospace()
                                    .color(pal.text_secondary)
                                    .size(11.0),
                            );
                        });
                }
            });
        },
    );
}

pub fn render_board_stage(
    ui: &mut Ui,
    pieces: &PieceTextures,
    props: &BoardProps<'_>,
    state: &mut BoardInteraction,
) -> BoardActions {
    state.sync_fen(props.fen);
    let mut actions = BoardActions::default();

    let Ok(pos) = parse_fen(props.fen) else {
        ui.colored_label(ACCENT_RED, format!("Invalid FEN: {}", props.fen));
        return actions;
    };
    let turn = pos.turn();
    let dests: BTreeMap<Square, Vec<Square>> = if props.can_move {
        legal_dests(props.fen)
    } else {
        BTreeMap::new()
    };
    let (w_lead, b_lead) = material_diff(props.fen);
    let eval_w = if props.show_eval_bar { 42.0 } else { 0.0 };
    let avail = ui.available_size();
    let board_size = (avail.x - eval_w - 16.0)
        .min(avail.y - 104.0)
        .min(props.max_board_size)
        .max(240.0);
    let total_w = board_size + eval_w;
    let sq_size = board_size / 8.0;
    let colors = board_colors(props.theme);
    let pal = crate::ui::theme::palette(ui.ctx());
    let side_pad = ((avail.x - total_w) * 0.5).max(0.0);

    let (top_p, top_mat, bot_p, bot_mat) = if props.orientation == Color::White {
        (&props.black_player, b_lead, &props.white_player, w_lead)
    } else {
        (&props.white_player, w_lead, &props.black_player, b_lead)
    };

    ui.horizontal(|ui| {
        if side_pad > 1.0 {
            ui.add_space(side_pad);
        }
        ui.vertical(|ui| {
            ui.horizontal(|ui| {
                if props.show_eval_bar {
                    ui.add_space(eval_w);
                }
                render_player_strip(ui, board_size, top_p, top_mat);
            });

        let mut board_rect = Rect::NOTHING;
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 8.0;
            if props.show_eval_bar {
                render_eval_bar(
                    ui,
                    board_size,
                    props.eval_cp,
                    props.eval_mate,
                    props.orientation == Color::Black,
                );
            }
            let (rect, resp) = ui.allocate_exact_size(
                Vec2::splat(board_size),
                Sense::click_and_drag(),
            );
            board_rect = rect;
            // Subtle borderless matte behind the board
            let matte_rect = rect.expand(4.0);
            ui.painter().rect_filled(matte_rect, CornerRadius::same(6), pal.bg_surface);
            let painter = ui.painter_at(rect);

            // pointer interaction for click-to-move, drag-and-drop, and right-click arrows
            let ptr_pos = ui.input(|i| i.pointer.interact_pos().or_else(|| i.pointer.hover_pos()));
            let right_pressed = ui.input(|i| i.pointer.secondary_pressed());
            let right_released = ui.input(|i| i.pointer.secondary_released());

            if state.pending_promo.is_none() {
                if right_pressed {
                    if let Some(p) = ptr_pos {
                        state.right_drag_start = screen_to_sq(p, rect, sq_size, props.orientation);
                    }
                }
                if right_released {
                    if let (Some(start), Some(p)) = (state.right_drag_start.take(), ptr_pos) {
                        if let Some(end) = screen_to_sq(p, rect, sq_size, props.orientation) {
                            if start == end {
                                if let Some(idx) = state.user_highlights.iter().position(|&s| s == start) {
                                    state.user_highlights.remove(idx);
                                } else {
                                    state.user_highlights.push(start);
                                }
                            } else if let Some(idx) = state
                                .user_arrows
                                .iter()
                                .position(|&(a, b)| a == start && b == end)
                            {
                                state.user_arrows.remove(idx);
                            } else {
                                state.user_arrows.push((start, end));
                            }
                        }
                    }
                }

                if props.can_move {
                    if resp.drag_started_by(egui::PointerButton::Primary) {
                        if let Some(p) = ptr_pos {
                            if let Some(sq) = screen_to_sq(p, rect, sq_size, props.orientation) {
                                if pos
                                    .board()
                                    .piece_at(sq)
                                    .map(|pc| pc.color == turn)
                                    .unwrap_or(false)
                                {
                                    state.dragging_from = Some(sq);
                                    state.selected = Some(sq);
                                    state.drag_pos = Some(p);
                                    state.user_highlights.clear();
                                    state.user_arrows.clear();
                                }
                            }
                        }
                    }
                    if let Some(from) = state.dragging_from {
                        state.drag_pos = ui.input(|i| i.pointer.latest_pos());
                        if resp.drag_stopped() {
                            state.dragging_from = None;
                            let drop_pos = ui.input(|i| i.pointer.interact_pos().or(state.drag_pos));
                            state.drag_pos = None;
                            if let Some(p) = drop_pos {
                                if let Some(to) = screen_to_sq(p, rect, sq_size, props.orientation) {
                                    if dests.get(&from).map(|ds| ds.contains(&to)).unwrap_or(false) {
                                        if is_promotion_move(props.fen, from, to) {
                                            state.pending_promo = Some((from, to));
                                        } else {
                                            actions.user_move = Some(PendingMove {
                                                from,
                                                to,
                                                promotion: None,
                                            });
                                        }
                                        state.selected = None;
                                    }
                                }
                            }
                        }
                    } else if resp.clicked() {
                        state.user_highlights.clear();
                        state.user_arrows.clear();
                        if let Some(p) = resp.interact_pointer_pos() {
                            if let Some(sq) = screen_to_sq(p, rect, sq_size, props.orientation) {
                                if let Some(sel) = state.selected {
                                    if sel == sq {
                                        state.selected = None;
                                    } else if dests.get(&sel).map(|ds| ds.contains(&sq)).unwrap_or(false) {
                                        if is_promotion_move(props.fen, sel, sq) {
                                            state.pending_promo = Some((sel, sq));
                                        } else {
                                            actions.user_move = Some(PendingMove {
                                                from: sel,
                                                to: sq,
                                                promotion: None,
                                            });
                                        }
                                        state.selected = None;
                                    } else if pos
                                        .board()
                                        .piece_at(sq)
                                        .map(|pc| pc.color == turn)
                                        .unwrap_or(false)
                                    {
                                        state.selected = Some(sq);
                                    } else {
                                        state.selected = None;
                                    }
                                } else if pos
                                    .board()
                                    .piece_at(sq)
                                    .map(|pc| pc.color == turn)
                                    .unwrap_or(false)
                                {
                                    state.selected = Some(sq);
                                }
                            }
                        }
                    }
                }
            }

            let king_in_check = if pos.is_check() {
                pos.board().king_of(turn)
            } else {
                None
            };

            // 1. draw 64 squares + coordinates + highlights
            for row in 0..8usize {
                for col in 0..8usize {
                    let (f, r) = if props.orientation == Color::White {
                        (col, 7 - row)
                    } else {
                        (7 - col, row)
                    };
                    let sq = Square::from_coords(File::ALL[f], Rank::ALL[r]);
                    let sq_rect = Rect::from_min_size(
                        Pos2::new(rect.left() + col as f32 * sq_size, rect.top() + row as f32 * sq_size),
                        Vec2::splat(sq_size),
                    );
                    let is_light = (f + r) % 2 == 1;
                    let is_last = props
                        .last_move
                        .map(|(a, b)| a == sq || b == sq)
                        .unwrap_or(false);
                    let bg = match (is_light, is_last) {
                        (true, true) => colors.last_light,
                        (false, true) => colors.last_dark,
                        (true, false) => colors.light,
                        (false, false) => colors.dark,
                    };
                    painter.rect_filled(sq_rect, CornerRadius::ZERO, bg);

                    for &(hsq, hcol) in props.highlights {
                        if hsq == sq {
                            painter.rect_filled(sq_rect, CornerRadius::ZERO, hcol);
                            painter.rect_stroke(
                                sq_rect,
                                CornerRadius::ZERO,
                                Stroke::new(
                                    2.5,
                                    Color32::from_rgba_unmultiplied(hcol.r(), hcol.g(), hcol.b(), 220),
                                ),
                                StrokeKind::Inside,
                            );
                        }
                    }

                    if state.selected == Some(sq) {
                        painter.rect_filled(sq_rect, CornerRadius::ZERO, colors.selected);
                    }
                    if state.user_highlights.contains(&sq) {
                        painter.rect_filled(
                            sq_rect,
                            CornerRadius::ZERO,
                            Color32::from_rgba_unmultiplied(0xE2, 0x21, 0x1C, 96),
                        );
                    }
                    if king_in_check == Some(sq) {
                        painter.circle_filled(
                            sq_rect.center(),
                            sq_size * 0.48,
                            Color32::from_rgba_unmultiplied(0xE2, 0x21, 0x1C, 145),
                        );
                    }

                    let coord_col = if is_light { colors.dark } else { colors.light };
                    if col == 0 {
                        painter.text(
                            Pos2::new(sq_rect.left() + 3.0, sq_rect.top() + 2.0),
                            Align2::LEFT_TOP,
                            format!("{}", r + 1),
                            FontId::proportional((sq_size * 0.17).max(9.0)),
                            coord_col,
                        );
                    }
                    if row == 7 {
                        let file_ch = (b'a' + f as u8) as char;
                        painter.text(
                            Pos2::new(sq_rect.right() - 3.0, sq_rect.bottom() - 2.0),
                            Align2::RIGHT_BOTTOM,
                            file_ch.to_string(),
                            FontId::proportional((sq_size * 0.17).max(9.0)),
                            coord_col,
                        );
                    }
                }
            }

            // 2. draw legal move target hints
            if let Some(sel) = state.selected {
                if let Some(targets) = dests.get(&sel) {
                    for &to in targets {
                        let tr = sq_to_screen(to, rect, sq_size, props.orientation);
                        if pos.board().piece_at(to).is_some() {
                            painter.circle_stroke(
                                tr.center(),
                                sq_size * 0.42,
                                Stroke::new(sq_size * 0.08, Color32::from_rgba_unmultiplied(0x0D, 0x11, 0x17, 100)),
                            );
                        } else {
                            painter.circle_filled(
                                tr.center(),
                                sq_size * 0.15,
                                Color32::from_rgba_unmultiplied(0x0D, 0x11, 0x17, 88),
                            );
                        }
                    }
                }
            }

            // 3. draw pieces (skipping dragged piece drawn last on top)
            let uv = Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0));
            for (sq, piece) in pos.board().iter() {
                if state.dragging_from == Some(sq) {
                    continue;
                }
                let tr = sq_to_screen(sq, rect, sq_size, props.orientation);
                let tex = pieces.get(piece.color, piece.role);
                painter.image(tex.id(), tr, uv, Color32::WHITE);
            }

            // 4. draw engine and user arrows
            for arr in props.arrows {
                let fc = sq_to_screen(arr.from, rect, sq_size, props.orientation).center();
                let tc = sq_to_screen(arr.to, rect, sq_size, props.orientation).center();
                paint_arrow(&painter, fc, tc, sq_size, arr.color);
            }
            for &(a, b) in &state.user_arrows {
                let fc = sq_to_screen(a, rect, sq_size, props.orientation).center();
                let tc = sq_to_screen(b, rect, sq_size, props.orientation).center();
                paint_arrow(
                    &painter,
                    fc,
                    tc,
                    sq_size,
                    Color32::from_rgba_unmultiplied(0x38, 0xBD, 0xF8, 190),
                );
            }

            // 5. draw grade badge circle on destination square
            if let Some((badge_sq, cls)) = props.grade_badge {
                if !props.is_exploring {
                    let sr = sq_to_screen(badge_sq, rect, sq_size, props.orientation);
                    let meta = grade_meta(cls);
                    let center = Pos2::new(sr.right() - sq_size * 0.14, sr.top() + sq_size * 0.14);
                    let radius = (sq_size * 0.21).max(10.0);
                    painter.circle(
                        center,
                        radius,
                        meta.color,
                        Stroke::new(1.5, Color32::from_rgb(0x0D, 0x11, 0x17)),
                    );
                    painter.text(
                        center,
                        Align2::CENTER_CENTER,
                        meta.glyph,
                        FontId::proportional((radius * 1.05).max(9.0)),
                        Color32::from_rgb(0x0D, 0x11, 0x17),
                    );
                }
            }

            // 6. draw dragged piece floating under cursor
            if let (Some(from), Some(dp)) = (state.dragging_from, state.drag_pos) {
                if let Some(piece) = pos.board().piece_at(from) {
                    let tex = pieces.get(piece.color, piece.role);
                    let drag_rect = Rect::from_center_size(dp, Vec2::splat(sq_size * 1.12));
                    ui.ctx()
                        .layer_painter(egui::LayerId::new(egui::Order::Tooltip, Id::unique(props.id_salt)))
                        .image(tex.id(), drag_rect, uv, Color32::WHITE);
                }
            }

            painter.rect_stroke(
                rect,
                CornerRadius::same(2),
                Stroke::new(1.0, BORDER),
                StrokeKind::Inside,
            );
        });

        // promotion chooser overlay window anchored near target square
        if let Some((from, to)) = state.pending_promo {
            let to_rect = sq_to_screen(to, board_rect, sq_size, props.orientation);
            egui::Window::new("Promote")
                .id(Id::unique(props.id_salt).with("promo"))
                .title_bar(false)
                .resizable(false)
                .fixed_pos(Pos2::new(to_rect.left().max(12.0), to_rect.top().max(48.0)))
                .show(ui.ctx(), |ui| {
                    ui.horizontal(|ui| {
                        for role in [Role::Queen, Role::Rook, Role::Bishop, Role::Knight] {
                            let tex = pieces.get(turn, role);
                            let img = egui::Image::new((tex.id(), Vec2::splat(38.0)));
                            if ui.add(egui::Button::image(img)).clicked() {
                                actions.user_move = Some(PendingMove {
                                    from,
                                    to,
                                    promotion: Some(role),
                                });
                                state.pending_promo = None;
                            }
                        }
                        if ui.small_button("x").clicked() {
                            state.pending_promo = None;
                        }
                    });
                });
        }

        ui.horizontal(|ui| {
            if props.show_eval_bar {
                ui.add_space(eval_w);
            }
            render_player_strip(ui, board_size, bot_p, bot_mat);
        });

        ui.horizontal(|ui| {
            if props.show_eval_bar {
                ui.add_space(eval_w);
            }
            let show_speed = props.show_autoplay && props.autoplay_speed_label.is_some();
            let play_w = if props.show_autoplay { 64.0 } else { 0.0 };
            let speed_w = if show_speed { 40.0 } else { 0.0 };
            let btn_count = 5 + usize::from(props.show_autoplay) + usize::from(show_speed);
            let spacing = ui.spacing().item_spacing.x;
            let controls_w =
                34.0 * 4.0 + 50.0 + play_w + speed_w + spacing * (btn_count as f32 - 1.0);
            let center_pad = ((board_size - controls_w) * 0.5).max(0.0);

            ui.allocate_ui_with_layout(
                Vec2::new(board_size, 30.0),
                egui::Layout::left_to_right(egui::Align::Center),
                |ui| {
                    if !props.is_exploring && center_pad > 1.0 {
                        ui.add_space(center_pad);
                    }
                    if ui
                        .add_enabled(props.can_prev, egui::Button::new("|<").min_size(Vec2::new(34.0, 26.0)))
                        .on_hover_text("Start (Home)")
                        .clicked()
                    {
                        actions.first = true;
                    }
                    if ui
                        .add_enabled(props.can_prev, egui::Button::new("<").min_size(Vec2::new(34.0, 26.0)))
                        .on_hover_text("Previous (Left)")
                        .clicked()
                    {
                        actions.prev = true;
                    }
                    if props.show_autoplay {
                        let btn = if props.is_playing {
                            egui::Button::new(
                                egui::RichText::new("Pause").color(TEXT_PRIMARY).strong(),
                            )
                            .fill(Color32::from_rgba_unmultiplied(0xE2, 0x21, 0x1C, 68))
                            .stroke(Stroke::new(1.0, ACCENT_RED))
                            .min_size(Vec2::new(64.0, 26.0))
                        } else {
                            egui::Button::new("Play").min_size(Vec2::new(64.0, 26.0))
                        };
                        let tip = if props.is_playing {
                            "Pause auto-play (Space)"
                        } else {
                            "Auto-play moves (Space)"
                        };
                        if ui
                            .add_enabled(props.can_next || props.can_prev, btn)
                            .on_hover_text(tip)
                            .clicked()
                        {
                            actions.toggle_play = true;
                        }
                    }
                    if ui
                        .add_enabled(props.can_next, egui::Button::new(">").min_size(Vec2::new(34.0, 26.0)))
                        .on_hover_text("Next (Right)")
                        .clicked()
                    {
                        actions.next = true;
                    }
                    if ui
                        .add_enabled(props.can_next, egui::Button::new(">|").min_size(Vec2::new(34.0, 26.0)))
                        .on_hover_text("End (End)")
                        .clicked()
                    {
                        actions.last = true;
                    }
                    if ui
                        .add(egui::Button::new("Flip").min_size(Vec2::new(50.0, 26.0)))
                        .on_hover_text("Flip board (F)")
                        .clicked()
                    {
                        actions.flip = true;
                    }
                    if show_speed {
                        if let Some(spd) = props.autoplay_speed_label {
                            if ui
                                .add(egui::Button::new(spd).min_size(Vec2::new(40.0, 26.0)))
                                .on_hover_text("Cycle auto-play speed (0.5x / 1x / 2x)")
                                .clicked()
                            {
                                actions.cycle_speed = true;
                            }
                        }
                    }

                    if props.is_exploring {
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            if ui.button("Back to game").clicked() {
                                actions.exit_variation = true;
                            }
                            ui.label(
                                egui::RichText::new("Exploring variation")
                                    .color(INFO_BLUE)
                                    .size(11.5),
                            );
                        });
                    }
                },
            );
        });
        });
    });

    // Scoped mouse wheel move navigation over the board + transport controls.
    // Scroll up (+delta_y) -> previous move; scroll down (-delta_y) -> next move.
    if (props.can_prev || props.can_next) && state.pending_promo.is_none() {
        let stage_rect = ui.min_rect();
        let hovering_stage = ui
            .ctx()
            .input(|i| i.pointer.hover_pos())
            .map(|pos| stage_rect.contains(pos))
            .unwrap_or(false);
        if hovering_stage {
            let delta_y = ui.ctx().input(|i| i.smooth_scroll_delta.y);
            if delta_y != 0.0 {
                // Consume scroll delta so parent ScrollAreas do not scroll while stepping moves.
                ui.ctx().input_mut(|i| {
                    i.smooth_scroll_delta.y = 0.0;
                });
                let now = Instant::now();
                let ready = state
                    .wheel_last_step
                    .map(|t| now.saturating_duration_since(t) >= Duration::from_millis(WHEEL_COOLDOWN_MS))
                    .unwrap_or(true);
                if ready {
                    let step = consume_wheel_delta(&mut state.wheel_accum, delta_y);
                    if step < 0 {
                        if props.can_prev {
                            actions.prev = true;
                            state.wheel_last_step = Some(now);
                        }
                    } else if step > 0 && props.can_next {
                        actions.next = true;
                        state.wheel_last_step = Some(now);
                    }
                }
            }
        } else {
            state.wheel_accum = 0.0;
        }
    }

    actions
}

pub fn green_arrow_color() -> Color32 {
    Color32::from_rgba_unmultiplied(GREEN.r(), GREEN.g(), GREEN.b(), 195)
}

pub fn blue_arrow_color() -> Color32 {
    Color32::from_rgba_unmultiplied(INFO_BLUE.r(), INFO_BLUE.g(), INFO_BLUE.b(), 195)
}

pub fn red_arrow_color() -> Color32 {
    Color32::from_rgba_unmultiplied(ACCENT_RED.r(), ACCENT_RED.g(), ACCENT_RED.b(), 190)
}

pub fn amber_arrow_color() -> Color32 {
    Color32::from_rgba_unmultiplied(0xF5, 0x9E, 0x0B, 195)
}

pub fn square_highlight_color(style: &str) -> Color32 {
    match style {
        "hint" => Color32::from_rgba_unmultiplied(GREEN.r(), GREEN.g(), GREEN.b(), 105),
        "green" => Color32::from_rgba_unmultiplied(GREEN.r(), GREEN.g(), GREEN.b(), 90),
        "blue" => Color32::from_rgba_unmultiplied(INFO_BLUE.r(), INFO_BLUE.g(), INFO_BLUE.b(), 90),
        "amber" => Color32::from_rgba_unmultiplied(0xF5, 0x9E, 0x0B, 90),
        _ => Color32::from_rgba_unmultiplied(ACCENT_RED.r(), ACCENT_RED.g(), ACCENT_RED.b(), 92),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn wheel_delta_normalizes_notches_trackpads_and_reversals() {
        let mut acc = 0.0;
        // Notched mouse wheel up -> previous move (-1)
        assert_eq!(consume_wheel_delta(&mut acc, 50.0), -1);
        assert_eq!(acc, 0.0);

        // Notched mouse wheel down -> next move (+1)
        assert_eq!(consume_wheel_delta(&mut acc, -50.0), 1);
        assert_eq!(acc, 0.0);

        // High-res trackpad small deltas accumulate smoothly without skipping
        assert_eq!(consume_wheel_delta(&mut acc, -10.0), 0);
        assert_eq!(consume_wheel_delta(&mut acc, -10.0), 0);
        assert_eq!(consume_wheel_delta(&mut acc, -10.0), 1);
        assert_eq!(acc, 0.0);

        // Direction reversal clears stale accumulator immediately
        assert_eq!(consume_wheel_delta(&mut acc, -18.0), 0);
        assert_eq!(consume_wheel_delta(&mut acc, 12.0), 0);
        assert_eq!(consume_wheel_delta(&mut acc, 14.0), -1);
    }
}
