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

        let mut acc_sum = 0.0_f64;
        let mut acc_n = 0usize;
        for g in games.iter().rev() {
            if g.review_id.is_some() {
                if let Some(a) = pick_user_accuracy(g, self.main_player.as_deref()) {
                    acc_sum += a;
                    acc_n += 1;
                }
            }
        }

        let mastered = drills.iter().filter(|d| d.reps > 0).count();
        self.blunder_stats = BlunderStatsPreview {
            is_live: !drills.is_empty() || acc_n > 0,
            total_drills: drills.len(),
            mastered_drills: mastered,
            avg_accuracy: if acc_n > 0 { Some(acc_sum / acc_n as f64) } else { None },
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
    let _ = (props.logo_hero, props.engine_available, props.engine_name);

    // Smooth blinking vertical pipe cursor at the end of the hero phrase
    let now_secs = ctx.input(|i| i.time);
    let cursor_on = ((now_secs * 1.85) as u64) % 2 == 0;
    ctx.request_repaint_after(Duration::from_millis(280));

    let canvas_bg = p.bg_base;
    let grid_line = p.hairline;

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
                    let pad_x = (avail_w * 0.032).clamp(16.0, 48.0);
                    let content_w = (avail_w - pad_x * 2.0).max(280.0);
                    let stacked = avail_w <= 840.0;
                    let card_h = if stacked {
                        296.0
                    } else {
                        (viewport_h * 0.46).clamp(390.0, 460.0)
                    };
                    let hero_size = (content_w * 0.038).clamp(28.0, 50.0);
                    let approx_hero_h = 24.0 + 18.0 + (hero_size * 1.14 * 3.0) + 28.0;
                    let mid_gap = if stacked {
                        28.0
                    } else {
                        (viewport_h - approx_hero_h - card_h - 62.0).clamp(36.0, 170.0)
                    };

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
                            job.wrap.max_width = content_w.min((content_w * 0.62).max(480.0));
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
                                stacked,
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
    stacked: bool,
    p: Palette,
    grid_line: Color32,
    st: &HomeViewState,
    props: &HomeViewProps<'_>,
    actions: &mut HomeViewActions,
) {
    let total_h = if stacked { card_h * 3.0 } else { card_h };
    let (outer_rect, _) = ui.allocate_exact_size(vec2(total_w, total_h), Sense::hover());

    // unified studio surface fill (option a dark / ivory light)
    ui.painter()
        .rect_filled(outer_rect, CornerRadius::ZERO, p.bg_surface);

    let col_w = (total_w / 3.0).floor();
    let col_rects = if stacked {
        [
            Rect::from_min_size(outer_rect.min, vec2(total_w, card_h)),
            Rect::from_min_size(pos2(outer_rect.left(), outer_rect.top() + card_h), vec2(total_w, card_h)),
            Rect::from_min_max(pos2(outer_rect.left(), outer_rect.top() + card_h * 2.0), outer_rect.max),
        ]
    } else {
        [
            Rect::from_min_size(outer_rect.min, vec2(col_w, card_h)),
            Rect::from_min_size(
                pos2(outer_rect.left() + col_w, outer_rect.top()),
                vec2(col_w, card_h),
            ),
            Rect::from_min_max(
                pos2(outer_rect.left() + col_w * 2.0, outer_rect.top()),
                outer_rect.max,
            ),
        ]
    };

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
    if stacked {
        for y in [outer_rect.top() + card_h, outer_rect.top() + card_h * 2.0] {
            painter.line_segment(
                [pos2(outer_rect.left(), y), pos2(outer_rect.right(), y)],
                Stroke::new(1.0, grid_line),
            );
        }
    } else {
        for x in [outer_rect.left() + col_w, outer_rect.left() + col_w * 2.0] {
            painter.line_segment(
                [pos2(x, outer_rect.top()), pos2(x, outer_rect.bottom())],
                Stroke::new(1.0, grid_line),
            );
        }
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
    let bs = &st.blunder_stats;
    let bg = if p.is_light {
        Color32::from_rgb(0x0D, 0x0F, 0x13)
    } else {
        Color32::from_rgb(0x05, 0x06, 0x08)
    };
    let grid_col = Color32::from_rgba_unmultiplied(0xFF, 0xFF, 0xFF, 14);
    let fg = Color32::from_rgb(0xF3, 0xF6, 0xFA);
    let muted = Color32::from_rgb(0x7B, 0x85, 0x96);
    let green = Color32::from_rgb(0x52, 0xD6, 0x8A);
    let red = Color32::from_rgb(0xE0, 0x4F, 0x4A);

    // Smooth ~25fps breathing animation for the Monte Carlo curves
    let time = ui.ctx().input(|i| i.time) as f32;
    ui.ctx().request_repaint_after(Duration::from_millis(40));

    painter.rect_filled(rect, CornerRadius::same(6), bg);

    // Minimalist mono header
    let hdr_txt = if bs.is_live && st.activity.due_drills > 0 {
        format!("TODAY  -  MONTE CARLO  ({} DRILLS DUE)", st.activity.due_drills)
    } else {
        "TODAY  -  MONTE CARLO SIMULATION".to_string()
    };
    painter.text(
        pos2(rect.left() + 8.0, rect.top() + 10.0),
        Align2::LEFT_CENTER,
        hdr_txt,
        FontId::monospace(8.8),
        muted,
    );

    // Plot box leaving right margin for BETTER / AVERAGE / WORSE labels
    let label_col_w = 88.0;
    let plot = Rect::from_min_max(
        pos2(rect.left() + 6.0, rect.top() + 24.0),
        pos2((rect.right() - label_col_w).max(rect.left() + 120.0), rect.bottom() - 20.0),
    );
    painter.rect_stroke(plot, CornerRadius::ZERO, Stroke::new(0.8, grid_col), StrokeKind::Inside);

    // Subtle orthogonal grid
    for i in 1..6 {
        let y = plot.top() + plot.height() * (i as f32 / 6.0);
        painter.line_segment([pos2(plot.left(), y), pos2(plot.right(), y)], Stroke::new(0.6, grid_col));
    }
    for i in 1..10 {
        let x = plot.left() + plot.width() * (i as f32 / 10.0);
        painter.line_segment([pos2(x, plot.top()), pos2(x, plot.bottom())], Stroke::new(0.6, grid_col));
    }

    // TODAY vertical dashed line at 22% width
    let today_x = plot.left() + plot.width() * 0.22;
    let anchor_y = plot.center().y + plot.height() * 0.04;
    let anchor = pos2(today_x, anchor_y);
    paint_dashed_line(
        &painter,
        &[pos2(today_x, plot.top()), pos2(today_x, plot.bottom())],
        4.0,
        4.0,
        Stroke::new(1.0, Color32::from_rgba_unmultiplied(0xFF, 0xFF, 0xFF, 95)),
    );

    // Left of TODAY: solid white line climbing gently with a slight bend into today's dot
    let left_steps = 10usize;
    let left_pts: Vec<Pos2> = (0..=left_steps)
        .map(|i| {
            let t = i as f32 / left_steps as f32;
            let x = plot.left() + t * (today_x - plot.left());
            let bend = (t * std::f32::consts::PI).sin() * 2.5;
            let y = anchor_y + (1.0 - t) * (plot.height() * 0.09) - bend;
            pos2(x, y)
        })
        .collect();

    // Right of TODAY: ~28 faint animated Monte Carlo spaghetti paths fanning out
    let sim_w = (plot.right() - today_x).max(10.0);
    let steps = 22usize;
    let seed_base = ((bs.total_drills as u32).wrapping_mul(31)) ^ 0x9E37_79B9;
    let clamp_y = |y: f32| y.clamp(plot.top() + 4.0, plot.bottom() - 4.0);

    for path_i in 0..28u32 {
        let mut s = seed_base.wrapping_add(path_i.wrapping_mul(0x45D9_F3B));
        let mut next_f = || -> f32 {
            s = s.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            ((s >> 16) as f32 / 65535.0) * 2.0 - 1.0
        };
        let slope = next_f() * 0.44;
        let freq1 = 2.2 + next_f().abs() * 3.8;
        let freq2 = 5.0 + next_f().abs() * 4.5;
        let ph1 = next_f() * std::f32::consts::TAU;
        let ph2 = next_f() * std::f32::consts::TAU;
        let amp = 0.05 + next_f().abs() * 0.09;

        let pts: Vec<Pos2> = (0..=steps)
            .map(|k| {
                let t = k as f32 / steps as f32;
                let x = today_x + t * sim_w;
                let wave = (t * freq1 + ph1 + time * 0.45).sin() * amp
                    + (t * freq2 + ph2 - time * 0.30).cos() * (amp * 0.45);
                let dy = (slope * t + wave * t.sqrt()) * plot.height();
                pos2(x, clamp_y(anchor_y - dy))
            })
            .collect();
        painter.add(Shape::line(
            pts,
            Stroke::new(0.7, Color32::from_rgba_unmultiplied(0xE6, 0xEC, 0xF5, 22)),
        ));
    }

    // 3 smooth animated main curves: Better (green dashed), Average (glowing white), Worse (red dashed)
    let mut better_pts = Vec::with_capacity(steps + 1);
    let mut avg_pts = Vec::with_capacity(steps + 1);
    let mut worse_pts = Vec::with_capacity(steps + 1);

    for k in 0..=steps {
        let t = k as f32 / steps as f32;
        let x = today_x + t * sim_w;
        // Slight slope + organic sinusoidal bend animated gently over time
        let bend_up = (t * 4.6 - time * 0.9).sin() * 0.055 * t;
        let bend_mid = (t * 5.2 - time * 0.75).sin() * 0.032 * t.sqrt();
        let bend_dn = (t * 4.3 + time * 0.85).sin() * 0.055 * t;

        let y_up = clamp_y(anchor_y - (0.31 * t.powf(0.88) + bend_up) * plot.height());
        let y_mid = clamp_y(anchor_y - (0.015 * t + bend_mid) * plot.height());
        let y_dn = clamp_y(anchor_y + (0.30 * t.powf(0.92) + bend_dn) * plot.height());

        better_pts.push(pos2(x, y_up));
        avg_pts.push(pos2(x, y_mid));
        worse_pts.push(pos2(x, y_dn));
    }

    // Glowing white historical + average curve (2-pass halo + crisp core)
    painter.add(Shape::line(
        left_pts.clone(),
        Stroke::new(4.2, Color32::from_rgba_unmultiplied(0xFF, 0xFF, 0xFF, 38)),
    ));
    painter.add(Shape::line(left_pts, Stroke::new(1.8, fg)));
    painter.add(Shape::line(
        avg_pts.clone(),
        Stroke::new(4.6, Color32::from_rgba_unmultiplied(0xFF, 0xFF, 0xFF, 36)),
    ));
    painter.add(Shape::line(avg_pts.clone(), Stroke::new(1.9, fg)));

    // Green dashed (Better) and Red dashed (Worse)
    paint_dashed_line(&painter, &better_pts, 5.0, 3.5, Stroke::new(1.7, green));
    paint_dashed_line(&painter, &worse_pts, 5.0, 3.5, Stroke::new(1.7, red));

    // Glowing white TODAY anchor dot
    painter.circle_filled(anchor, 8.5, Color32::from_rgba_unmultiplied(0xFF, 0xFF, 0xFF, 36));
    painter.circle_filled(anchor, 4.8, Color32::from_rgba_unmultiplied(0xFF, 0xFF, 0xFF, 110));
    painter.circle_filled(anchor, 2.8, fg);

    // Real or demo upside/downside percentages + right-edge labels
    let upside_pct = match bs.avg_accuracy {
        Some(a) => ((96.0 - a).clamp(8.0, 38.0)) as f32,
        None => 30.3,
    };
    let downside_pct = match bs.avg_accuracy {
        Some(a) => ((100.0 - a) * 0.85 + 6.0).clamp(10.0, 34.0) as f32,
        None => 27.4,
    };

    let lbl_x = plot.right() + 7.0;
    if let Some(end) = better_pts.last() {
        painter.text(pos2(lbl_x, end.y - 4.0), Align2::LEFT_CENTER, "BETTER", FontId::monospace(8.5), green);
        painter.text(pos2(lbl_x, end.y + 7.0), Align2::LEFT_CENTER, "(PRACTICE)", FontId::monospace(7.5), muted);
    }
    if let Some(end) = avg_pts.last() {
        // +XX.X% / -XX.X% delta pills hugging the average line on the right edge of the plot
        let up_pill = Rect::from_min_size(pos2(plot.right() - 44.0, end.y - 20.0), vec2(42.0, 14.0));
        painter.rect_filled(up_pill, CornerRadius::same(3), Color32::from_rgba_unmultiplied(0x14, 0x33, 0x22, 220));
        painter.text(
            up_pill.center(),
            Align2::CENTER_CENTER,
            format!("+{:.1}%", upside_pct),
            FontId::monospace(7.8),
            green,
        );
        let dn_pill = Rect::from_min_size(pos2(plot.right() - 44.0, end.y + 6.0), vec2(42.0, 14.0));
        painter.rect_filled(dn_pill, CornerRadius::same(3), Color32::from_rgba_unmultiplied(0x3B, 0x15, 0x16, 220));
        painter.text(
            dn_pill.center(),
            Align2::CENTER_CENTER,
            format!("-{:.1}%", downside_pct),
            FontId::monospace(7.8),
            red,
        );
        painter.text(pos2(lbl_x, end.y), Align2::LEFT_CENTER, "AVERAGE", FontId::monospace(8.5), fg);
    }
    if let Some(end) = worse_pts.last() {
        painter.text(pos2(lbl_x, end.y - 4.0), Align2::LEFT_CENTER, "WORSE", FontId::monospace(8.5), red);
        painter.text(pos2(lbl_x, end.y + 7.0), Align2::LEFT_CENTER, "(SKIP)", FontId::monospace(7.5), muted);
    }

    // Bottom-right mono simulation counter
    let foot = if bs.is_live && bs.total_drills > 0 {
        format!("{}/{} DRILLS MASTERED", bs.mastered_drills, bs.total_drills)
    } else {
        "10,000 SIMULATIONS".to_string()
    };
    painter.text(
        pos2(plot.right(), rect.bottom() - 8.0),
        Align2::RIGHT_CENTER,
        foot,
        FontId::monospace(8.0),
        muted,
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
