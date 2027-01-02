use std::collections::BTreeMap;
use std::time::{Duration, Instant};

use egui::{
    Align2, Color32, CornerRadius, FontId, Id, Pos2, Rect, Sense, Shape, Stroke, StrokeKind, Ui,
    Vec2,
};
use shakmaty::{Chess, Color, File, Piece, Position, Rank, Role, Square};

use crate::analysis::scoring::eval_to_win_pct;
use crate::chess_util::{
    format_clock, format_eval, is_promotion_move, legal_dests, material_diff, parse_fen, split_uci,
};
use crate::config::BoardTheme;
use crate::ui::pieces::PieceTextures;
use crate::ui::theme::{board_colors, grade_meta, palette, ACCENT_RED, GREEN, INFO_BLUE};

const WHEEL_STEP_THRESHOLD: f32 = 24.0;
const WHEEL_COOLDOWN_MS: u64 = 35;

pub const PIECE_GLIDE_MS: f32 = 165.0;
pub const BADGE_POP_MS: f32 = 120.0;
pub const ARROW_FADE_MS: f32 = 180.0;
pub const MATE_BURST_MS: f32 = 420.0;
pub const PILL_EXPAND_MS: f32 = 220.0;
pub const PILL_COLLAPSE_MS: f32 = 220.0;
pub const OUT_OF_BOOK_HOLD_MS: f32 = 2000.0;
pub const YOU_WIN_HOLD_MS: f32 = 1800.0;

/// Cubic ease-out curve in [0.0, 1.0].
pub fn cubic_ease_out(t: f32) -> f32 {
    let t = t.clamp(0.0, 1.0);
    1.0 - (1.0 - t).powi(3)
}

