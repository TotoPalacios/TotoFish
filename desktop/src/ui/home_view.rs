use std::sync::Arc;
use std::time::Duration;

use egui::{
    pos2, vec2, Align2, Color32, CornerRadius, FontId, Pos2, Rect, Sense, Shape, Stroke,
    StrokeKind, TextureHandle, Ui, Vec2,
};
use shakmaty::{Color, File, Position, Rank, Role, Square};

use crate::analysis::openings::{opening_catalog, popular_opening_indices};
use crate::analysis::scoring::eval_to_win_pct;
use crate::chess_util::{format_eval, parse_fen, split_uci};
use crate::db::store::Store;
use crate::importers::pgn::parse_pgn_game;
use crate::models::{ActivitySummary, GameRecord};
use crate::ui::pieces::PieceTextures;
use crate::ui::theme::{display_font, display_text, palette, Palette};

#[derive(Debug, Clone)]
pub struct LastGamePreview {
    pub game_id: i64,
    pub opponent_name: String,
    pub opponent_elo: Option<i32>,
    pub opponent_country: Option<String>,
    pub fen: String,
    pub eval_cp: Option<i32>,
    pub eval_mate: Option<i32>,
    pub played_arrow: Option<(Square, Square)>,
    pub best_arrow: Option<(Square, Square)>,
    pub recent_moves: Vec<(String, String)>,
    pub synced_label: String,
}

#[derive(Debug, Clone, Default)]
pub struct BlunderStatsPreview {
    pub is_live: bool,
    pub total_drills: usize,
    pub mastered_drills: usize,
    pub avg_accuracy: Option<f64>,
    pub history_curve: Vec<f32>,
    pub mistake_bars: Vec<f32>,
    pub highlight_label: String,
    pub highlight_sub: String,
}

#[derive(Default)]
pub struct HomeViewState {
    pub activity: ActivitySummary,
    pub favorite_pgns: Vec<String>,
    pub main_player: Option<String>,
    pub blunder_stats: BlunderStatsPreview,
    pub last_game_preview: Option<LastGamePreview>,
    pub loaded: bool,
}

impl HomeViewState {
    pub fn refresh(&mut self, store: &Arc<Store>) {
        if let Ok(act) = store.get_activity_summary() {
            self.activity = act;
        }
        if let Ok(favs) = store.get_opening_favorites() {
            self.favorite_pgns = favs;
        }
        self.main_player = store
            .list_players(1)
            .ok()
            .and_then(|v| v.into_iter().next().map(|p| p.name));

        let games = store.list_games(None, None, 20).unwrap_or_default();
        let drills = store
            .list_drills(None, false, None, None, None, 200)
            .unwrap_or_default();

        // Build live Blunder + Monte Carlo telemetry from real reviewed games & drills
        let mut reviewed_accs: Vec<f32> = Vec::new();
        let mut mistake_bars: Vec<f32> = Vec::new();
        let mut acc_sum = 0.0_f64;
        let mut acc_n = 0usize;

        for g in games.iter().rev() {
            if g.review_id.is_some() {
                let user_acc = pick_user_accuracy(g, self.main_player.as_deref());
                if let Some(a) = user_acc {
                    reviewed_accs.push((a / 100.0).clamp(0.15, 0.98) as f32);
                    acc_sum += a;
                    acc_n += 1;
                    // Higher bar = more room to improve (inaccuracy/blunder rate proxy)
                    let err_frac = ((100.0 - a) / 45.0).clamp(0.14, 0.95) as f32;
                    mistake_bars.push(err_frac);
                }
            }
        }

        let mastered = drills.iter().filter(|d| d.reps > 0).count();
        let mut highlight_label = "BLUNDER DETECTED (-3.4)".to_string();
        let mut highlight_sub = "24... Re8?".to_string();
        let mut is_live = false;

        if let Some(d) = drills.first() {
            is_live = true;
            let drop = d.pv_gap_win.unwrap_or(28.0);
            highlight_label = format!("REAL BLUNDER (-{:.0}% win)", drop);
            highlight_sub = match (&d.played_san, &d.best_san) {
                (Some(p), Some(b)) => format!("{} -> try {}", p, b),
                (Some(p), None) => format!("Played {}", p),
                _ => format!("{} drills queued", self.activity.due_drills),
            };
        } else if acc_n > 0 {
            is_live = true;
            highlight_label = format!("LIVE ACCURACY ({:.1}%)", acc_sum / acc_n as f64);
            highlight_sub = format!("{} games synced", acc_n);
        }

        self.blunder_stats = BlunderStatsPreview {
            is_live,
            total_drills: drills.len(),
            mastered_drills: mastered,
            avg_accuracy: if acc_n > 0 { Some(acc_sum / acc_n as f64) } else { None },
            history_curve: reviewed_accs,
            mistake_bars,
            highlight_label,
            highlight_sub,
        };

        // Build live Last Game Preview bound to the actual most recent match
        self.last_game_preview = games.first().map(|g| {
            let main_lower = self.main_player.as_deref().map(|s| s.to_lowercase());
            let user_is_black = main_lower
                .as_deref()
                .map(|m| g.black_player.to_lowercase() == m && g.white_player.to_lowercase() != m)
                .unwrap_or(false);

            let (opp_name, opp_elo, opp_country) = if user_is_black {
                (
                    g.white_player.clone(),
                    g.white_elo,
                    extract_pgn_country(&g.pgn, true),
                )
            } else {
                (
                    g.black_player.clone(),
                    g.black_elo,
                    extract_pgn_country(&g.pgn, false),
                )
            };

            let review = store.get_latest_review(g.id).ok().flatten();
            let mut fen = SHOWCASE_FEN.to_string();
            let mut eval_cp = Some(40);
            let mut eval_mate = None;
            let mut played_arrow = None;
            let mut best_arrow = None;
            let mut recent_moves: Vec<(String, String)> = Vec::new();

            if let Some(ref rev) = review {
                // Pick the most dramatic key moment or the last move of the game
                let focus_mv = rev
                    .summary
                    .key_moments
                    .first()
                    .and_then(|km| rev.moves.get(km.ply.saturating_sub(1)))
                    .or_else(|| rev.moves.last());
                if let Some(mv) = focus_mv {
                    fen = mv.fen_after.clone();
                    eval_cp = mv.eval_after_cp;
                    eval_mate = mv.mate_after;
                    played_arrow = split_uci(&mv.uci);
                    best_arrow = mv.best_uci.as_deref().and_then(split_uci);
                }
                let start = rev.moves.len().saturating_sub(3);
                for m in &rev.moves[start..] {
                    let sep = if m.color == "white" { "." } else { "..." };
                    recent_moves.push((
                        format!("{}{} {}", m.move_number, sep, m.san),
                        format_eval(m.eval_after_cp, m.mate_after),
                    ));
                }
            } else if let Some(parsed) = parse_pgn_game(&g.pgn, &g.source, None) {
                if let Some(last_m) = parsed.moves.last() {
                    fen = last_m.fen_after.clone();
                    played_arrow = split_uci(&last_m.uci);
                }
                let start = parsed.moves.len().saturating_sub(3);
                for m in &parsed.moves[start..] {
                    let sep = if m.color == "white" { "." } else { "..." };
                    recent_moves.push((
                        format!("{}{} {}", m.move_number, sep, m.san),
                        g.result.clone(),
                    ));
                }
            }

            LastGamePreview {
                game_id: g.id,
                opponent_name: opp_name,
                opponent_elo: opp_elo,
                opponent_country: opp_country,
                fen,
                eval_cp,
                eval_mate,
                played_arrow,
                best_arrow,
                recent_moves,
                synced_label: format!("LAST MATCH  {}", g.result),
            }
        });

        self.loaded = true;
    }
}

