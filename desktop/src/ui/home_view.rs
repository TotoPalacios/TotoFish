use std::sync::Arc;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use egui::{
    Color32, CornerRadius, Layout, RichText, Sense, Stroke, StrokeKind, TextureHandle, Ui, Vec2,
};

use crate::analysis::openings::{opening_catalog, popular_opening_indices};
use crate::db::store::Store;
use crate::models::{ActivitySummary, GameRecord};
use crate::ui::theme::{
    badge_chip, display_font, display_text, palette, primary_button, section_kicker, studio_card,
    Palette,
};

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

pub fn render_home_view(
    ui: &mut Ui,
    ctx: &egui::Context,
    st: &HomeViewState,
    props: &HomeViewProps<'_>,
) -> HomeViewActions {
    let mut actions = HomeViewActions::default();
    let p = palette(ctx);

    // blink the hero pipe cursor smoothly without busy-looping
    let now_secs = ctx.input(|i| i.time);
    let cursor_on = ((now_secs * 1.85) as u64) % 2 == 0;
    ctx.request_repaint_after(Duration::from_millis(280));

    egui::ScrollArea::vertical()
        .id_salt("home_dashboard_scroll")
        .auto_shrink([false, false])
        .show(ui, |ui| {
            let avail_w = ui.available_width();
            let content_w = avail_w.min(1060.0).max(520.0);
            let side_pad = ((avail_w - content_w) * 0.5).max(16.0);

            egui::Frame::new()
                .inner_margin(egui::Margin {
                    left: side_pad as i8,
                    right: side_pad as i8,
                    top: 26,
                    bottom: 32,
                })
                .show(ui, |ui| {
                    ui.set_max_width(content_w);

                    // 1. Editorial Hero Stage
                    render_hero_stage(ui, p, props, cursor_on, &mut actions);
                    ui.add_space(22.0);

                    // 2. Oversized Hero Metrics Strip
                    render_metrics_strip(ui, p, st, props);
                    ui.add_space(22.0);

                    // 3. Three Clear First-Action Cards
                    section_kicker(ui, p, "START HERE");
                    ui.add_space(8.0);
                    render_action_cards(ui, p, st, props, &mut actions);

                    // 4. Recent Games editorial strip (if any games exist)
                    if !props.games.is_empty() {
                        ui.add_space(24.0);
                        section_kicker(ui, p, "RECENT GAMES");
                        ui.add_space(8.0);
                        render_recent_games(ui, p, props.games, props.pro_details, &mut actions);
                    }
                });
        });

    actions
}

fn render_hero_stage(
    ui: &mut Ui,
    p: Palette,
    props: &HomeViewProps<'_>,
    cursor_on: bool,
    actions: &mut HomeViewActions,
) {
    studio_card(p)
        .inner_margin(egui::Margin::symmetric(26, 24))
        .show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.add(egui::Image::new((
                    props.logo_hero.id(),
                    Vec2::splat(78.0),
                )));
                ui.add_space(20.0);

                ui.vertical(|ui| {
                    ui.horizontal(|ui| {
                        ui.label(
                            display_text("TOTOFISH STUDIO", 11.0)
                                .color(p.accent)
                                .strong(),
                        );
                        ui.label(RichText::new("  /  ").color(p.text_muted).size(11.0));
                        let (dot_col, status_txt) = if props.engine_available {
                            (
                                p.green,
                                props
                                    .engine_name
                                    .unwrap_or("Local Stockfish ready")
                                    .to_string(),
                            )
                        } else {
                            (p.accent, "Engine not installed (click to set up)".to_string())
                        };
                        let resp = ui.add(
                            egui::Button::new(
                                RichText::new(format!("* {}", status_txt))
                                    .color(dot_col)
                                    .size(11.0),
                            )
                            .frame(false),
                        );
                        if resp.clicked() {
                            actions.open_settings = true;
                        }
                    });

                    ui.add_space(6.0);

                    // Editorial hero phrase with blinking crimson vertical pipe cursor
                    let mut job = egui::text::LayoutJob::default();
                    job.wrap.max_width = ui.available_width();
                    job.append(
                        "If one move can change everything, imagine what a billion moves can do.",
                        0.0,
                        egui::TextFormat {
                            font_id: display_font(27.0),
                            color: p.text_primary,
                            ..Default::default()
                        },
                    );
                    job.append(
                        "|",
                        2.0,
                        egui::TextFormat {
                            font_id: display_font(28.0),
                            color: if cursor_on {
                                p.accent
                            } else {
                                Color32::TRANSPARENT
                            },
                            ..Default::default()
                        },
                    );
                    ui.label(job);

                    ui.add_space(6.0);
                    let subtitle = if props.pro_details {
                        "Local-first native Stockfish UCI studio: MultiPV analysis, SM-2 blunder drills, and full-history diagnostics."
                    } else {
                        "Your private chess coach and analysis studio. Review games in plain English, fix recurring mistakes, and master openings."
                    };
                    ui.label(RichText::new(subtitle).color(p.text_secondary).size(13.0));
                });
            });

            // subtle crimson hairline accent bar at bottom of hero
            ui.add_space(14.0);
            let (line_rect, _) =
                ui.allocate_exact_size(Vec2::new(ui.available_width(), 2.0), Sense::hover());
            let painter = ui.painter_at(line_rect);
            painter.rect_filled(line_rect, CornerRadius::same(1), p.border_subtle);
            let accent_w = (line_rect.width() * 0.16).min(120.0);
            let accent_rect =
                egui::Rect::from_min_size(line_rect.min, Vec2::new(accent_w, line_rect.height()));
            painter.rect_filled(accent_rect, CornerRadius::same(1), p.accent);
        });
}