/// Linearly interpolate between two screen positions with cubic ease-out.
pub fn lerp_pos_eased(from: Pos2, to: Pos2, raw_t: f32) -> Pos2 {
    let k = cubic_ease_out(raw_t);
    Pos2::new(from.x + (to.x - from.x) * k, from.y + (to.y - from.y) * k)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PillPhase {
    Expanding,
    Holding,
    Collapsing,
    Settled,
}

/// Computes the horizontal expansion factor [0.0, 1.0] and current phase for an expanding pill toast.
pub fn pill_expand_state(
    elapsed_ms: f32,
    expand_ms: f32,
    hold_ms: f32,
    collapse_ms: f32,
) -> (PillPhase, f32) {
    if elapsed_ms < 0.0 {
        return (PillPhase::Expanding, 0.0);
    }
    if elapsed_ms < expand_ms {
        let t = if expand_ms > 0.0 { elapsed_ms / expand_ms } else { 1.0 };
        (PillPhase::Expanding, cubic_ease_out(t))
    } else if elapsed_ms < expand_ms + hold_ms {
        (PillPhase::Holding, 1.0)
    } else if elapsed_ms < expand_ms + hold_ms + collapse_ms {
        let c = elapsed_ms - expand_ms - hold_ms;
        let t = if collapse_ms > 0.0 { c / collapse_ms } else { 1.0 };
        (PillPhase::Collapsing, 1.0 - cubic_ease_out(t))
    } else {
        (PillPhase::Settled, 0.0)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PieceGlide {
    pub from: Square,
    pub to: Square,
    pub piece: Piece,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ActivePillToast {
    pub square: Square,
    pub kind: PillToastKind,
    pub started_at: Instant,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PillToastKind {
    OutOfBook,
    YouWin,
}

/// Diffs two consecutive board positions to produce piece glide tracks (including dual-piece
/// castling) and any captured piece that should remain visible underneath until the attacker lands.
pub fn compute_move_glides(
    prev_pos: &Chess,
    next_pos: &Chess,
    last_move: Option<(Square, Square)>,
) -> (Vec<PieceGlide>, Option<(Square, Piece)>) {
    let prev_b = prev_pos.board();
    let next_b = next_pos.board();

    let mut vanished: Vec<(Square, Piece)> = Vec::new();
    let mut appeared: Vec<(Square, Piece)> = Vec::new();
    for sq in Square::ALL {
        let a = prev_b.piece_at(sq);
        let b = next_b.piece_at(sq);
        if a != b {
            if let Some(p) = a {
                vanished.push((sq, p));
            }
            if let Some(p) = b {
                appeared.push((sq, p));
            }
        }
    }
    if vanished.is_empty() || appeared.is_empty() || vanished.len() > 3 || appeared.len() > 3 {
        return (Vec::new(), None);
    }

    // 1. Castling (or stepping back out of castling): king + rook of same color move simultaneously.
    for &(k_from, k_piece) in &vanished {
        if k_piece.role == Role::King {
            if let Some(&(k_to, _)) = appeared.iter().find(|&&(_, p)| p == k_piece) {
                let rook = Piece {
                    color: k_piece.color,
                    role: Role::Rook,
                };
                if let (Some(&(r_from, _)), Some(&(r_to, _))) = (
                    vanished.iter().find(|&&(_, p)| p == rook),
                    appeared.iter().find(|&&(_, p)| p == rook),
                ) {
                    return (
                        vec![
                            PieceGlide {
                                from: k_from,
                                to: k_to,
                                piece: k_piece,
                            },
                            PieceGlide {
                                from: r_from,
                                to: r_to,
                                piece: rook,
                            },
                        ],
                        None,
                    );
                }
            }
        }
    }

    // 2. Direct single move (including promotion, capture, and en passant) using last_move hint.
    if let Some((from, to)) = last_move {
        if let (Some(prev_pc), Some(next_pc)) = (prev_b.piece_at(from), next_b.piece_at(to)) {
            if prev_pc.color == next_pc.color && next_b.piece_at(from) != Some(prev_pc) {
                let mut captured = prev_b.piece_at(to).filter(|p| p.color != prev_pc.color).map(|p| (to, p));
                if captured.is_none() && prev_pc.role == Role::Pawn && from.file() != to.file() {
                    let ep_sq = Square::from_coords(to.file(), from.rank());
                    if let Some(ep_pc) = prev_b.piece_at(ep_sq) {
                        if ep_pc.color != prev_pc.color && next_b.piece_at(ep_sq).is_none() {
                            captured = Some((ep_sq, ep_pc));
                        }
                    }
                }
                return (
                    vec![PieceGlide {
                        from,
                        to,
                        piece: next_pc,
                    }],
                    captured,
                );
            }
        }
    }

    // 3. Fallback (e.g. stepping backward one move): match a single moved piece by identity.
    for &(from, pc) in &vanished {
        if let Some(&(to, _)) = appeared.iter().find(|&&(_, p)| p == pc) {
            let captured = prev_b.piece_at(to).filter(|p| p.color != pc.color).map(|p| (to, p));
            return (vec![PieceGlide { from, to, piece: pc }], captured);
        }
    }

    (Vec::new(), None)
}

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
    pub badge: Option<u8>,
}

impl BoardArrow {
    pub fn new(from: Square, to: Square, color: Color32) -> Self {
        Self {
            from,
            to,
            color,
            badge: None,
        }
    }

    pub fn with_badge(mut self, rank: u8) -> Self {
        self.badge = Some(rank);
        self
    }

    pub fn from_uci(uci: &str, color: Color32) -> Option<Self> {
        let (from, to) = split_uci(uci)?;
        Some(Self::new(from, to, color))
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
    // phase 2 board animation state
    pub skip_next_glide: bool,
    pub active_glides: Vec<PieceGlide>,
    pub captured_underneath: Option<(Square, Piece)>,
    pub glide_started_at: Option<Instant>,
    pub badge_key: Option<(Square, String)>,
    pub badge_started_at: Option<Instant>,
    pub prev_grade_cls: Option<String>,
    pub pill_toast: Option<ActivePillToast>,
    pub mate_started_at: Option<Instant>,
    pub was_checkmate: bool,
    pub arrow_sig: Vec<(Square, Square, Color32, Option<u8>)>,
    pub arrow_started_at: Option<Instant>,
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

    fn sync_state(
        &mut self,
        fen: &str,
        next_pos: &Chess,
        last_move: Option<(Square, Square)>,
        grade_badge: Option<(Square, &str)>,
        is_exploring: bool,
        arrows: &[BoardArrow],
        now: Instant,
    ) {
        let fen_changed = self.last_fen != fen;
        if fen_changed {
            let prev_fen = std::mem::replace(&mut self.last_fen, fen.to_string());
            self.selected = None;
            self.dragging_from = None;
            self.drag_pos = None;
            self.pending_promo = None;
            self.user_highlights.clear();
            self.user_arrows.clear();

            if self.skip_next_glide {
                self.skip_next_glide = false;
                self.active_glides.clear();
                self.captured_underneath = None;
                self.glide_started_at = None;
            } else if !prev_fen.is_empty() {
                if let Ok(prev_pos) = parse_fen(&prev_fen) {
                    let (glides, cap) = compute_move_glides(&prev_pos, next_pos, last_move);
                    if !glides.is_empty() {
                        self.active_glides = glides;
                        self.captured_underneath = cap;
                        self.glide_started_at = Some(now);
                    } else {
                        self.active_glides.clear();
                        self.captured_underneath = None;
                        self.glide_started_at = None;
                    }
                }
            }

            // detect leaving opening theory ("OUT OF BOOK")
            let curr_cls = if !is_exploring {
                grade_badge.map(|(_, c)| c)
            } else {
                None
            };
            if self.prev_grade_cls.as_deref() == Some("book") {
                if let Some((sq, cls)) = grade_badge {
                    if !is_exploring && cls != "book" {
                        self.pill_toast = Some(ActivePillToast {
                            square: sq,
                            kind: PillToastKind::OutOfBook,
                            started_at: now,
                        });
                    }
                }
            } else if self
                .pill_toast
                .map(|t| t.kind == PillToastKind::OutOfBook)
                .unwrap_or(false)
            {
                self.pill_toast = None;
            }
            self.prev_grade_cls = curr_cls.map(|s| s.to_string());

            // detect checkmate entry/exit
            let is_mate = next_pos.is_checkmate();
            if is_mate && !self.was_checkmate {
                self.mate_started_at = Some(now);
                let winner = !next_pos.turn();
                if let Some(w_king) = next_pos.board().king_of(winner) {
                    self.pill_toast = Some(ActivePillToast {
                        square: w_king,
                        kind: PillToastKind::YouWin,
                        started_at: now,
                    });
                }
            } else if !is_mate {
                self.mate_started_at = None;
                if self
                    .pill_toast
                    .map(|t| t.kind == PillToastKind::YouWin)
                    .unwrap_or(false)
                {
                    self.pill_toast = None;
                }
            }
            self.was_checkmate = is_mate;
        }

        // badge pop-in when destination badge changes
        let new_badge_key = if !is_exploring {
            grade_badge.map(|(sq, cls)| (sq, cls.to_string()))
        } else {
            None
        };
        if new_badge_key != self.badge_key {
            self.badge_key = new_badge_key;
            self.badge_started_at = self.badge_key.as_ref().map(|_| now);
        }

        // smooth arrow draw/fade when arrows change
        let new_sig: Vec<(Square, Square, Color32, Option<u8>)> = arrows
            .iter()
            .map(|a| (a.from, a.to, a.color, a.badge))
            .collect();
        if new_sig != self.arrow_sig {
            self.arrow_sig = new_sig;
            self.arrow_started_at = if self.arrow_sig.is_empty() {
                None
            } else {
                Some(now)
            };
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

pub fn is_knight_delta(from: Square, to: Square) -> bool {
    let df = (from.file() as i32 - to.file() as i32).abs();
    let dr = (from.rank() as i32 - to.rank() as i32).abs();
    (df == 1 && dr == 2) || (df == 2 && dr == 1)
}

pub fn knight_arrow_points(from: Pos2, to: Pos2, steps: usize) -> Vec<Pos2> {
    let n = steps.max(4);
    let dx = (to.x - from.x).abs();
    let dy = (to.y - from.y).abs();
    // curve around the L-bend corner matching the longer leg first
    let ctrl = if dx > dy {
        Pos2::new(to.x, from.y)
    } else {
        Pos2::new(from.x, to.y)
    };
    let mut pts = Vec::with_capacity(n + 1);
    for i in 0..=n {
        let t = i as f32 / n as f32;
        let u = 1.0 - t;
        let x = u * u * from.x + 2.0 * u * t * ctrl.x + t * t * to.x;
        let y = u * u * from.y + 2.0 * u * t * ctrl.y + t * t * to.y;
        pts.push(Pos2::new(x, y));
    }
    pts
}

fn paint_arrow_animated(
    painter: &egui::Painter,
    arr: &BoardArrow,
    from: Pos2,
    to: Pos2,
    sq_size: f32,
    progress: f32,
) {
    let k = cubic_ease_out(progress);
    if k <= 0.02 {
        return;
    }
    let alpha = ((arr.color.a() as f32) * k).round().clamp(0.0, 255.0) as u8;
    let faded = Color32::from_rgba_unmultiplied(arr.color.r(), arr.color.g(), arr.color.b(), alpha);
    let curved = is_knight_delta(arr.from, arr.to);
    if curved {
        paint_knight_arrow(painter, from, to, sq_size, faded, 0.25 + 0.75 * k);
    } else {
        let draw_to = Pos2::new(
            from.x + (to.x - from.x) * (0.25 + 0.75 * k),
            from.y + (to.y - from.y) * (0.25 + 0.75 * k),
        );
        paint_arrow(painter, from, draw_to, sq_size, faded);
    }
    if let Some(rank) = arr.badge {
        paint_arrow_badge(painter, from, to, sq_size, rank, arr.color, k);
    }
}

fn paint_arrow_badge(
    painter: &egui::Painter,
    from: Pos2,
    to: Pos2,
    sq_size: f32,
    rank: u8,
    color: Color32,
    alpha_t: f32,
) {
    let vec = to - from;
    let len = vec.length();
    if len < 4.0 {
        return;
    }
    let r = (sq_size * 0.15).max(8.0);
    let center = Pos2::new(to.x + sq_size * 0.22, to.y - sq_size * 0.22);
    let bg_a = (240.0 * alpha_t).round().clamp(0.0, 255.0) as u8;
    let bg = Color32::from_rgba_unmultiplied(color.r(), color.g(), color.b(), bg_a);
    let ink = Color32::from_rgba_unmultiplied(0x0D, 0x11, 0x17, bg_a);
    painter.circle(center, r, bg, Stroke::new(1.2, ink));
    painter.text(
        center,
        Align2::CENTER_CENTER,
        rank.to_string(),
        FontId::monospace((r * 1.15).max(9.0)),
        ink,
    );
}

fn paint_knight_arrow(
    painter: &egui::Painter,
    from: Pos2,
    to: Pos2,
    sq_size: f32,
    color: Color32,
    draw_frac: f32,
) {
    let full = knight_arrow_points(from, to, 18);
    let max_idx = ((full.len() - 1) as f32 * draw_frac.clamp(0.05, 1.0))
        .round()
        .clamp(1.0, (full.len() - 1) as f32) as usize;
    let pts = &full[..=max_idx];
    let tip = pts[pts.len() - 1];
    let prev = pts[pts.len().saturating_sub(2)];
    let tang = tip - prev;
    let t_len = tang.length();
    if t_len < 1.0 {
        return;
    }
    let dir = tang / t_len;
    let perp = Vec2::new(-dir.y, dir.x);
    let head_len = (sq_size * 0.30).min(t_len * 3.2);
    let head_w = sq_size * 0.22;
    let shaft_w = sq_size * 0.13;
    let shaft_end = tip - dir * (head_len * 0.72);
    let mut shaft_pts: Vec<Pos2> = pts[..pts.len() - 1].to_vec();
    shaft_pts.push(shaft_end);
    painter.add(Shape::line(shaft_pts, Stroke::new(shaft_w, color)));
    painter.add(Shape::convex_polygon(
        vec![
            tip,
            shaft_end + perp * head_w,
            shaft_end - perp * head_w,
        ],
        color,
        Stroke::NONE,
    ));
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

fn paint_book_icon(painter: &egui::Painter, center: Pos2, radius: f32, ink: Color32) {
    let s = radius * 0.52;
    let stroke = Stroke::new((radius * 0.14).max(1.3), ink);
    // open book: two symmetrical pages + center spine
    let left_page = vec![
        Pos2::new(center.x, center.y - s * 0.55),
        Pos2::new(center.x - s * 0.92, center.y - s * 0.72),
        Pos2::new(center.x - s * 0.92, center.y + s * 0.55),
        Pos2::new(center.x, center.y + s * 0.72),
    ];
    let right_page = vec![
        Pos2::new(center.x, center.y - s * 0.55),
        Pos2::new(center.x + s * 0.92, center.y - s * 0.72),
        Pos2::new(center.x + s * 0.92, center.y + s * 0.55),
        Pos2::new(center.x, center.y + s * 0.72),
    ];
    painter.add(Shape::closed_line(left_page, stroke));
    painter.add(Shape::closed_line(right_page, stroke));
}

fn paint_crown_icon(painter: &egui::Painter, center: Pos2, radius: f32, ink: Color32) {
    let s = radius * 0.56;
    let pts = vec![
        Pos2::new(center.x - s * 0.85, center.y + s * 0.55),
        Pos2::new(center.x - s * 0.95, center.y - s * 0.38),
        Pos2::new(center.x - s * 0.38, center.y + s * 0.05),
        Pos2::new(center.x, center.y - s * 0.65),
        Pos2::new(center.x + s * 0.38, center.y + s * 0.05),
        Pos2::new(center.x + s * 0.95, center.y - s * 0.38),
        Pos2::new(center.x + s * 0.85, center.y + s * 0.55),
    ];
    painter.add(Shape::convex_polygon(
        vec![
            Pos2::new(center.x - s * 0.85, center.y + s * 0.55),
            Pos2::new(center.x - s * 0.85, center.y + s * 0.28),
            Pos2::new(center.x + s * 0.85, center.y + s * 0.28),
            Pos2::new(center.x + s * 0.85, center.y + s * 0.55),
        ],
        ink,
        Stroke::NONE,
    ));
    painter.add(Shape::closed_line(pts, Stroke::new((radius * 0.14).max(1.4), ink)));
    // fill the three crown peaks cleanly
    for tri in [
        vec![
            Pos2::new(center.x - s * 0.85, center.y + s * 0.32),
            Pos2::new(center.x - s * 0.95, center.y - s * 0.38),
            Pos2::new(center.x - s * 0.32, center.y + s * 0.32),
        ],
        vec![
            Pos2::new(center.x - s * 0.42, center.y + s * 0.32),
            Pos2::new(center.x, center.y - s * 0.65),
            Pos2::new(center.x + s * 0.42, center.y + s * 0.32),
        ],
        vec![
            Pos2::new(center.x + s * 0.32, center.y + s * 0.32),
            Pos2::new(center.x + s * 0.95, center.y - s * 0.38),
            Pos2::new(center.x + s * 0.85, center.y + s * 0.32),
        ],
    ] {
        painter.add(Shape::convex_polygon(tri, ink, Stroke::NONE));
    }
}

fn paint_expanding_pill_toast(
    painter: &egui::Painter,
    center: Pos2,
    radius: f32,
    kind: PillToastKind,
    pop_scale: f32,
    expand: f32,
) {
    let r = (radius * pop_scale).max(1.0);
    let (circle_bg, pill_bg, label, label_col, icon_ink) = match kind {
        PillToastKind::OutOfBook => (
            Color32::from_rgb(0x8B, 0x5E, 0x3C),
            Color32::from_rgb(0xF5, 0xF3, 0xEF),
            "OUT OF BOOK",
            Color32::from_rgb(0x18, 0x18, 0x1B),
            Color32::from_rgb(0xFA, 0xF8, 0xF5),
        ),
        PillToastKind::YouWin => (
            Color32::from_rgb(0xFA, 0xCC, 0x15),
            Color32::from_rgb(0xFA, 0xCC, 0x15),
            "YOU WIN!",
            Color32::from_rgb(0x14, 0x14, 0x18),
            Color32::from_rgb(0x14, 0x14, 0x18),
        ),
    };

    let full_text_w = match kind {
        PillToastKind::OutOfBook => (r * 7.2).max(86.0),
        PillToastKind::YouWin => (r * 5.6).max(68.0),
    };
    let extra_w = full_text_w * expand.clamp(0.0, 1.0);
    let pill_rect = Rect::from_min_max(
        Pos2::new(center.x - r, center.y - r),
        Pos2::new(center.x + r + extra_w, center.y + r),
    );
    let cr = CornerRadius::same(r.round().clamp(1.0, 255.0) as u8);

    // outer pill body extending right from the circular icon
    if extra_w > 1.0 {
        painter.rect(
            pill_rect,
            cr,
            pill_bg,
            Stroke::new(1.2, Color32::from_rgba_unmultiplied(0x09, 0x09, 0x0A, 180)),
            StrokeKind::Outside,
        );
    }

    // circular icon cap on the left
    painter.circle(
        center,
        r,
        circle_bg,
        Stroke::new(1.4, Color32::from_rgb(0x09, 0x09, 0x0A)),
    );
    if r >= 5.0 {
        match kind {
            PillToastKind::OutOfBook => paint_book_icon(painter, center, r, icon_ink),
            PillToastKind::YouWin => paint_crown_icon(painter, center, r, icon_ink),
        }
    }

    // fade label in once pill has opened past ~35%
    if expand > 0.35 {
        let txt_alpha = (((expand - 0.35) / 0.65).clamp(0.0, 1.0) * 255.0) as u8;
        let col = Color32::from_rgba_unmultiplied(label_col.r(), label_col.g(), label_col.b(), txt_alpha);
        let text_x = center.x + r + (extra_w * 0.48);
        painter.text(
            Pos2::new(text_x, center.y),
            Align2::CENTER_CENTER,
            label,
            FontId::proportional((r * 0.88).clamp(9.5, 13.0)),
            col,
        );
    }
}

pub fn eval_bar_target_pct(cp: Option<i32>, mate: Option<i32>) -> f32 {
    (eval_to_win_pct(cp, mate) / 100.0).clamp(0.03, 0.97) as f32
}

fn render_eval_bar(
    ui: &mut Ui,
    id_salt: &str,
    height: f32,
    cp: Option<i32>,
    mate: Option<i32>,
    flipped: bool,
) {
    let pal = palette(ui.ctx());
    let width = 34.0;
    let (rect, _) = ui.allocate_exact_size(Vec2::new(width, height), Sense::hover());
    let painter = ui.painter_at(rect);
    let target_pct = eval_bar_target_pct(cp, mate);
    let white_pct = ui
        .ctx()
        .animate_value_with_time(Id::unique(("eval_bar_pct", id_salt)), target_pct, 0.26)
        .clamp(0.03, 0.97);

    // borderless studio capsule
    painter.rect_filled(rect, CornerRadius::same(8), pal.bg_surface);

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

    // 1px midpoint tick marking 0.0 equality
    let mid_y = track.center().y;
    painter.line_segment(
        [Pos2::new(track.left() - 2.0, mid_y), Pos2::new(track.right() + 2.0, mid_y)],
        Stroke::new(1.0, Color32::from_rgba_unmultiplied(0x8A, 0x8A, 0x94, 150)),
    );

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
            if pal.is_light && p.color == Color::White {
                ui.painter().rect_stroke(
                    sr,
                    CornerRadius::same(3),
                    Stroke::new(1.0, pal.border),
                    StrokeKind::Inside,
                );
            }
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
    let mut actions = BoardActions::default();

    let Ok(pos) = parse_fen(props.fen) else {
        ui.colored_label(ACCENT_RED, format!("Invalid FEN: {}", props.fen));
        return actions;
    };
    let now = Instant::now();
    state.sync_state(
        props.fen,
        &pos,
        props.last_move,
        props.grade_badge,
        props.is_exploring,
        props.arrows,
        now,
    );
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
                    props.id_salt,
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
                                            state.skip_next_glide = true;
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

            let is_checkmate = pos.is_checkmate();
            let mated_king_sq = if is_checkmate {
                pos.board().king_of(turn)
            } else {
                None
            };
            let mate_deliverer_sq = if is_checkmate {
                props.last_move.map(|(_, to)| to)
            } else {
                None
            };
            let king_in_check = if !is_checkmate && pos.is_check() {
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

                    // checkmate square fills: solid red on mated king, muted dark red on deliverer
                    if mated_king_sq == Some(sq) {
                        painter.rect_filled(
                            sq_rect,
                            CornerRadius::ZERO,
                            Color32::from_rgb(0xE2, 0x21, 0x1C),
                        );
                    } else if mate_deliverer_sq == Some(sq) {
                        painter.rect_filled(
                            sq_rect,
                            CornerRadius::ZERO,
                            Color32::from_rgb(0x7F, 0x1D, 0x1D),
                        );
                    }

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

            let mut anim_active = false;

            // evaluate active piece glide timing (165ms cubic ease-out)
            let glide_t = if let Some(started) = state.glide_started_at {
                let elapsed = now.saturating_duration_since(started).as_secs_f32() * 1000.0;
                if elapsed >= PIECE_GLIDE_MS {
                    state.active_glides.clear();
                    state.captured_underneath = None;
                    state.glide_started_at = None;
                    1.0
                } else {
                    anim_active = true;
                    elapsed / PIECE_GLIDE_MS
                }
            } else {
                1.0
            };

            // 3. draw pieces (static -> captured underneath -> gliding pieces on top)
            let uv = Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0));
            for (sq, piece) in pos.board().iter() {
                if state.dragging_from == Some(sq) {
                    continue;
                }
                if !state.active_glides.is_empty()
                    && state.active_glides.iter().any(|g| g.to == sq)
                {
                    continue;
                }
                let tr = sq_to_screen(sq, rect, sq_size, props.orientation);
                let tex = pieces.get(piece.color, piece.role);
                painter.image(tex.id(), tr, uv, Color32::WHITE);
            }

            if !state.active_glides.is_empty() {
                // keep captured piece visible underneath until the attacker lands
                if let Some((cap_sq, cap_piece)) = state.captured_underneath {
                    let tr = sq_to_screen(cap_sq, rect, sq_size, props.orientation);
                    let tex = pieces.get(cap_piece.color, cap_piece.role);
                    painter.image(tex.id(), tr, uv, Color32::WHITE);
                }
                for g in &state.active_glides {
                    let from_r = sq_to_screen(g.from, rect, sq_size, props.orientation);
                    let to_r = sq_to_screen(g.to, rect, sq_size, props.orientation);
                    let cur_min = lerp_pos_eased(from_r.min, to_r.min, glide_t);
                    let cur_r = Rect::from_min_size(cur_min, Vec2::splat(sq_size));
                    let tex = pieces.get(g.piece.color, g.piece.role);
                    painter.image(tex.id(), cur_r, uv, Color32::WHITE);
                }
            }

            // 4. draw engine and user arrows (with smooth draw/fade transition)
            let arrow_t = if let Some(started) = state.arrow_started_at {
                let elapsed = now.saturating_duration_since(started).as_secs_f32() * 1000.0;
                if elapsed < ARROW_FADE_MS {
                    anim_active = true;
                    elapsed / ARROW_FADE_MS
                } else {
                    1.0
                }
            } else {
                1.0
            };
            for arr in props.arrows {
                let fc = sq_to_screen(arr.from, rect, sq_size, props.orientation).center();
                let tc = sq_to_screen(arr.to, rect, sq_size, props.orientation).center();
                paint_arrow_animated(&painter, arr, fc, tc, sq_size, arrow_t);
            }
            for &(a, b) in &state.user_arrows {
                let fc = sq_to_screen(a, rect, sq_size, props.orientation).center();
                let tc = sq_to_screen(b, rect, sq_size, props.orientation).center();
                let ucol = Color32::from_rgba_unmultiplied(0x38, 0xBD, 0xF8, 190);
                if is_knight_delta(a, b) {
                    paint_knight_arrow(&painter, fc, tc, sq_size, ucol, 1.0);
                } else {
                    paint_arrow(&painter, fc, tc, sq_size, ucol);
                }
            }

            // 5. badges, checkmate burst, and expanding pill toasts (unclipped so pills can extend right)
            let fg_painter = ui.painter();
            let badge_radius = (sq_size * 0.21).max(10.0);

            // 5a. checkmate radial burst + '#' badge on mated king
            if let Some(m_sq) = mated_king_sq {
                let sr = sq_to_screen(m_sq, rect, sq_size, props.orientation);
                if let Some(started) = state.mate_started_at {
                    let elapsed = now.saturating_duration_since(started).as_secs_f32() * 1000.0;
                    if elapsed < MATE_BURST_MS {
                        anim_active = true;
                        let t = elapsed / MATE_BURST_MS;
                        let k = cubic_ease_out(t);
                        let burst_r = sq_size * (0.28 + 1.15 * k);
                        let alpha = ((1.0 - t).powf(1.3) * 230.0).clamp(0.0, 255.0) as u8;
                        let stroke_w = (sq_size * 0.11 * (1.0 - 0.65 * k)).max(1.5);
                        painter.circle_stroke(
                            sr.center(),
                            burst_r,
                            Stroke::new(stroke_w, Color32::from_rgba_unmultiplied(0xF4, 0x3F, 0x5E, alpha)),
                        );
                        painter.circle_filled(
                            sr.center(),
                            sq_size * (0.20 + 0.55 * k),
                            Color32::from_rgba_unmultiplied(0xE2, 0x21, 0x1C, (alpha as f32 * 0.35) as u8),
                        );
                    }
                }
                let pop_t = state
                    .mate_started_at
                    .map(|s| {
                        let e = now.saturating_duration_since(s).as_secs_f32() * 1000.0;
                        if e < BADGE_POP_MS {
                            anim_active = true;
                            cubic_ease_out(e / BADGE_POP_MS)
                        } else {
                            1.0
                        }
                    })
                    .unwrap_or(1.0);
                let center = Pos2::new(sr.right() - sq_size * 0.14, sr.top() + sq_size * 0.14);
                let r = (badge_radius * pop_t).max(1.0);
                fg_painter.circle(
                    center,
                    r,
                    Color32::from_rgb(0xF4, 0x3F, 0x5E),
                    Stroke::new(1.5, Color32::from_rgb(0x0D, 0x11, 0x17)),
                );
                if r >= 5.0 {
                    fg_painter.text(
                        center,
                        Align2::CENTER_CENTER,
                        "#",
                        FontId::proportional((r * 1.15).max(9.0)),
                        Color32::WHITE,
                    );
                }
            }

            // 5b. expanding pill toast ("OUT OF BOOK" or "YOU WIN!")
            let mut toast_sq: Option<Square> = None;
            if let Some(toast) = state.pill_toast {
                let delay_ms = if state.active_glides.is_empty() { 0.0 } else { PIECE_GLIDE_MS * 0.65 };
                let raw_elapsed = now.saturating_duration_since(toast.started_at).as_secs_f32() * 1000.0;
                let elapsed = (raw_elapsed - delay_ms).max(0.0);
                let hold_ms = match toast.kind {
                    PillToastKind::OutOfBook => OUT_OF_BOOK_HOLD_MS,
                    PillToastKind::YouWin => YOU_WIN_HOLD_MS,
                };
                let (phase, expand) =
                    pill_expand_state(elapsed, PILL_EXPAND_MS, hold_ms, PILL_COLLAPSE_MS);
                let pop_scale = if raw_elapsed < delay_ms {
                    anim_active = true;
                    0.0
                } else if elapsed < BADGE_POP_MS {
                    anim_active = true;
                    cubic_ease_out(elapsed / BADGE_POP_MS)
                } else {
                    1.0
                };
                if phase != PillPhase::Settled {
                    anim_active = true;
                }
                if pop_scale > 0.01 {
                    let sr = sq_to_screen(toast.square, rect, sq_size, props.orientation);
                    let center = Pos2::new(sr.right() - sq_size * 0.14, sr.top() + sq_size * 0.14);
                    paint_expanding_pill_toast(
                        fg_painter,
                        center,
                        badge_radius,
                        toast.kind,
                        pop_scale,
                        expand,
                    );
                }
                toast_sq = Some(toast.square);
            }

            // 5c. regular move-quality badge circle (quick scale-in ~120ms when move lands)
            if let Some((badge_sq, cls)) = props.grade_badge {
                let covered_by_toast = toast_sq == Some(badge_sq);
                let covered_by_mate = mated_king_sq == Some(badge_sq);
                if !props.is_exploring && !covered_by_toast && !covered_by_mate {
                    let delay_ms = if state.glide_started_at.is_some() {
                        PIECE_GLIDE_MS * 0.72
                    } else {
                        0.0
                    };
                    let pop_scale = state
                        .badge_started_at
                        .map(|s| {
                            let raw = now.saturating_duration_since(s).as_secs_f32() * 1000.0;
                            if raw < delay_ms {
                                anim_active = true;
                                0.0
                            } else {
                                let e = raw - delay_ms;
                                if e < BADGE_POP_MS {
                                    anim_active = true;
                                    cubic_ease_out(e / BADGE_POP_MS)
                                } else {
                                    1.0
                                }
                            }
                        })
                        .unwrap_or(1.0);
                    if pop_scale > 0.01 {
                        let sr = sq_to_screen(badge_sq, rect, sq_size, props.orientation);
                        let meta = grade_meta(cls);
                        let center = Pos2::new(sr.right() - sq_size * 0.14, sr.top() + sq_size * 0.14);
                        let r = (badge_radius * pop_scale).max(1.0);
                        fg_painter.circle(
                            center,
                            r,
                            meta.color,
                            Stroke::new(1.5, Color32::from_rgb(0x0D, 0x11, 0x17)),
                        );
                        if r >= 5.0 {
                            fg_painter.text(
                                center,
                                Align2::CENTER_CENTER,
                                meta.glyph,
                                FontId::proportional((r * 1.05).max(9.0)),
                                Color32::from_rgb(0x0D, 0x11, 0x17),
                            );
                        }
                    }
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

            if anim_active {
                ui.ctx().request_repaint();
            }

            painter.rect_stroke(
                rect,
                CornerRadius::same(2),
                Stroke::new(1.0, pal.hairline),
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
                                egui::RichText::new("Pause").color(pal.text_primary).strong(),
                            )
                            .fill(pal.accent_soft)
                            .stroke(Stroke::NONE)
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

pub fn purple_arrow_color() -> Color32 {
    Color32::from_rgba_unmultiplied(0xA8, 0x55, 0xF7, 200)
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

/// Determines board orientation so the configured user always sits at the bottom.
/// Matches case-insensitively against configured usernames (Chess.com / Lichess).
/// Falls back to White if neither player matches or both match.
pub fn board_orientation_for_game(
    white_player: &str,
    black_player: &str,
    usernames: &[&str],
) -> Color {
    let w = white_player.trim();
    let b = black_player.trim();
    for raw in usernames {
        let u = raw.trim();
        if u.is_empty() {
            continue;
        }
        let is_white = w.eq_ignore_ascii_case(u);
        let is_black = b.eq_ignore_ascii_case(u);
        if is_black && !is_white {
            return Color::Black;
        }
        if is_white {
            return Color::White;
        }
    }
    Color::White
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

    #[test]
    fn cubic_ease_out_bounds_and_lerp_interpolation() {
        assert_eq!(cubic_ease_out(-0.5), 0.0);
        assert_eq!(cubic_ease_out(0.0), 0.0);
        assert!((cubic_ease_out(0.5) - 0.875).abs() < 1e-5);
        assert_eq!(cubic_ease_out(1.0), 1.0);
        assert_eq!(cubic_ease_out(2.0), 1.0);

        let a = Pos2::new(10.0, 20.0);
        let b = Pos2::new(110.0, 220.0);
        assert_eq!(lerp_pos_eased(a, b, 0.0), a);
        assert_eq!(lerp_pos_eased(a, b, 1.0), b);
        let mid = lerp_pos_eased(a, b, 0.5);
        assert!((mid.x - 97.5).abs() < 1e-4);
        assert!((mid.y - 195.0).abs() < 1e-4);
    }

    #[test]
    fn castling_produces_simultaneous_king_and_rook_glides() {
        let before =
            parse_fen("r1bqk2r/pppp1ppp/2n2n2/2b1p3/2B1P3/5N2/PPPP1PPP/RNBQK2R w KQkq - 4 4")
                .unwrap();
        let after =
            parse_fen("r1bqk2r/pppp1ppp/2n2n2/2b1p3/2B1P3/5N2/PPPP1PPP/RNBQ1RK1 b kq - 5 4")
                .unwrap();

        let (glides, cap) = compute_move_glides(&before, &after, Some((Square::E1, Square::G1)));
        assert!(cap.is_none());
        assert_eq!(glides.len(), 2);
        assert!(glides
            .iter()
            .any(|g| g.from == Square::E1 && g.to == Square::G1 && g.piece.role == Role::King));
        assert!(glides
            .iter()
            .any(|g| g.from == Square::H1 && g.to == Square::F1 && g.piece.role == Role::Rook));

        // stepping backward un-castles both pieces cleanly as well
        let (rev_glides, rev_cap) = compute_move_glides(&after, &before, None);
        assert!(rev_cap.is_none());
        assert_eq!(rev_glides.len(), 2);
    }

    #[test]
    fn capture_keeps_victim_underneath_until_landing() {
        let before =
            parse_fen("rnbqkbnr/ppp1pppp/8/3p4/4P3/8/PPPP1PPP/RNBQKBNR w KQkq - 0 2").unwrap();
        let after =
            parse_fen("rnbqkbnr/ppp1pppp/8/3P4/8/8/PPPP1PPP/RNBQKBNR b KQkq - 0 2").unwrap();

        let (glides, cap) = compute_move_glides(&before, &after, Some((Square::E4, Square::D5)));
        assert_eq!(glides.len(), 1);
        assert_eq!(glides[0].from, Square::E4);
        assert_eq!(glides[0].to, Square::D5);
        assert_eq!(
            cap,
            Some((
                Square::D5,
                Piece {
                    color: Color::Black,
                    role: Role::Pawn,
                }
            ))
        );
    }

    #[test]
    fn pill_expand_hold_collapse_and_settled_phases() {
        let (p0, v0) = pill_expand_state(0.0, PILL_EXPAND_MS, OUT_OF_BOOK_HOLD_MS, PILL_COLLAPSE_MS);
        assert_eq!(p0, PillPhase::Expanding);
        assert_eq!(v0, 0.0);

        let (p1, v1) =
            pill_expand_state(PILL_EXPAND_MS * 0.5, PILL_EXPAND_MS, OUT_OF_BOOK_HOLD_MS, PILL_COLLAPSE_MS);
        assert_eq!(p1, PillPhase::Expanding);
        assert!(v1 > 0.5 && v1 < 1.0);

        let (p2, v2) =
            pill_expand_state(PILL_EXPAND_MS + 500.0, PILL_EXPAND_MS, OUT_OF_BOOK_HOLD_MS, PILL_COLLAPSE_MS);
        assert_eq!(p2, PillPhase::Holding);
        assert_eq!(v2, 1.0);

        let (p3, v3) = pill_expand_state(
            PILL_EXPAND_MS + OUT_OF_BOOK_HOLD_MS + PILL_COLLAPSE_MS * 0.5,
            PILL_EXPAND_MS,
            OUT_OF_BOOK_HOLD_MS,
            PILL_COLLAPSE_MS,
        );
        assert_eq!(p3, PillPhase::Collapsing);
        assert!(v3 > 0.0 && v3 < 0.5);

        let (p4, v4) = pill_expand_state(
            PILL_EXPAND_MS + OUT_OF_BOOK_HOLD_MS + PILL_COLLAPSE_MS + 10.0,
            PILL_EXPAND_MS,
            OUT_OF_BOOK_HOLD_MS,
            PILL_COLLAPSE_MS,
        );
        assert_eq!(p4, PillPhase::Settled);
        assert_eq!(v4, 0.0);
    }

    #[test]
    fn board_orientation_puts_user_at_bottom_and_resets_on_match_switch() {
        // user as white
        assert_eq!(
            board_orientation_for_game("PALACI0S", "Blaicher", &["palaci0s", ""]),
            Color::White
        );
        // user as black with mixed casing (reference case)
        assert_eq!(
            board_orientation_for_game("alphakate1", "PALACI0S", &["palaci0s", ""]),
            Color::Black
        );
        // secondary account (lichess) match, case-insensitive with whitespace
        assert_eq!(
            board_orientation_for_game("opponent", "  MyLichessTag ", &["palaci0s", "mylichesstag"]),
            Color::Black
        );
        // third-party / non-matching game falls back to white
        assert_eq!(
            board_orientation_for_game("Carlsen", "Nakamura", &["palaci0s", "mylichesstag"]),
            Color::White
        );
        // both sides match -> white fallback
        assert_eq!(
            board_orientation_for_game("palaci0s", "PALACI0S", &["palaci0s"]),
            Color::White
        );
        // manual flip override resets when another match is loaded
        let mut orient = board_orientation_for_game("alphakate1", "PALACI0S", &["palaci0s"]);
        assert_eq!(orient, Color::Black);
        orient = !orient; // manual flip
        assert_eq!(orient, Color::White);
        orient = board_orientation_for_game("TomerKoron", "PALACI0S", &["palaci0s"]);
        assert_eq!(orient, Color::Black);
    }

    #[test]
    fn eval_bar_target_pct_bounds_and_equality_midpoint() {
        assert!((eval_bar_target_pct(Some(0), None) - 0.5).abs() < 0.005);
        assert!(eval_bar_target_pct(Some(300), None) > 0.7);
        assert!(eval_bar_target_pct(Some(-300), None) < 0.3);
        assert_eq!(eval_bar_target_pct(None, Some(1)), 0.97);
        assert_eq!(eval_bar_target_pct(None, Some(-1)), 0.03);
        assert_eq!(eval_bar_target_pct(Some(99999), None), 0.97);
        assert_eq!(eval_bar_target_pct(Some(-99999), None), 0.03);
    }

    #[test]
    fn knight_arrow_geometry_curves_away_from_straight_chord() {
        assert!(is_knight_delta(Square::G1, Square::F3));
        assert!(is_knight_delta(Square::E4, Square::G5));
        assert!(!is_knight_delta(Square::E2, Square::E4));
        assert!(!is_knight_delta(Square::C1, Square::F4));

        // vertical-long knight hop (g1 -> f3): bends through (from.x, to.y)
        let from = Pos2::new(60.0, 200.0);
        let to = Pos2::new(20.0, 120.0);
        let pts = knight_arrow_points(from, to, 16);
        assert_eq!(pts.len(), 17);
        assert!((pts[0] - from).length() < 0.001);
        assert!((pts[16] - to).length() < 0.001);
        let mid_chord = Pos2::new((from.x + to.x) * 0.5, (from.y + to.y) * 0.5);
        let dist_from_chord = (pts[8] - mid_chord).length();
        assert!(dist_from_chord > 10.0, "expected visible curve bend, got {}", dist_from_chord);

        // horizontal-long hop (e4 -> g5): bends through (to.x, from.y)
        let from_h = Pos2::new(100.0, 100.0);
        let to_h = Pos2::new(180.0, 60.0);
        let pts_h = knight_arrow_points(from_h, to_h, 16);
        assert!(pts_h[8].x > (from_h.x + to_h.x) * 0.5);
        assert!(pts_h[8].y > (from_h.y + to_h.y) * 0.5);
    }
}