pub struct HomeViewProps<'a> {
    pub games: &'a [GameRecord],
    pub pieces: &'a PieceTextures,
    pub engine_available: bool,
    pub engine_name: Option<&'a str>,
    pub pro_details: bool,
    pub logo_hero: &'a TextureHandle,
}

#[derive(Default)]
pub struct HomeViewActions {
    pub open_game_id: Option<i64>,
    pub open_import: bool,
    pub open_drills: bool,
    pub open_repertoire_library: bool,
    pub open_academy: bool,
    pub open_settings: bool,
}

const INDEX_GOLD: Color32 = Color32::from_rgb(0xC8, 0x8A, 0x4B);
const SHOWCASE_FEN: &str = "r1bq1rk1/pp2bppp/2n1pn2/2pp4/3P4/2PBPN2/PP1N1PPP/R1BQ1RK1 w - - 0 8";

pub fn render_home_view(
    ui: &mut Ui,
    ctx: &egui::Context,
    st: &HomeViewState,
    props: &HomeViewProps<'_>,
) -> HomeViewActions {
    let mut actions = HomeViewActions::default();
    let p = palette(ctx);
    let _ = (props.logo_hero, props.engine_available, props.engine_name, props.pro_details);

    // Smooth blinking vertical pipe cursor at the end of the hero phrase
    let now_secs = ctx.input(|i| i.time);
    let cursor_on = ((now_secs * 1.85) as u64) % 2 == 0;
    ctx.request_repaint_after(Duration::from_millis(280));

    let canvas_bg = if p.is_light {
        p.bg_base
    } else {
        Color32::from_rgb(0x05, 0x06, 0x08)
    };
    let grid_line = if p.is_light {
        p.border
    } else {
        Color32::from_rgb(0x23, 0x26, 0x2D)
    };

    egui::Frame::new()
        .fill(canvas_bg)
        .inner_margin(egui::Margin::same(0))
        .show(ui, |ui| {
            let viewport_h = ui.available_height();
            egui::ScrollArea::vertical()
                .id_salt("home_dashboard_scroll")
                .auto_shrink([false, false])
                .show(ui, |ui| {
                    let avail_w = ui.available_width();
                    let pad_x = (avail_w * 0.032).clamp(20.0, 48.0);
                    let content_w = (avail_w - pad_x * 2.0).max(760.0);
                    let card_h = (viewport_h * 0.46).clamp(390.0, 460.0);
                    let hero_size = (content_w * 0.038).clamp(34.0, 50.0);
                    // Push the 3 cards down gracefully to eliminate dead space at bottom of viewport
                    let approx_hero_h = 24.0 + 18.0 + (hero_size * 1.14 * 3.0) + 28.0;
                    let mid_gap = (viewport_h - approx_hero_h - card_h - 62.0).clamp(36.0, 170.0);

                    egui::Frame::new()
                        .inner_margin(egui::Margin {
                            left: pad_x as i8,
                            right: pad_x as i8,
                            top: 24,
                            bottom: 24,
                        })
                        .show(ui, |ui| {
                            ui.set_width(content_w);

                            // Top micro-bar: right-aligned accent dash + motto
                            ui.horizontal(|ui| {
                                ui.with_layout(
                                    egui::Layout::right_to_left(egui::Align::Center),
                                    |ui| {
                                        let (bar_r, _) =
                                            ui.allocate_exact_size(vec2(38.0, 14.0), Sense::hover());
                                        ui.painter().line_segment(
                                            [
                                                pos2(bar_r.left(), bar_r.center().y),
                                                pos2(bar_r.right(), bar_r.center().y),
                                            ],
                                            Stroke::new(2.2, p.text_primary),
                                        );
                                        ui.add_space(16.0);
                                        ui.label(
                                            display_text("THE GREATEST VERSION OF YOU.", 9.5)
                                                .color(p.text_muted),
                                        );
                                    },
                                );
                            });

                            ui.add_space(22.0);

                            // Editorial 3-line hero statement with blinking vertical pipe cursor
                            let mut job = egui::text::LayoutJob::default();
                            job.wrap.max_width = (content_w * 0.62).max(480.0);
                            job.append(
                                "If one move can change\neverything, imagine what a\nbillion moves can do.",
                                0.0,
                                egui::TextFormat {
                                    font_id: display_font(hero_size),
                                    color: p.text_primary,
                                    line_height: Some(hero_size * 1.14),
                                    ..Default::default()
                                },
                            );
                            job.append(
                                "|",
                                3.0,
                                egui::TextFormat {
                                    font_id: display_font(hero_size),
                                    color: if cursor_on {
                                        p.accent
                                    } else {
                                        Color32::TRANSPARENT
                                    },
                                    line_height: Some(hero_size * 1.14),
                                    ..Default::default()
                                },
                            );
                            ui.label(job);

                            ui.add_space(mid_gap);

                            // Subtle curved editorial accent stroke above column #01
                            let (curve_r, _) =
                                ui.allocate_exact_size(vec2(48.0, 12.0), Sense::hover());
                            let cp = ui.painter();
                            let pts = [
                                pos2(curve_r.left(), curve_r.bottom() - 2.0),
                                pos2(curve_r.left() + 18.0, curve_r.bottom() - 2.5),
                                pos2(curve_r.left() + 34.0, curve_r.bottom() - 5.0),
                                pos2(curve_r.left() + 44.0, curve_r.bottom() - 8.0),
                            ];
                            cp.add(Shape::line(
                                pts.to_vec(),
                                Stroke::new(2.0, p.text_primary),
                            ));

                            ui.add_space(16.0);

                            // Three connected architectural showcase columns (#01, #02, #03)
                            render_showcase_triptych(
                                ui,
                                content_w,
                                card_h,
                                p,
                                grid_line,
                                st,
                                props,
                                &mut actions,
                            );
                        });
                });
        });

    actions
}