fn render_metrics_strip(
    ui: &mut Ui,
    p: Palette,
    st: &HomeViewState,
    props: &HomeViewProps<'_>,
) {
    let total_games = props.games.len();
    let reviewed: Vec<&GameRecord> = props
        .games
        .iter()
        .filter(|g| g.review_id.is_some())
        .collect();
    let reviewed_count = reviewed.len();

    let (avg_acc, avg_acpl) = if !reviewed.is_empty() {
        let mut acc_sum = 0.0;
        let mut acc_n = 0usize;
        let mut acpl_sum = 0.0;
        let mut acpl_n = 0usize;
        for g in &reviewed {
            if let Some(a) = g.white_accuracy {
                acc_sum += a;
                acc_n += 1;
            }
            if let Some(a) = g.black_accuracy {
                acc_sum += a;
                acc_n += 1;
            }
            if let Some(c) = g.white_acpl {
                acpl_sum += c;
                acpl_n += 1;
            }
            if let Some(c) = g.black_acpl {
                acpl_sum += c;
                acpl_n += 1;
            }
        }
        (
            if acc_n > 0 { Some(acc_sum / acc_n as f64) } else { None },
            if acpl_n > 0 { Some(acpl_sum / acpl_n as f64) } else { None },
        )
    } else {
        (None, None)
    };

    ui.columns(3, |cols| {
        // Metric 1: Accuracy
        studio_card(p).show(&mut cols[0], |ui| {
            section_kicker(ui, p, "AVERAGE ACCURACY");
            ui.add_space(4.0);
            let val = avg_acc
                .map(|a| format!("{:.1}%", a))
                .unwrap_or_else(|| "--".to_string());
            let val_col = match avg_acc {
                Some(a) if a >= 80.0 => p.green,
                Some(a) if a >= 65.0 => p.text_primary,
                Some(_) => p.amber,
                None => p.text_muted,
            };
            ui.label(display_text(val, 36.0).color(val_col).strong());
            let sub = if props.pro_details {
                match avg_acpl {
                    Some(c) => format!("Avg {:.1} ACPL across {} reviewed", c, reviewed_count),
                    None => "Review a game to compute ACPL".to_string(),
                }
            } else if reviewed_count > 0 {
                format!("Across {} reviewed games", reviewed_count)
            } else {
                "Review a game to see your score".to_string()
            };
            ui.label(RichText::new(sub).color(p.text_secondary).size(12.0));
        });

        // Metric 2: Games Reviewed
        studio_card(p).show(&mut cols[1], |ui| {
            section_kicker(ui, p, "GAMES REVIEWED");
            ui.add_space(4.0);
            ui.label(
                display_text(format!("{}", reviewed_count), 36.0)
                    .color(p.text_primary)
                    .strong(),
            );
            let sub = if total_games == 0 {
                "Import from Chess.com, Lichess, or PGN".to_string()
            } else {
                format!("of {} games in your library", total_games)
            };
            ui.label(RichText::new(sub).color(p.text_secondary).size(12.0));
        });

        // Metric 3: Training Streak
        studio_card(p).show(&mut cols[2], |ui| {
            section_kicker(ui, p, "TRAINING STREAK");
            ui.add_space(4.0);
            let streak = st.activity.streak;
            let streak_txt = if streak == 1 {
                "1 day".to_string()
            } else {
                format!("{} days", streak)
            };
            let streak_col = if streak > 0 { p.accent } else { p.text_primary };
            ui.label(display_text(streak_txt, 36.0).color(streak_col).strong());
            let due = st.activity.due_drills;
            let sub = if due > 0 {
                format!("{} mistake drills ready today", due)
            } else {
                "No overdue drills right now".to_string()
            };
            ui.label(RichText::new(sub).color(p.text_secondary).size(12.0));
        });
    });
}

