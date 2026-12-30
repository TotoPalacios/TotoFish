use std::sync::Arc;
use std::time::Duration;

use egui::{
    pos2, vec2, Align2, Color32, CornerRadius, FontId, Pos2, Rect, Sense, Shape, Stroke,
    StrokeKind, TextureHandle, Ui, Vec2,
};
use shakmaty::{Color, File, Position, Rank, Role, Square};

use crate::analysis::openings::{opening_catalog, popular_opening_indices};
use crate::chess_util::parse_fen;
use crate::db::store::Store;
use crate::models::{ActivitySummary, GameRecord};
use crate::ui::pieces::PieceTextures;
use crate::ui::theme::{display_font, display_text, palette, Palette};

#[derive(Default)]
pub struct HomeViewState {
    pub activity: ActivitySummary,
    pub favorite_pgns: Vec<String>,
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
            egui::ScrollArea::vertical()
                .id_salt("home_dashboard_scroll")
                .auto_shrink([false, false])
                .show(ui, |ui| {
                    let avail_w = ui.available_width();
                    let pad_x = (avail_w * 0.032).clamp(20.0, 48.0);
                    let content_w = (avail_w - pad_x * 2.0).max(760.0);

                    egui::Frame::new()
                        .inner_margin(egui::Margin {
                            left: pad_x as i8,
                            right: pad_x as i8,
                            top: 22,
                            bottom: 28,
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

                            ui.add_space(18.0);

                            // Editorial 3-line hero statement with blinking vertical pipe cursor
                            let hero_size = (content_w * 0.038).clamp(34.0, 48.0);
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

                            ui.add_space(34.0);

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

fn render_showcase_triptych(
    ui: &mut Ui,
    total_w: f32,
    p: Palette,
    grid_line: Color32,
    st: &HomeViewState,
    props: &HomeViewProps<'_>,
    actions: &mut HomeViewActions,
) {
    let col_w = (total_w / 3.0).floor();
    let card_h = 376.0;
    let (outer_rect, _) =
        ui.allocate_exact_size(vec2(total_w, card_h), Sense::hover());

    // Outer architectural frame + two vertical hairline dividers
    let tile_bg = if p.is_light {
        p.bg_surface
    } else {
        Color32::from_rgb(0x07, 0x08, 0x0B)
    };
    ui.painter().rect_filled(outer_rect, CornerRadius::ZERO, tile_bg);

    let col_rects = [
        Rect::from_min_size(outer_rect.min, vec2(col_w, card_h)),
        Rect::from_min_size(pos2(outer_rect.left() + col_w, outer_rect.top()), vec2(col_w, card_h)),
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

    // Column #02: Practice Your Blunders
    let c2_resp = render_triptych_column(
        ui,
        "home_col_02",
        col_rects[1],
        p,
        "#02",
        "Practice Your Blunders",
        "Identify and replay your critical mistakes. Drill positions where you slipped, analyze alternative moves, and eliminate blunders from your play.",
        |ui, rect| paint_blunder_analytics_preview(ui, rect, p, st),
    );
    if c2_resp.clicked() {
        if st.activity.due_drills > 0 {
            actions.open_drills = true;
        } else {
            actions.open_academy = true;
        }
    }

    // Column #03: Review Your Last Game
    let c3_resp = render_triptych_column(
        ui,
        "home_col_03",
        col_rects[2],
        p,
        "#03",
        "Review Your Last Game",
        "Instantly sync with your most recent match. Step through your moves, analyze positions on an interactive chessboard, and dissect your performance.",
        |ui, rect| paint_last_game_board_preview(ui, rect, p, props.pieces, props.games.first()),
    );
    if c3_resp.clicked() {
        if let Some(g) = props.games.first() {
            actions.open_game_id = Some(g.id);
        } else {
            actions.open_import = true;
        }
    }

    // Crisp hairline borders & dividers on top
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
    let footer_h = 84.0;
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
    let footer_rect = Rect::from_min_max(
        pos2(inner.left(), inner.bottom() - footer_h),
        inner.max,
    );
    ui.scope_builder(egui::UiBuilder::new().max_rect(footer_rect), |ui| {
        ui.label(
            display_text(title, 15.5)
                .color(if resp.hovered() {
                    p.text_primary
                } else {
                    p.text_primary
                })
                .strong(),
        );
        ui.add_space(5.0);
        ui.label(
            egui::RichText::new(description)
                .color(p.text_secondary)
                .size(11.3),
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

fn paint_opening_tree_preview(
    ui: &mut Ui,
    rect: Rect,
    p: Palette,
    favorite_pgns: &[String],
) {
    let painter = ui.painter_at(rect);
    let (bg, node_bg, border) = preview_surface_colors(p);
    let fg = Color32::from_rgb(0xE6, 0xEC, 0xF5);
    let muted = Color32::from_rgb(0x7B, 0x85, 0x96);

    painter.rect_filled(rect, CornerRadius::same(8), bg);
    painter.rect_stroke(rect, CornerRadius::same(8), Stroke::new(1.0, border), StrokeKind::Inside);

    // Header strip inside preview
    let hdr_y = rect.top() + 14.0;
    painter.circle_filled(pos2(rect.left() + 14.0, hdr_y), 2.5, p.accent);
    painter.text(
        pos2(rect.left() + 21.0, hdr_y),
        Align2::LEFT_CENTER,
        "LIVE   OPENING TREE",
        FontId::monospace(8.5),
        muted,
    );
    let catalog_lbl = format!("{} LINES", opening_catalog().len());
    painter.text(
        pos2(rect.right() - 12.0, hdr_y),
        Align2::RIGHT_CENTER,
        catalog_lbl,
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

    // Mini 4x4 decorative board thumbnail on the left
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
                    pos2(thumb_rect.left() + c as f32 * sq, thumb_rect.top() + r as f32 * sq),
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

    // Tree nodes & smooth curved connectors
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

    // Pill nodes
    paint_tree_pill(&painter, n_e4, "1. e4", node_bg, hi_col, fg);
    paint_tree_pill(&painter, n_d4, "1. d4", node_bg, border, fg);

    let fav_count = favorite_pgns.len();
    let sample_names = pick_preview_opening_names();
    for (pt, mv, name, eval) in [
        (b1, "1... c5", sample_names[0], "+0.25"),
        (b2, "1... e5", sample_names[1], "+0.18"),
        (b3, "1... Nf6", sample_names[2], "+0.12"),
        (b4, "1... d5", sample_names[3], "+0.20"),
    ] {
        painter.circle_filled(pos2(pt.x - 28.0, pt.y), 2.5, hi_col);
        painter.text(
            pos2(pt.x - 22.0, pt.y - 4.0),
            Align2::LEFT_CENTER,
            mv,
            FontId::monospace(9.0),
            fg,
        );
        painter.text(
            pos2(pt.x - 22.0, pt.y + 7.0),
            Align2::LEFT_CENTER,
            name,
            FontId::proportional(8.0),
            muted,
        );
        // Right eval / WDL bar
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

    if fav_count > 0 {
        painter.text(
            pos2(rect.left() + 14.0, rect.bottom() - 10.0),
            Align2::LEFT_BOTTOM,
            format!("{} starred favorites", fav_count),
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
        // Cubic bezier from a -> (mid_x, a.y) -> (mid_x, b.y) -> b
        let x = u * u * u * a.x
            + 3.0 * u * u * t * mid_x
            + 3.0 * u * t * t * mid_x
            + t * t * t * b.x;
        let y = u * u * u * a.y
            + 3.0 * u * u * t * a.y
            + 3.0 * u * t * t * b.y
            + t * t * t * b.y;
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

fn paint_blunder_analytics_preview(
    ui: &mut Ui,
    rect: Rect,
    p: Palette,
    st: &HomeViewState,
) {
    let painter = ui.painter_at(rect);
    let (bg, card_bg, border) = preview_surface_colors(p);
    let fg = Color32::from_rgb(0xE6, 0xEC, 0xF5);
    let muted = Color32::from_rgb(0x7B, 0x85, 0x96);
    let red = Color32::from_rgb(0xE2, 0x21, 0x1C);
    let green = Color32::from_rgb(0x4A, 0xDE, 0x80);

    painter.rect_filled(rect, CornerRadius::same(8), bg);
    painter.rect_stroke(rect, CornerRadius::same(8), Stroke::new(1.0, border), StrokeKind::Inside);

    // Header
    let hdr_y = rect.top() + 14.0;
    painter.text(
        pos2(rect.left() + 12.0, hdr_y),
        Align2::LEFT_CENTER,
        "BLUNDER TRAINING ANALYTICS",
        FontId::monospace(8.5),
        fg,
    );
    let due_txt = if st.activity.due_drills > 0 {
        format!("{} drills due", st.activity.due_drills)
    } else {
        "Critical puzzle drill".to_string()
    };
    painter.text(
        pos2(rect.right() - 12.0, hdr_y),
        Align2::RIGHT_CENTER,
        due_txt,
        FontId::proportional(8.5),
        muted,
    );

    // Chart zone (top 58% of preview)
    let chart_r = Rect::from_min_max(
        pos2(rect.left() + 12.0, rect.top() + 28.0),
        pos2(rect.right() - 12.0, rect.top() + rect.height() * 0.66),
    );
    // Faint horizontal gridlines
    for frac in [0.25, 0.5, 0.75] {
        let y = chart_r.top() + chart_r.height() * frac;
        painter.line_segment(
            [pos2(chart_r.left(), y), pos2(chart_r.right(), y)],
            Stroke::new(0.8, Color32::from_rgb(0x1B, 0x20, 0x2A)),
        );
    }

    // Smooth evaluation curve that crashes into a blunder at x = 0.58
    let norm_pts: &[(f32, f32)] = &[
        (0.00, 0.52),
        (0.10, 0.48),
        (0.20, 0.50),
        (0.30, 0.46),
        (0.38, 0.34),
        (0.46, 0.30),
        (0.54, 0.28),
        (0.58, 0.72), // Blunder cliff!
        (0.68, 0.76),
        (0.78, 0.74),
        (0.88, 0.80),
        (1.00, 0.82),
    ];
    let screen_pts: Vec<Pos2> = norm_pts
        .iter()
        .map(|&(nx, ny)| pos2(chart_r.left() + nx * chart_r.width(), chart_r.top() + ny * chart_r.height()))
        .collect();

    // Subtle red glow fill under the blunder tail
    let blunder_idx = 7;
    let mut poly = screen_pts[blunder_idx..].to_vec();
    poly.push(pos2(chart_r.right(), chart_r.bottom()));
    poly.push(pos2(screen_pts[blunder_idx].x, chart_r.bottom()));
    painter.add(Shape::convex_polygon(
        poly,
        Color32::from_rgba_unmultiplied(0xE2, 0x21, 0x1C, 34),
        Stroke::NONE,
    ));

    painter.add(Shape::line(
        screen_pts[..=blunder_idx].to_vec(),
        Stroke::new(1.5, Color32::from_rgb(0xB8, 0xC2, 0xD1)),
    ));
    painter.add(Shape::line(
        screen_pts[blunder_idx..].to_vec(),
        Stroke::new(1.8, red),
    ));

    // Glowing blunder dot
    let bp = screen_pts[blunder_idx];
    painter.circle_filled(bp, 7.5, Color32::from_rgba_unmultiplied(0xE2, 0x21, 0x1C, 60));
    painter.circle_filled(bp, 3.2, red);

    // Floating callout box: BLUNDER DETECTED (-3.4)
    let callout_w = (chart_r.width() * 0.40).clamp(92.0, 126.0);
    let callout_r = Rect::from_min_size(
        pos2((bp.x + 8.0).min(chart_r.right() - callout_w), chart_r.top() + 6.0),
        vec2(callout_w, 42.0),
    );
    painter.rect_filled(callout_r, CornerRadius::same(5), card_bg);
    painter.rect_stroke(
        callout_r,
        CornerRadius::same(5),
        Stroke::new(1.0, Color32::from_rgba_unmultiplied(0xE2, 0x21, 0x1C, 150)),
        StrokeKind::Inside,
    );
    painter.text(
        pos2(callout_r.left() + 7.0, callout_r.top() + 9.0),
        Align2::LEFT_CENTER,
        "BLUNDER DETECTED (-3.4)",
        FontId::monospace(6.8),
        red,
    );
    painter.text(
        pos2(callout_r.left() + 7.0, callout_r.top() + 21.0),
        Align2::LEFT_CENTER,
        "24... Re8?",
        FontId::monospace(9.0),
        fg,
    );
    painter.text(
        pos2(callout_r.left() + 7.0, callout_r.top() + 33.0),
        Align2::LEFT_CENTER,
        "> REPLAY POSITION",
        FontId::monospace(6.8),
        muted,
    );

    // 3 bottom mini telemetry boxes
    let bot_top = chart_r.bottom() + 8.0;
    let bot_h = (rect.bottom() - bot_top - 10.0).max(36.0);
    let gap = 6.0;
    let box_w = (chart_r.width() - gap * 2.0) / 3.0;

    // Box 1: Mistake Frequency histogram
    let b1 = Rect::from_min_size(pos2(chart_r.left(), bot_top), vec2(box_w, bot_h));
    painter.rect_filled(b1, CornerRadius::same(5), card_bg);
    painter.rect_stroke(b1, CornerRadius::same(5), Stroke::new(0.8, border), StrokeKind::Inside);
    painter.text(
        pos2(b1.left() + 6.0, b1.top() + 8.0),
        Align2::LEFT_CENTER,
        "MISTAKE FREQ",
        FontId::monospace(6.5),
        muted,
    );
    let heights = [0.35, 0.72, 0.90, 0.55, 0.40, 0.25, 0.50, 0.85, 0.62, 0.30];
    let bar_zone = Rect::from_min_max(
        pos2(b1.left() + 6.0, b1.top() + 16.0),
        pos2(b1.right() - 6.0, b1.bottom() - 5.0),
    );
    let bw = (bar_zone.width() / heights.len() as f32).max(2.0);
    for (i, &h) in heights.iter().enumerate() {
        let col = if i < 5 { red } else { green };
        let bh = bar_zone.height() * h;
        painter.rect_filled(
            Rect::from_min_max(
                pos2(bar_zone.left() + i as f32 * bw + 1.0, bar_zone.bottom() - bh),
                pos2(bar_zone.left() + (i + 1) as f32 * bw - 1.0, bar_zone.bottom()),
            ),
            CornerRadius::same(1),
            col,
        );
    }

    // Box 2: Drill Retry progress
    let b2 = Rect::from_min_size(pos2(b1.right() + gap, bot_top), vec2(box_w, bot_h));
    painter.rect_filled(b2, CornerRadius::same(5), card_bg);
    painter.rect_stroke(b2, CornerRadius::same(5), Stroke::new(0.8, border), StrokeKind::Inside);
    painter.text(
        pos2(b2.left() + 6.0, b2.top() + 8.0),
        Align2::LEFT_CENTER,
        "DRILL RETRY",
        FontId::monospace(6.5),
        muted,
    );
    paint_mini_meter(&painter, pos2(b2.left() + 6.0, b2.top() + 21.0), b2.width() - 12.0, 0.68, red);
    paint_mini_meter(&painter, pos2(b2.left() + 6.0, b2.top() + 31.0), b2.width() - 12.0, 0.82, INDEX_GOLD);

    // Box 3: Training Streak / Metrics
    let b3 = Rect::from_min_size(pos2(b2.right() + gap, bot_top), vec2(box_w, bot_h));
    painter.rect_filled(b3, CornerRadius::same(5), card_bg);
    painter.rect_stroke(b3, CornerRadius::same(5), Stroke::new(0.8, border), StrokeKind::Inside);
    painter.text(
        pos2(b3.left() + 6.0, b3.top() + 8.0),
        Align2::LEFT_CENTER,
        "STREAK",
        FontId::monospace(6.5),
        muted,
    );
    paint_mini_meter(&painter, pos2(b3.left() + 6.0, b3.top() + 21.0), b3.width() - 12.0, 0.78, INDEX_GOLD);
    paint_mini_meter(&painter, pos2(b3.left() + 6.0, b3.top() + 31.0), b3.width() - 12.0, 0.90, green);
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
    last_game: Option<&GameRecord>,
) {
    let painter = ui.painter_at(rect);
    let (_, card_bg, border) = preview_surface_colors(p);
    let fg = Color32::from_rgb(0xE6, 0xEC, 0xF5);
    let green = Color32::from_rgb(0x4A, 0xDE, 0x80);

    // Center an 8x8 slate chessboard + vertical eval bar on its left
    let board_size = (rect.height() - 12.0).min(rect.width() * 0.64).max(120.0);
    let sq_size = board_size / 8.0;
    let eval_w = 10.0;
    let group_w = eval_w + 8.0 + board_size;
    let start_x = rect.center().x - group_w * 0.5 - 12.0;
    let start_y = rect.center().y - board_size * 0.5;

    // Eval bar
    let eval_r = Rect::from_min_size(pos2(start_x, start_y), vec2(eval_w, board_size));
    painter.rect_filled(eval_r, CornerRadius::same(3), Color32::from_rgb(0x1E, 0x23, 0x2D));
    painter.rect_filled(
        Rect::from_min_max(
            pos2(eval_r.left(), eval_r.top() + eval_r.height() * 0.44),
            eval_r.max,
        ),
        CornerRadius::same(2),
        Color32::from_rgb(0xE6, 0xEC, 0xF5),
    );
    painter.rect_stroke(eval_r, CornerRadius::same(3), Stroke::new(1.0, border), StrokeKind::Inside);

    // Board matte frame
    let board_r = Rect::from_min_size(pos2(eval_r.right() + 8.0, start_y), Vec2::splat(board_size));
    painter.rect_filled(board_r.expand(4.0), CornerRadius::same(6), Color32::from_rgb(0x10, 0x13, 0x1A));
    painter.rect_stroke(
        board_r.expand(4.0),
        CornerRadius::same(6),
        Stroke::new(1.0, border),
        StrokeKind::Outside,
    );

    // Squares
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

    // Real chess pieces from SHOWCASE_FEN
    if let Ok(pos) = parse_fen(SHOWCASE_FEN) {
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

    // Tactical blue + green arrows just like the mockup
    let sq_center = |f: File, r: Rank| -> Pos2 {
        pos2(
            board_r.left() + (f as usize as f32 + 0.5) * sq_size,
            board_r.top() + (7 - r as usize) as f32 * sq_size + 0.5 * sq_size,
        )
    };
    paint_preview_arrow(
        &painter,
        sq_center(File::C, Rank::Fourth),
        sq_center(File::E, Rank::Sixth),
        Color32::from_rgba_unmultiplied(0x58, 0xA6, 0xFF, 200),
    );
    paint_preview_arrow(
        &painter,
        sq_center(File::E, Rank::Fourth),
        sq_center(File::F, Rank::Fifth),
        Color32::from_rgba_unmultiplied(0x4A, 0xDE, 0x80, 210),
    );

    // Floating glassmorphic "LAST GAME SYNCED" pill card on right edge
    let badge_w = 104.0;
    let badge_r = Rect::from_min_size(
        pos2((board_r.right() - 28.0).min(rect.right() - badge_w - 4.0), board_r.center().y - 32.0),
        vec2(badge_w, 66.0),
    );
    painter.rect_filled(badge_r, CornerRadius::same(6), Color32::from_rgba_unmultiplied(0x11, 0x15, 0x1E, 238));
    painter.rect_stroke(badge_r, CornerRadius::same(6), Stroke::new(1.0, border), StrokeKind::Inside);

    // Green header pill inside floating card
    let pill_r = Rect::from_min_size(pos2(badge_r.left() + 6.0, badge_r.top() + 6.0), vec2(badge_w - 12.0, 15.0));
    painter.rect_filled(pill_r, CornerRadius::same(3), Color32::from_rgba_unmultiplied(0x4A, 0xDE, 0x80, 34));
    let sync_lbl = if last_game.is_some() {
        "LAST GAME SYNCED"
    } else {
        "READY TO IMPORT"
    };
    painter.text(pill_r.center(), Align2::CENTER_CENTER, sync_lbl, FontId::monospace(6.8), green);

    let rows: [(&str, &str); 3] = if let Some(g) = last_game {
        let res = g.result.as_str();
        [("1. e4", res), ("2. Nf3", "+0.28"), ("3. Bb5", "+0.34")]
    } else {
        [("1. e4", "+0.31"), ("2. Nf3", "+0.22"), ("3. Bc4", "+0.18")]
    };
    for (i, (mv, ev)) in rows.iter().enumerate() {
        let y = badge_r.top() + 30.0 + i as f32 * 12.0;
        painter.text(pos2(badge_r.left() + 8.0, y), Align2::LEFT_CENTER, *mv, FontId::monospace(8.0), fg);
        painter.text(
            pos2(badge_r.right() - 8.0, y),
            Align2::RIGHT_CENTER,
            *ev,
            FontId::monospace(7.8),
            INDEX_GOLD,
        );
    }

    let _ = (card_bg, Color::White);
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