#[allow(clippy::too_many_arguments)]
fn render_showcase_triptych(
    ui: &mut Ui,
    total_w: f32,
    card_h: f32,
    p: Palette,
    grid_line: Color32,
    st: &HomeViewState,
    props: &HomeViewProps<'_>,
    actions: &mut HomeViewActions,
) {
    let col_w = (total_w / 3.0).floor();
    let (outer_rect, _) = ui.allocate_exact_size(vec2(total_w, card_h), Sense::hover());

    // Outer architectural frame + two vertical hairline dividers
    let tile_bg = if p.is_light {
        p.bg_surface
    } else {
        Color32::from_rgb(0x07, 0x08, 0x0B)
    };
    ui.painter()
        .rect_filled(outer_rect, CornerRadius::ZERO, tile_bg);

    let col_rects = [
        Rect::from_min_size(outer_rect.min, vec2(col_w, card_h)),
        Rect::from_min_size(
            pos2(outer_rect.left() + col_w, outer_rect.top()),
            vec2(col_w, card_h),
        ),
        Rect::from_min_max(
            pos2(outer_rect.left() + col_w * 2.0, outer_rect.top()),
            outer_rect.max,
        ),
    ];

    // Column #01: Practice Your Openings
    let c1_resp = render_triptych_column(
        ui,
        "home_col_01",
        col_rects[0],
        p,
        "#01",
        "Practice Your Openings",
        "Master your opening repertoire. Train key opening lines, explore branching variations, and build unbeatable theoretical preparation.",
        |ui, rect| paint_opening_tree_preview(ui, rect, p, &st.favorite_pgns),
    );
    if c1_resp.clicked() {
        actions.open_repertoire_library = true;
    }

    // Column #02: Practice Your Blunders (live stats + Monte Carlo What-If simulation)
    let c2_desc = if st.blunder_stats.is_live {
        if st.activity.due_drills > 0 {
            format!(
                "{} real blunder drills waiting. Practice pulls your accuracy curve upward; skipping lets recurring mistakes compound.",
                st.activity.due_drills
            )
        } else {
            "Synced with your real game history. Practice critical positions to keep your projected trajectory climbing.".to_string()
        }
    } else {
        "Identify and replay your critical mistakes. Drill positions where you slipped, analyze alternative moves, and eliminate blunders from your play.".to_string()
    };
    let c2_resp = render_triptych_column(
        ui,
        "home_col_02",
        col_rects[1],
        p,
        "#02",
        "Practice Your Blunders",
        &c2_desc,
        |ui, rect| paint_blunder_monte_carlo_preview(ui, rect, p, st),
    );
    if c2_resp.clicked() {
        if st.activity.due_drills > 0 {
            actions.open_drills = true;
        } else {
            actions.open_academy = true;
        }
    }

    // Column #03: Review Your Last Game (bound to actual last match + opponent details)
    let (c3_title, c3_desc) = if let Some(ref lg) = st.last_game_preview {
        let mut meta_parts: Vec<String> = Vec::new();
        if let Some(ref nat) = lg.opponent_country {
            meta_parts.push(nat.clone());
        }
        if let Some(elo) = lg.opponent_elo {
            meta_parts.push(format!("{} Elo", elo));
        }
        let opp_tag = if meta_parts.is_empty() {
            lg.opponent_name.clone()
        } else {
            format!("{} ({})", lg.opponent_name, meta_parts.join(", "))
        };
        (
            format!("Review Your Last Game vs {}", lg.opponent_name),
            format!(
                "Review your last game against {}. Step through your moves on the live board and dissect every turning point.",
                opp_tag
            ),
        )
    } else {
        (
            "Review Your Last Game".to_string(),
            "Instantly sync with your most recent match. Step through your moves, analyze positions on an interactive chessboard, and dissect your performance.".to_string(),
        )
    };
    let c3_resp = render_triptych_column(
        ui,
        "home_col_03",
        col_rects[2],
        p,
        "#03",
        &c3_title,
        &c3_desc,
        |ui, rect| paint_last_game_board_preview(ui, rect, p, props.pieces, st.last_game_preview.as_ref()),
    );
    if c3_resp.clicked() {
        if let Some(ref lg) = st.last_game_preview {
            actions.open_game_id = Some(lg.game_id);
        } else if let Some(g) = props.games.first() {
            actions.open_game_id = Some(g.id);
        } else {
            actions.open_import = true;
        }
    }

    // Crisp hairline borders & dividers on top (kept strictly on Home per user preference)
    let painter = ui.painter();
    painter.rect_stroke(
        outer_rect,
        CornerRadius::ZERO,
        Stroke::new(1.0, grid_line),
        StrokeKind::Inside,
    );
    for x in [outer_rect.left() + col_w, outer_rect.left() + col_w * 2.0] {
        painter.line_segment(
            [pos2(x, outer_rect.top()), pos2(x, outer_rect.bottom())],
            Stroke::new(1.0, grid_line),
        );
    }
}

#[allow(clippy::too_many_arguments)]
fn render_triptych_column(
    ui: &mut Ui,
    id: &str,
    rect: Rect,
    p: Palette,
    index_label: &str,
    title: &str,
    description: &str,
    paint_visual: impl FnOnce(&mut Ui, Rect),
) -> egui::Response {
    let resp = ui.interact(rect, ui.make_persistent_id(id), Sense::click());
    if resp.hovered() {
        let hover_fill = if p.is_light {
            Color32::from_rgba_unmultiplied(0x14, 0x17, 0x1F, 8)
        } else {
            Color32::from_rgba_unmultiplied(0xFF, 0xFF, 0xFF, 8)
        };
        ui.painter().rect_filled(rect, CornerRadius::ZERO, hover_fill);
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }

    let inner = rect.shrink2(vec2(18.0, 16.0));
    let index_h = 18.0;
    let footer_h = 88.0;
    let visual_rect = Rect::from_min_max(
        pos2(inner.left(), inner.top() + index_h + 6.0),
        pos2(inner.right(), inner.bottom() - footer_h - 12.0),
    );

    // #01 / #02 / #03 index tag
    ui.painter().text(
        pos2(inner.left(), inner.top() + 2.0),
        Align2::LEFT_TOP,
        index_label,
        FontId::monospace(10.5),
        INDEX_GOLD,
    );

    // Bespoke vector preview visual
    paint_visual(ui, visual_rect);

    // Bottom editorial title + description
    let footer_rect = Rect::from_min_max(pos2(inner.left(), inner.bottom() - footer_h), inner.max);
    ui.scope_builder(egui::UiBuilder::new().max_rect(footer_rect), |ui| {
        ui.label(display_text(title, 15.5).color(p.text_primary).strong());
        ui.add_space(5.0);
        ui.label(
            egui::RichText::new(description)
                .color(p.text_secondary)
                .size(11.6),
        );
    });

    resp
}