fn render_action_cards(
    ui: &mut Ui,
    p: Palette,
    st: &HomeViewState,
    props: &HomeViewProps<'_>,
    actions: &mut HomeViewActions,
) {
    let last_game = props.games.first();
    let due_drills = st.activity.due_drills;
    let daily_opening = pick_daily_opening(&st.favorite_pgns);

    ui.columns(3, |cols| {
        // Card 1: Review Last Game
        action_card(&mut cols[0], p, "01", "Review Last Game", |ui| {
            if let Some(g) = last_game {
                ui.label(
                    RichText::new(format!("{} vs {}", g.white_player, g.black_player))
                        .color(p.text_primary)
                        .strong()
                        .size(13.5),
                );
                let op = g
                    .opening_name
                    .as_deref()
                    .filter(|s| !s.is_empty())
                    .unwrap_or("Imported game");
                ui.label(
                    RichText::new(format!("{}  |  Result {}", op, g.result))
                        .color(p.text_secondary)
                        .size(12.0),
                );
                ui.add_space(12.0);
                let btn_lbl = if g.review_id.is_some() {
                    "Open Analysis"
                } else {
                    "Review Now"
                };
                if ui.add(primary_button(btn_lbl)).clicked() {
                    actions.open_game_id = Some(g.id);
                }
            } else {
                ui.label(
                    RichText::new("No games imported yet")
                        .color(p.text_primary)
                        .strong()
                        .size(13.5),
                );
                ui.label(
                    RichText::new("Pull your recent games from Chess.com, Lichess, or a PGN file.")
                        .color(p.text_secondary)
                        .size(12.0),
                );
                ui.add_space(12.0);
                if ui.add(primary_button("Import Games")).clicked() {
                    actions.open_import = true;
                }
            }
        });

        // Card 2: Fix 3 Mistakes
        action_card(&mut cols[1], p, "02", "Fix 3 Mistakes", |ui| {
            if due_drills > 0 {
                ui.label(
                    RichText::new(format!("{} positions waiting", due_drills))
                        .color(p.text_primary)
                        .strong()
                        .size(13.5),
                );
                let desc = if props.pro_details {
                    "Spaced-repetition SM-2 blunder drills extracted from your reviewed games."
                } else {
                    "Replay your toughest moments from real games until the winning move feels automatic."
                };
                ui.label(RichText::new(desc).color(p.text_secondary).size(12.0));
                ui.add_space(12.0);
                if ui.button(RichText::new("Start Mistake Drills").strong()).clicked() {
                    actions.open_drills = true;
                }
            } else {
                ui.label(
                    RichText::new("All caught up on drills")
                        .color(p.text_primary)
                        .strong()
                        .size(13.5),
                );
                ui.label(
                    RichText::new("Practice tactical patterns, checkmates, and endgames in the Academy.")
                        .color(p.text_secondary)
                        .size(12.0),
                );
                ui.add_space(12.0);
                if ui.button(RichText::new("Open Academy").strong()).clicked() {
                    actions.open_academy = true;
                }
            }
        });

        // Card 3: Daily Opening
        action_card(&mut cols[2], p, "03", "Daily Opening", |ui| {
            if let Some((eco, name, pgn, is_fav)) = daily_opening {
                ui.horizontal(|ui| {
                    ui.label(
                        RichText::new(name)
                            .color(p.text_primary)
                            .strong()
                            .size(13.5),
                    );
                });
                let meta_line = if props.pro_details {
                    format!(
                        "{}  |  {}",
                        eco,
                        if is_fav { "From your Favorites" } else { "Most Popular" }
                    )
                } else if is_fav {
                    "Picked from your Favorites".to_string()
                } else {
                    "Featured classic opening".to_string()
                };
                ui.label(RichText::new(meta_line).color(p.text_secondary).size(11.5));
                ui.add_space(2.0);
                ui.label(
                    RichText::new(pgn)
                        .monospace()
                        .color(p.text_muted)
                        .size(11.0),
                );
                ui.add_space(10.0);
                if ui.button(RichText::new("Explore Opening").strong()).clicked() {
                    actions.open_repertoire_library = true;
                }
            } else {
                ui.label(
                    RichText::new("Opening Library")
                        .color(p.text_primary)
                        .strong()
                        .size(13.5),
                );
                ui.label(
                    RichText::new("Browse 3,800+ openings, star favorites, and build your repertoire.")
                        .color(p.text_secondary)
                        .size(12.0),
                );
                ui.add_space(12.0);
                if ui.button(RichText::new("Open Library").strong()).clicked() {
                    actions.open_repertoire_library = true;
                }
            }
        });
    });
}