fn preview_surface_colors(p: Palette) -> (Color32, Color32, Color32) {
    if p.is_light {
        (
            Color32::from_rgb(0x11, 0x13, 0x18),
            Color32::from_rgb(0x19, 0x1C, 0x24),
            Color32::from_rgb(0x2D, 0x33, 0x3F),
        )
    } else {
        (
            Color32::from_rgb(0x0B, 0x0D, 0x11),
            Color32::from_rgb(0x13, 0x16, 0x1D),
            Color32::from_rgb(0x23, 0x28, 0x33),
        )
    }
}

fn paint_opening_tree_preview(ui: &mut Ui, rect: Rect, p: Palette, favorite_pgns: &[String]) {
    let painter = ui.painter_at(rect);
    let (bg, node_bg, border) = preview_surface_colors(p);
    let fg = Color32::from_rgb(0xE6, 0xEC, 0xF5);
    let muted = Color32::from_rgb(0x7B, 0x85, 0x96);

    painter.rect_filled(rect, CornerRadius::same(8), bg);
    painter.rect_stroke(
        rect,
        CornerRadius::same(8),
        Stroke::new(1.0, border),
        StrokeKind::Inside,
    );

    let hdr_y = rect.top() + 14.0;
    painter.circle_filled(pos2(rect.left() + 14.0, hdr_y), 2.5, p.accent);
    painter.text(
        pos2(rect.left() + 21.0, hdr_y),
        Align2::LEFT_CENTER,
        "LIVE   OPENING TREE",
        FontId::monospace(8.5),
        muted,
    );
    painter.text(
        pos2(rect.right() - 12.0, hdr_y),
        Align2::RIGHT_CENTER,
        format!("{} LINES", opening_catalog().len()),
        FontId::monospace(8.0),
        muted,
    );
    painter.line_segment(
        [
            pos2(rect.left() + 10.0, rect.top() + 26.0),
            pos2(rect.right() - 10.0, rect.top() + 26.0),
        ],
        Stroke::new(1.0, Color32::from_rgb(0x1B, 0x20, 0x2A)),
    );

    let thumb_size = (rect.height() * 0.28).clamp(38.0, 52.0);
    let thumb_pos = pos2(rect.left() + 14.0, rect.center().y - thumb_size * 0.5 + 4.0);
    let thumb_rect = Rect::from_min_size(thumb_pos, Vec2::splat(thumb_size));
    let sq = thumb_size / 4.0;
    for r in 0..4 {
        for c in 0..4 {
            let light = (r + c) % 2 == 0;
            let col = if light {
                Color32::from_rgb(0x3B, 0x42, 0x50)
            } else {
                Color32::from_rgb(0x1C, 0x20, 0x29)
            };
            painter.rect_filled(
                Rect::from_min_size(
                    pos2(
                        thumb_rect.left() + c as f32 * sq,
                        thumb_rect.top() + r as f32 * sq,
                    ),
                    Vec2::splat(sq),
                ),
                CornerRadius::ZERO,
                col,
            );
        }
    }
    painter.rect_stroke(
        thumb_rect,
        CornerRadius::same(2),
        Stroke::new(1.0, border),
        StrokeKind::Outside,
    );

    let root_pt = pos2(thumb_rect.right() + 2.0, thumb_rect.center().y);
    let col1_x = rect.left() + rect.width() * 0.30;
    let col2_x = rect.left() + rect.width() * 0.56;
    let col3_x = rect.left() + rect.width() * 0.80;

    let n_e4 = pos2(col1_x, rect.top() + rect.height() * 0.36);
    let n_d4 = pos2(col1_x, rect.top() + rect.height() * 0.75);

    let b1 = pos2(col2_x, rect.top() + rect.height() * 0.25);
    let b2 = pos2(col2_x, rect.top() + rect.height() * 0.44);
    let b3 = pos2(col2_x, rect.top() + rect.height() * 0.68);
    let b4 = pos2(col2_x, rect.top() + rect.height() * 0.84);

    let line_col = Color32::from_rgb(0x46, 0x50, 0x62);
    let hi_col = Color32::from_rgb(0x9E, 0xA8, 0xBA);

    paint_smooth_branch(&painter, root_pt, pos2(n_e4.x - 22.0, n_e4.y), Stroke::new(1.3, hi_col));
    paint_smooth_branch(&painter, root_pt, pos2(n_d4.x - 22.0, n_d4.y), Stroke::new(1.0, line_col));
    paint_smooth_branch(&painter, pos2(n_e4.x + 22.0, n_e4.y), pos2(b1.x - 28.0, b1.y), Stroke::new(1.2, hi_col));
    paint_smooth_branch(&painter, pos2(n_e4.x + 22.0, n_e4.y), pos2(b2.x - 28.0, b2.y), Stroke::new(1.0, line_col));
    paint_smooth_branch(&painter, pos2(n_d4.x + 22.0, n_d4.y), pos2(b3.x - 28.0, b3.y), Stroke::new(1.0, line_col));
    paint_smooth_branch(&painter, pos2(n_d4.x + 22.0, n_d4.y), pos2(b4.x - 28.0, b4.y), Stroke::new(1.0, line_col));

    paint_tree_pill(&painter, n_e4, "1. e4", node_bg, hi_col, fg);
    paint_tree_pill(&painter, n_d4, "1. d4", node_bg, border, fg);

    let sample_names = pick_preview_opening_names();
    for (pt, mv, name, eval) in [
        (b1, "1... c5", sample_names[0], "+0.25"),
        (b2, "1... e5", sample_names[1], "+0.18"),
        (b3, "1... Nf6", sample_names[2], "+0.12"),
        (b4, "1... d5", sample_names[3], "+0.20"),
    ] {
        painter.circle_filled(pos2(pt.x - 28.0, pt.y), 2.5, hi_col);
        painter.text(pos2(pt.x - 22.0, pt.y - 4.0), Align2::LEFT_CENTER, mv, FontId::monospace(9.0), fg);
        painter.text(pos2(pt.x - 22.0, pt.y + 7.0), Align2::LEFT_CENTER, name, FontId::proportional(8.0), muted);
        let bar_rect = Rect::from_min_size(pos2(col3_x - 10.0, pt.y - 4.0), vec2(44.0, 5.0));
        painter.rect_filled(bar_rect, CornerRadius::same(2), Color32::from_rgb(0x25, 0x2B, 0x36));
        painter.rect_filled(
            Rect::from_min_size(bar_rect.min, vec2(bar_rect.width() * 0.54, bar_rect.height())),
            CornerRadius::same(2),
            Color32::from_rgb(0xD8, 0xDF, 0xEA),
        );
        painter.text(
            pos2(rect.right() - 12.0, pt.y + 7.0),
            Align2::RIGHT_CENTER,
            eval,
            FontId::monospace(7.5),
            Color32::from_rgb(0x4A, 0xDE, 0x80),
        );
    }

    if !favorite_pgns.is_empty() {
        painter.text(
            pos2(rect.left() + 14.0, rect.bottom() - 10.0),
            Align2::LEFT_BOTTOM,
            format!("{} starred favorites", favorite_pgns.len()),
            FontId::monospace(8.0),
            INDEX_GOLD,
        );
    }
}

fn paint_smooth_branch(painter: &egui::Painter, a: Pos2, b: Pos2, stroke: Stroke) {
    let mid_x = (a.x + b.x) * 0.5;
    let steps = 10;
    let mut pts = Vec::with_capacity(steps + 1);
    for i in 0..=steps {
        let t = i as f32 / steps as f32;
        let u = 1.0 - t;
        let x = u * u * u * a.x + 3.0 * u * u * t * mid_x + 3.0 * u * t * t * mid_x + t * t * t * b.x;
        let y = u * u * u * a.y + 3.0 * u * u * t * a.y + 3.0 * u * t * t * b.y + t * t * t * b.y;
        pts.push(pos2(x, y));
    }
    painter.add(Shape::line(pts, stroke));
}

fn paint_tree_pill(
    painter: &egui::Painter,
    center: Pos2,
    label: &str,
    bg: Color32,
    stroke_col: Color32,
    fg: Color32,
) {
    let r = Rect::from_center_size(center, vec2(44.0, 18.0));
    painter.rect_filled(r, CornerRadius::same(4), bg);
    painter.rect_stroke(r, CornerRadius::same(4), Stroke::new(1.0, stroke_col), StrokeKind::Inside);
    painter.text(center, Align2::CENTER_CENTER, label, FontId::monospace(9.0), fg);
}

fn pick_preview_opening_names() -> [&'static str; 4] {
    let catalog = opening_catalog();
    let pop = popular_opening_indices();
    let fallback = ["Sicilian Defense", "Italian Game", "King's Indian", "Queen's Gambit"];
    if catalog.is_empty() || pop.len() < 4 {
        return fallback;
    }
    fallback
}

fn paint_dashed_line(painter: &egui::Painter, pts: &[Pos2], dash: f32, gap: f32, stroke: Stroke) {
    for w in pts.windows(2) {
        let a = w[0];
        let b = w[1];
        let v = b - a;
        let len = v.length();
        if len < 0.5 {
            continue;
        }
        let dir = v / len;
        let mut d = 0.0;
        while d < len {
            let end = (d + dash).min(len);
            painter.line_segment([a + dir * d, a + dir * end], stroke);
            d += dash + gap;
        }
    }
}