fn action_card(
    ui: &mut Ui,
    p: Palette,
    step_num: &str,
    title: &str,
    body: impl FnOnce(&mut Ui),
) {
    studio_card(p).show(ui, |ui| {
        ui.set_min_height(150.0);
        ui.horizontal(|ui| {
            badge_chip(ui, step_num, p.accent, p.accent_soft);
            ui.add_space(4.0);
            ui.label(display_text(title, 16.0).color(p.text_primary).strong());
        });
        ui.add_space(10.0);
        body(ui);
    });
}

fn render_recent_games(
    ui: &mut Ui,
    p: Palette,
    games: &[GameRecord],
    pro_details: bool,
    actions: &mut HomeViewActions,
) {
    studio_card(p)
        .inner_margin(egui::Margin::symmetric(14, 10))
        .show(ui, |ui| {
            for (idx, g) in games.iter().take(4).enumerate() {
                if idx > 0 {
                    ui.separator();
                }
                let (row_rect, resp) = ui.allocate_exact_size(
                    Vec2::new(ui.available_width(), 34.0),
                    Sense::click(),
                );
                if resp.hovered() {
                    ui.painter().rect_filled(
                        row_rect,
                        CornerRadius::same(6),
                        p.bg_elevated,
                    );
                    ui.painter().rect_stroke(
                        row_rect,
                        CornerRadius::same(6),
                        Stroke::new(1.0, p.border_subtle),
                        StrokeKind::Inside,
                    );
                    ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
                }
                ui.scope_builder(egui::UiBuilder::new().max_rect(row_rect.shrink2(Vec2::new(8.0, 4.0))), |ui| {
                    ui.horizontal_centered(|ui| {
                        ui.label(
                            RichText::new(format!("{} vs {}", g.white_player, g.black_player))
                                .color(p.text_primary)
                                .strong()
                                .size(12.5),
                        );
                        if let Some(op) = g.opening_name.as_deref().filter(|s| !s.is_empty()) {
                            ui.label(
                                RichText::new(format!("  -  {}", op))
                                    .color(p.text_secondary)
                                    .size(11.5),
                            );
                        }
                        ui.with_layout(Layout::right_to_left(egui::Align::Center), |ui| {
                            if let (Some(wa), Some(ba)) = (g.white_accuracy, g.black_accuracy) {
                                let acc_lbl = if pro_details {
                                    format!(
                                        "W {:.0}% / B {:.0}% ({:.0}/{:.0} ACPL)",
                                        wa,
                                        ba,
                                        g.white_acpl.unwrap_or(0.0),
                                        g.black_acpl.unwrap_or(0.0)
                                    )
                                } else {
                                    format!("Accuracy {:.0}% / {:.0}%", wa, ba)
                                };
                                badge_chip(
                                    ui,
                                    &acc_lbl,
                                    p.green,
                                    Color32::from_rgba_unmultiplied(0x4A, 0xDE, 0x80, 28),
                                );
                            } else {
                                badge_chip(ui, "Needs review", p.text_muted, p.bg_elevated);
                            }
                            ui.add_space(6.0);
                            ui.label(
                                RichText::new(&g.result)
                                    .monospace()
                                    .color(p.text_secondary)
                                    .size(11.5),
                            );
                        });
                    });
                });
                if resp.clicked() {
                    actions.open_game_id = Some(g.id);
                }
            }
        });
}

fn pick_daily_opening(favorite_pgns: &[String]) -> Option<(&'static str, &'static str, &'static str, bool)> {
    let catalog = opening_catalog();
    if catalog.is_empty() {
        return None;
    }
    let day_seed = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| (d.as_secs() / 86_400) as usize)
        .unwrap_or(0);

    // Prefer a favorite opening if the user has starred any
    if !favorite_pgns.is_empty() {
        let mut fav_indices: Vec<usize> = catalog
            .iter()
            .enumerate()
            .filter(|(_, e)| favorite_pgns.iter().any(|f| f == &e.pgn))
            .map(|(i, _)| i)
            .collect();
        if !fav_indices.is_empty() {
            fav_indices.sort_unstable();
            let chosen = fav_indices[day_seed % fav_indices.len()];
            let e = &catalog[chosen];
            return Some((&e.eco, &e.name, &e.pgn, true));
        }
    }

    let popular = popular_opening_indices();
    if !popular.is_empty() {
        let chosen = popular[day_seed % popular.len()];
        if let Some(e) = catalog.get(chosen) {
            return Some((&e.eco, &e.name, &e.pgn, false));
        }
    }

    let e = &catalog[day_seed % catalog.len()];
    Some((&e.eco, &e.name, &e.pgn, false))
}