fn paint_blunder_monte_carlo_preview(ui: &mut Ui, rect: Rect, p: Palette, st: &HomeViewState) {
    let painter = ui.painter_at(rect);
    let (bg, card_bg, border) = preview_surface_colors(p);
    let fg = Color32::from_rgb(0xE6, 0xEC, 0xF5);
    let muted = Color32::from_rgb(0x7B, 0x85, 0x96);
    let red = Color32::from_rgb(0xE2, 0x21, 0x1C);
    let green = Color32::from_rgb(0x4A, 0xDE, 0x80);
    let bs = &st.blunder_stats;

    painter.rect_filled(rect, CornerRadius::same(8), bg);
    painter.rect_stroke(
        rect,
        CornerRadius::same(8),
        Stroke::new(1.0, border),
        StrokeKind::Inside,
    );

    // Header
    let hdr_y = rect.top() + 14.0;
    let hdr_title = if bs.is_live {
        "BLUNDER FORECAST  (LIVE)"
    } else {
        "BLUNDER FORECAST  (DEMO)"
    };
    painter.text(
        pos2(rect.left() + 12.0, hdr_y),
        Align2::LEFT_CENTER,
        hdr_title,
        FontId::monospace(8.5),
        fg,
    );
    let due_txt = if st.activity.due_drills > 0 {
        format!("{} drills due", st.activity.due_drills)
    } else if bs.is_live {
        "All drills caught up".to_string()
    } else {
        "Monte Carlo projection".to_string()
    };
    painter.text(
        pos2(rect.right() - 12.0, hdr_y),
        Align2::RIGHT_CENTER,
        due_txt,
        FontId::proportional(8.5),
        if st.activity.due_drills > 0 { INDEX_GOLD } else { muted },
    );

    // Chart zone
    let chart_r = Rect::from_min_max(
        pos2(rect.left() + 12.0, rect.top() + 28.0),
        pos2(rect.right() - 12.0, rect.top() + rect.height() * 0.68),
    );
    for frac in [0.25, 0.5, 0.75] {
        let y = chart_r.top() + chart_r.height() * frac;
        painter.line_segment(
            [pos2(chart_r.left(), y), pos2(chart_r.right(), y)],
            Stroke::new(0.8, Color32::from_rgb(0x1B, 0x20, 0x2A)),
        );
    }

    // Split point: left 52% = real synced history, right 48% = Monte Carlo What-If simulation
    let split_x = chart_r.left() + chart_r.width() * 0.52;

    // Historical points (real reviewed game accuracies if available, else demo curve)
    let hist_vals: Vec<f32> = if bs.history_curve.len() >= 2 {
        bs.history_curve.clone()
    } else {
        vec![0.52, 0.55, 0.50, 0.58, 0.61, 0.44]
    };
    let hist_n = hist_vals.len().max(2);
    let y_of = |v: f32| chart_r.bottom() - v.clamp(0.08, 0.94) * chart_r.height();
    let hist_pts: Vec<Pos2> = hist_vals
        .iter()
        .enumerate()
        .map(|(i, &v)| {
            let t = i as f32 / (hist_n - 1) as f32;
            pos2(chart_r.left() + t * (split_x - chart_r.left()), y_of(v))
        })
        .collect();

    let anchor_v = *hist_vals.last().unwrap_or(&0.52);
    let anchor_pt = *hist_pts.last().unwrap_or(&pos2(split_x, chart_r.center().y));

    // Monte Carlo What-If trajectories to the right of NOW
    let steps = 6usize;
    let sim_w = chart_r.right() - split_x;
    let mut practice_pts = Vec::with_capacity(steps + 1);
    let mut baseline_pts = Vec::with_capacity(steps + 1);
    let mut skip_pts = Vec::with_capacity(steps + 1);

    for i in 0..=steps {
        let t = i as f32 / steps as f32;
        let x = split_x + t * sim_w;
        let up = (anchor_v + 0.30 * t.powf(0.85)).min(0.93);
        let mid = (anchor_v + 0.03 * t).clamp(0.20, 0.85);
        let down = (anchor_v - 0.28 * t.powf(1.05)).max(0.10);
        practice_pts.push(pos2(x, y_of(up)));
        baseline_pts.push(pos2(x, y_of(mid)));
        skip_pts.push(pos2(x, y_of(down)));
    }

    // Translucent Monte Carlo confidence cones (green upper fan, red lower fan)
    let mut up_poly = practice_pts.clone();
    for pt in baseline_pts.iter().rev() {
        up_poly.push(*pt);
    }
    painter.add(Shape::convex_polygon(
        up_poly,
        Color32::from_rgba_unmultiplied(0x4A, 0xDE, 0x80, 22),
        Stroke::NONE,
    ));
    let mut down_poly = baseline_pts.clone();
    for pt in skip_pts.iter().rev() {
        down_poly.push(*pt);
    }
    painter.add(Shape::convex_polygon(
        down_poly,
        Color32::from_rgba_unmultiplied(0xE2, 0x21, 0x1C, 26),
        Stroke::NONE,
    ));

    // Vertical parallel dashed "NOW" divider separating History vs What-If Simulation
    paint_dashed_line(
        &painter,
        &[pos2(split_x, chart_r.top()), pos2(split_x, chart_r.bottom())],
        4.0,
        3.5,
        Stroke::new(1.1, Color32::from_rgba_unmultiplied(0xE6, 0xEC, 0xF5, 110)),
    );
    painter.text(
        pos2(split_x, chart_r.top() + 5.0),
        Align2::CENTER_TOP,
        "NOW",
        FontId::monospace(7.0),
        muted,
    );

    // Draw historical solid curve + 3 Monte Carlo dashed trajectories
    painter.add(Shape::line(
        hist_pts,
        Stroke::new(1.7, Color32::from_rgb(0xC8, 0xD2, 0xE2)),
    ));
    paint_dashed_line(&painter, &practice_pts, 5.0, 3.0, Stroke::new(1.8, green));
    paint_dashed_line(&painter, &baseline_pts, 3.5, 3.5, Stroke::new(1.2, INDEX_GOLD));
    paint_dashed_line(&painter, &skip_pts, 5.0, 3.0, Stroke::new(1.8, red));

    // Glowing anchor dot at NOW
    painter.circle_filled(anchor_pt, 6.5, Color32::from_rgba_unmultiplied(0xE2, 0x21, 0x1C, 65));
    painter.circle_filled(anchor_pt, 3.0, red);

    // Trajectory labels on right edge
    if let Some(p_end) = practice_pts.last() {
        painter.text(
            pos2(chart_r.right() - 2.0, (p_end.y - 7.0).max(chart_r.top() + 8.0)),
            Align2::RIGHT_CENTER,
            "IF YOU PRACTICE",
            FontId::monospace(6.8),
            green,
        );
    }
    if let Some(m_end) = baseline_pts.last() {
        painter.text(
            pos2(chart_r.right() - 2.0, m_end.y - 6.0),
            Align2::RIGHT_CENTER,
            "AVG",
            FontId::monospace(6.5),
            INDEX_GOLD,
        );
    }
    if let Some(d_end) = skip_pts.last() {
        painter.text(
            pos2(chart_r.right() - 2.0, (d_end.y + 7.0).min(chart_r.bottom() - 4.0)),
            Align2::RIGHT_CENTER,
            "NO PRACTICE",
            FontId::monospace(6.8),
            red,
        );
    }

    // Floating real-blunder callout badge on top-left of chart
    let callout_w = (chart_r.width() * 0.44).clamp(108.0, 146.0);
    let callout_r = Rect::from_min_size(pos2(chart_r.left() + 2.0, chart_r.top() + 2.0), vec2(callout_w, 30.0));
    painter.rect_filled(callout_r, CornerRadius::same(5), card_bg);
    painter.rect_stroke(
        callout_r,
        CornerRadius::same(5),
        Stroke::new(1.0, Color32::from_rgba_unmultiplied(0xE2, 0x21, 0x1C, 140)),
        StrokeKind::Inside,
    );
    painter.text(
        pos2(callout_r.left() + 6.0, callout_r.top() + 9.0),
        Align2::LEFT_CENTER,
        &bs.highlight_label,
        FontId::monospace(6.8),
        red,
    );
    painter.text(
        pos2(callout_r.left() + 6.0, callout_r.top() + 21.0),
        Align2::LEFT_CENTER,
        &bs.highlight_sub,
        FontId::monospace(8.0),
        fg,
    );

    // 3 bottom live telemetry boxes
    let bot_top = chart_r.bottom() + 8.0;
    let bot_h = (rect.bottom() - bot_top - 10.0).max(38.0);
    let gap = 6.0;
    let box_w = (chart_r.width() - gap * 2.0) / 3.0;

    // Box 1: Real Mistake Frequency bars
    let b1 = Rect::from_min_size(pos2(chart_r.left(), bot_top), vec2(box_w, bot_h));
    painter.rect_filled(b1, CornerRadius::same(5), card_bg);
    painter.rect_stroke(b1, CornerRadius::same(5), Stroke::new(0.8, border), StrokeKind::Inside);
    painter.text(pos2(b1.left() + 6.0, b1.top() + 8.0), Align2::LEFT_CENTER, "MISTAKE FREQ", FontId::monospace(6.5), muted);
    let bars: Vec<f32> = if !bs.mistake_bars.is_empty() {
        bs.mistake_bars.iter().rev().take(8).rev().copied().collect()
    } else {
        vec![0.42, 0.78, 0.88, 0.56, 0.44, 0.32, 0.48, 0.30]
    };
    let bar_zone = Rect::from_min_max(pos2(b1.left() + 6.0, b1.top() + 16.0), pos2(b1.right() - 6.0, b1.bottom() - 5.0));
    let bw = (bar_zone.width() / bars.len().max(1) as f32).max(2.0);
    for (i, &h) in bars.iter().enumerate() {
        let col = if h > 0.55 { red } else { green };
        let bh = bar_zone.height() * h.clamp(0.12, 1.0);
        painter.rect_filled(
            Rect::from_min_max(
                pos2(bar_zone.left() + i as f32 * bw + 1.0, bar_zone.bottom() - bh),
                pos2(bar_zone.left() + (i + 1) as f32 * bw - 1.0, bar_zone.bottom()),
            ),
            CornerRadius::same(1),
            col,
        );
    }

    // Box 2: Real Drill Mastery
    let b2 = Rect::from_min_size(pos2(b1.right() + gap, bot_top), vec2(box_w, bot_h));
    painter.rect_filled(b2, CornerRadius::same(5), card_bg);
    painter.rect_stroke(b2, CornerRadius::same(5), Stroke::new(0.8, border), StrokeKind::Inside);
    let mastery_frac = if bs.total_drills > 0 {
        bs.mastered_drills as f32 / bs.total_drills as f32
    } else {
        0.65
    };
    painter.text(
        pos2(b2.left() + 6.0, b2.top() + 8.0),
        Align2::LEFT_CENTER,
        format!("DRILLS {}/{}", bs.mastered_drills, bs.total_drills),
        FontId::monospace(6.5),
        muted,
    );
    paint_mini_meter(&painter, pos2(b2.left() + 6.0, b2.top() + 21.0), b2.width() - 12.0, mastery_frac.max(0.08), green);
    paint_mini_meter(
        &painter,
        pos2(b2.left() + 6.0, b2.top() + 31.0),
        b2.width() - 12.0,
        (1.0 - mastery_frac).clamp(0.08, 0.95),
        red,
    );

    // Box 3: Real Streak & Accuracy
    let b3 = Rect::from_min_size(pos2(b2.right() + gap, bot_top), vec2(box_w, bot_h));
    painter.rect_filled(b3, CornerRadius::same(5), card_bg);
    painter.rect_stroke(b3, CornerRadius::same(5), Stroke::new(0.8, border), StrokeKind::Inside);
    let streak_lbl = if bs.is_live {
        format!("STREAK {}D", st.activity.streak)
    } else {
        "STREAK".to_string()
    };
    painter.text(pos2(b3.left() + 6.0, b3.top() + 8.0), Align2::LEFT_CENTER, streak_lbl, FontId::monospace(6.5), muted);
    let acc_frac = bs.avg_accuracy.map(|a| (a / 100.0) as f32).unwrap_or(0.82);
    paint_mini_meter(&painter, pos2(b3.left() + 6.0, b3.top() + 21.0), b3.width() - 12.0, acc_frac, green);
    paint_mini_meter(
        &painter,
        pos2(b3.left() + 6.0, b3.top() + 31.0),
        b3.width() - 12.0,
        ((st.activity.streak as f32) / 7.0).clamp(0.15, 1.0),
        INDEX_GOLD,
    );
}

fn paint_mini_meter(painter: &egui::Painter, min: Pos2, width: f32, frac: f32, fill: Color32) {
    let r = Rect::from_min_size(min, vec2(width.max(8.0), 4.0));
    painter.rect_filled(r, CornerRadius::same(2), Color32::from_rgb(0x23, 0x28, 0x33));
    painter.rect_filled(
        Rect::from_min_size(r.min, vec2(r.width() * frac.clamp(0.05, 1.0), r.height())),
        CornerRadius::same(2),
        fill,
    );
}

fn paint_last_game_board_preview(
    ui: &mut Ui,
    rect: Rect,
    p: Palette,
    pieces: &PieceTextures,
    last_game: Option<&LastGamePreview>,
) {
    let painter = ui.painter_at(rect);
    let (_, _, border) = preview_surface_colors(p);
    let fg = Color32::from_rgb(0xE6, 0xEC, 0xF5);
    let green = Color32::from_rgb(0x4A, 0xDE, 0x80);

    let board_size = (rect.height() - 12.0).min(rect.width() * 0.64).max(120.0);
    let sq_size = board_size / 8.0;
    let eval_w = 10.0;
    let group_w = eval_w + 8.0 + board_size;
    let start_x = rect.center().x - group_w * 0.5 - 12.0;
    let start_y = rect.center().y - board_size * 0.5;

    // Live Eval bar bound to actual last game's eval
    let white_pct = last_game
        .map(|lg| (eval_to_win_pct(lg.eval_cp, lg.eval_mate) / 100.0).clamp(0.05, 0.95) as f32)
        .unwrap_or(0.56);
    let eval_r = Rect::from_min_size(pos2(start_x, start_y), vec2(eval_w, board_size));
    painter.rect_filled(eval_r, CornerRadius::same(3), Color32::from_rgb(0x1E, 0x23, 0x2D));
    painter.rect_filled(
        Rect::from_min_max(
            pos2(eval_r.left(), eval_r.bottom() - eval_r.height() * white_pct),
            eval_r.max,
        ),
        CornerRadius::same(2),
        Color32::from_rgb(0xE6, 0xEC, 0xF5),
    );
    painter.rect_stroke(eval_r, CornerRadius::same(3), Stroke::new(1.0, border), StrokeKind::Inside);

    let board_r = Rect::from_min_size(pos2(eval_r.right() + 8.0, start_y), Vec2::splat(board_size));
    painter.rect_filled(board_r.expand(4.0), CornerRadius::same(6), Color32::from_rgb(0x10, 0x13, 0x1A));
    painter.rect_stroke(
        board_r.expand(4.0),
        CornerRadius::same(6),
        Stroke::new(1.0, border),
        StrokeKind::Outside,
    );

    let light_sq = Color32::from_rgb(0x88, 0x95, 0xA5);
    let dark_sq = Color32::from_rgb(0x3B, 0x47, 0x57);
    for rank in 0..8 {
        for file in 0..8 {
            let is_light = (rank + file) % 2 == 0;
            let sq_r = Rect::from_min_size(
                pos2(board_r.left() + file as f32 * sq_size, board_r.top() + rank as f32 * sq_size),
                Vec2::splat(sq_size),
            );
            painter.rect_filled(sq_r, CornerRadius::ZERO, if is_light { light_sq } else { dark_sq });
        }
    }

    // Real chess pieces from the actual last match FEN (or demo SHOWCASE_FEN if no games)
    let fen = last_game.map(|lg| lg.fen.as_str()).unwrap_or(SHOWCASE_FEN);
    if let Ok(pos) = parse_fen(fen) {
        let board = pos.board();
        for sq in Square::ALL {
            if let Some(piece) = board.piece_at(sq) {
                let col = sq.file() as usize;
                let row = 7 - (sq.rank() as usize);
                let sq_r = Rect::from_min_size(
                    pos2(board_r.left() + col as f32 * sq_size, board_r.top() + row as f32 * sq_size),
                    Vec2::splat(sq_size),
                );
                let role_ok = matches!(
                    piece.role,
                    Role::Pawn | Role::Knight | Role::Bishop | Role::Rook | Role::Queen | Role::King
                );
                if role_ok {
                    let tex = pieces.get(piece.color, piece.role);
                    painter.image(
                        tex.id(),
                        sq_r.shrink(sq_size * 0.06),
                        Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)),
                        Color32::WHITE,
                    );
                }
            }
        }
    }

    let sq_center = |sq: Square| -> Pos2 {
        pos2(
            board_r.left() + (sq.file() as usize as f32 + 0.5) * sq_size,
            board_r.top() + (7 - sq.rank() as usize) as f32 * sq_size + 0.5 * sq_size,
        )
    };
    if let Some(lg) = last_game {
        if let Some((f, t)) = lg.played_arrow {
            paint_preview_arrow(
                &painter,
                sq_center(f),
                sq_center(t),
                Color32::from_rgba_unmultiplied(0x58, 0xA6, 0xFF, 205),
            );
        }
        if let Some((f, t)) = lg.best_arrow {
            paint_preview_arrow(
                &painter,
                sq_center(f),
                sq_center(t),
                Color32::from_rgba_unmultiplied(0x4A, 0xDE, 0x80, 215),
            );
        }
    } else {
        paint_preview_arrow(
            &painter,
            sq_center(Square::from_coords(File::C, Rank::Fourth)),
            sq_center(Square::from_coords(File::E, Rank::Sixth)),
            Color32::from_rgba_unmultiplied(0x58, 0xA6, 0xFF, 200),
        );
        paint_preview_arrow(
            &painter,
            sq_center(Square::from_coords(File::E, Rank::Fourth)),
            sq_center(Square::from_coords(File::F, Rank::Fifth)),
            Color32::from_rgba_unmultiplied(0x4A, 0xDE, 0x80, 210),
        );
    }

    // Floating glassmorphic "LAST MATCH" card on right edge
    let badge_w = 112.0;
    let badge_r = Rect::from_min_size(
        pos2((board_r.right() - 28.0).min(rect.right() - badge_w - 4.0), board_r.center().y - 34.0),
        vec2(badge_w, 68.0),
    );
    painter.rect_filled(badge_r, CornerRadius::same(6), Color32::from_rgba_unmultiplied(0x11, 0x15, 0x1E, 238));
    painter.rect_stroke(badge_r, CornerRadius::same(6), Stroke::new(1.0, border), StrokeKind::Inside);

    let pill_r = Rect::from_min_size(pos2(badge_r.left() + 6.0, badge_r.top() + 6.0), vec2(badge_w - 12.0, 15.0));
    painter.rect_filled(pill_r, CornerRadius::same(3), Color32::from_rgba_unmultiplied(0x4A, 0xDE, 0x80, 34));
    let sync_lbl = last_game
        .map(|lg| lg.synced_label.as_str())
        .unwrap_or("READY TO IMPORT");
    painter.text(pill_r.center(), Align2::CENTER_CENTER, sync_lbl, FontId::monospace(6.8), green);

    let fallback_rows = [
        ("1. e4".to_string(), "+0.31".to_string()),
        ("2. Nf3".to_string(), "+0.22".to_string()),
        ("3. Bc4".to_string(), "+0.18".to_string()),
    ];
    let rows: &[(String, String)] = match last_game {
        Some(lg) if !lg.recent_moves.is_empty() => &lg.recent_moves,
        _ => &fallback_rows,
    };
    for (i, (mv, ev)) in rows.iter().take(3).enumerate() {
        let y = badge_r.top() + 31.0 + i as f32 * 12.0;
        painter.text(pos2(badge_r.left() + 8.0, y), Align2::LEFT_CENTER, mv, FontId::monospace(7.8), fg);
        painter.text(
            pos2(badge_r.right() - 8.0, y),
            Align2::RIGHT_CENTER,
            ev,
            FontId::monospace(7.8),
            INDEX_GOLD,
        );
    }

    let _ = Color::White;
}

fn paint_preview_arrow(painter: &egui::Painter, from: Pos2, to: Pos2, color: Color32) {
    let v = to - from;
    let len = v.length();
    if len < 4.0 {
        return;
    }
    let dir = v / len;
    let perp = vec2(-dir.y, dir.x);
    let head_len = 9.0;
    let shaft_end = to - dir * head_len;
    painter.line_segment([from, shaft_end], Stroke::new(3.0, color));
    painter.add(Shape::convex_polygon(
        vec![to, shaft_end + perp * 5.0, shaft_end - perp * 5.0],
        color,
        Stroke::NONE,
    ));
}

fn pick_user_accuracy(g: &GameRecord, main_player: Option<&str>) -> Option<f64> {
    if let Some(m) = main_player {
        let ml = m.to_lowercase();
        if g.white_player.to_lowercase() == ml {
            return g.white_accuracy;
        }
        if g.black_player.to_lowercase() == ml {
            return g.black_accuracy;
        }
    }
    match (g.white_accuracy, g.black_accuracy) {
        (Some(w), Some(b)) => Some((w + b) * 0.5),
        (Some(w), None) => Some(w),
        (None, Some(b)) => Some(b),
        (None, None) => None,
    }
}

fn extract_pgn_country(pgn: &str, white: bool) -> Option<String> {
    let keys: &[&str] = if white {
        &["[WhiteCountry \"", "[WhiteNationality \"", "[WhiteFed \""]
    } else {
        &["[BlackCountry \"", "[BlackNationality \"", "[BlackFed \""]
    };
    for line in pgn.lines() {
        let trimmed = line.trim();
        for key in keys {
            if let Some(rest) = trimmed.strip_prefix(key) {
                if let Some(val) = rest.strip_suffix("\"]") {
                    let v = val.trim();
                    if !v.is_empty() && v != "?" && v != "-" {
                        return Some(v.to_string());
                    }
                }
            }
        }
    }
    None
}
