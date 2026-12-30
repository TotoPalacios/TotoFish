use egui::{Color32, CornerRadius, RichText, Ui};

use crate::config::ReviewMode;
use crate::models::{BatchReviewStatus, DiagnosticsData};
use crate::ui::charts::render_blunder_bars;
use crate::ui::theme::{
    grade_meta, primary_button, subtle_card_frame, ACCENT_RED, BG_CHART, GREEN, INFO_BLUE,
    TEXT_MUTED, TEXT_PRIMARY, TEXT_SECONDARY,
};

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

pub fn render_diagnostics_view(
    ui: &mut Ui,
    st: &mut DiagnosticsViewState,
    batch: &BatchReviewStatus,
    engine_available: bool,
) -> DiagnosticsActions {
    let mut actions = DiagnosticsActions::default();

    // filters & batch review toolbar
    subtle_card_frame().show(ui, |ui| {
        ui.horizontal_wrapped(|ui| {
            let prev_player = st.player_filter.clone();
            let prev_color = st.color_filter.clone();
            let prev_tc = st.time_class_filter.clone();

            ui.label(RichText::new("Player:").color(TEXT_SECONDARY));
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
                        ui.label(RichText::new("No games imported yet.").color(TEXT_MUTED));
                    } else if let Some(ref d) = st.data {
                        for p in &d.players {
                            ui.selectable_value(
                                &mut st.player_filter,
                                p.name.clone(),
                                format!("{} ({})", p.name, p.games),
                            );
                        }
                    }
                });

            ui.label(RichText::new("Color:").color(TEXT_SECONDARY));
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

            ui.label(RichText::new("Time:").color(TEXT_SECONDARY));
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

            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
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
                        .width(72.0)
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
                        .width(88.0)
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
            let frac = if batch.total > 0 {
                (batch.done as f32 + (batch.current_ply_pct as f32 / 100.0)) / batch.total as f32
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

    ui.add_space(6.0);
    let Some(ref data) = st.data else {
        ui.label(RichText::new("Loading diagnostics...").color(TEXT_MUTED));
        return actions;
    };

    egui::ScrollArea::vertical().id_salt("diag_scroll").show(ui, |ui| {
        // Today's plan + 7-day activity streak
        subtle_card_frame().show(ui, |ui| {
            ui.horizontal_wrapped(|ui| {
                ui.vertical(|ui| {
                    ui.label(RichText::new("TODAY'S PLAN").color(TEXT_MUTED).size(10.5).strong());
                    ui.horizontal(|ui| {
                        if ui
                            .button(format!("{} due drills", data.activity.due_drills))
                            .clicked()
                        {
                            actions.go_drills = true;
                        }
                        if ui
                            .button(format!(
                                "{} due repertoire",
                                data.activity.due_repertoire_nodes
                            ))
                            .clicked()
                        {
                            actions.go_repertoire = true;
                        }
                        ui.label(
                            RichText::new(format!(
                                "{} unreviewed games",
                                data.overview.unreviewed_games
                            ))
                            .color(TEXT_SECONDARY),
                        );
                    });
                });
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    ui.vertical(|ui| {
                        ui.label(
                            RichText::new(format!("{} DAY STREAK", data.activity.streak))
                                .color(if data.activity.streak > 0 {
                                    GREEN
                                } else {
                                    TEXT_MUTED
                                })
                                .strong()
                                .size(11.0),
                        );
                        ui.horizontal(|ui| {
                            for d in &data.activity.days {
                                let (r, _) = ui.allocate_exact_size(egui::vec2(22.0, 20.0), egui::Sense::hover());
                                let fill = if d.active {
                                    Color32::from_rgba_unmultiplied(0x4A, 0xDE, 0x80, 120)
                                } else {
                                    BG_CHART
                                };
                                ui.painter().rect_filled(r, CornerRadius::same(4), fill);
                                ui.painter().text(
                                    r.center(),
                                    egui::Align2::CENTER_CENTER,
                                    &d.label,
                                    egui::FontId::proportional(10.0),
                                    if d.active { TEXT_PRIMARY } else { TEXT_MUTED },
                                );
                            }
                        });
                    });
                });
            });
        });

        ui.add_space(8.0);
        // KPI cards
        ui.horizontal_wrapped(|ui| {
            kpi_card(
                ui,
                "REVIEWED",
                &format!("{} / {}", data.overview.reviewed_games, data.overview.total_games),
                &format!(
                    "{}W - {}D - {}L",
                    data.overview.wins, data.overview.draws, data.overview.losses
                ),
            );
            kpi_card(
                ui,
                "WHITE ACC / ACPL",
                &format!("{:.1}%", data.overview.white_accuracy),
                &format!("ACPL {:.1}", data.overview.white_acpl),
            );
            kpi_card(
                ui,
                "BLACK ACC / ACPL",
                &format!("{:.1}%", data.overview.black_accuracy),
                &format!("ACPL {:.1}", data.overview.black_acpl),
            );
            kpi_card(
                ui,
                "BLUNDERS / GAME",
                &format!("{:.2}", data.overview.avg_blunders_per_game),
                "average",
            );
        });

        ui.add_space(8.0);
        // phase accuracy
        subtle_card_frame().show(ui, |ui| {
            ui.set_min_width(ui.available_width());
            ui.label(RichText::new("PHASE ACCURACY").color(TEXT_MUTED).size(10.5).strong());
            egui::Grid::new("diag_phase_grid").num_columns(3).spacing([28.0, 4.0]).show(ui, |ui| {
                ui.label(RichText::new("Phase").color(TEXT_MUTED));
                ui.label(RichText::new("White").color(TEXT_MUTED));
                ui.label(RichText::new("Black").color(TEXT_MUTED));
                ui.end_row();
                for (name, wv, bv) in [
                    ("Opening", data.phase_accuracy.white.opening, data.phase_accuracy.black.opening),
                    ("Middlegame", data.phase_accuracy.white.middlegame, data.phase_accuracy.black.middlegame),
                    ("Endgame", data.phase_accuracy.white.endgame, data.phase_accuracy.black.endgame),
                ] {
                    ui.label(name);
                    ui.label(
                        RichText::new(wv.map(|v| format!("{:.1}%", v)).unwrap_or_else(|| "-".into()))
                            .monospace(),
                    );
                    ui.label(
                        RichText::new(bv.map(|v| format!("{:.1}%", v)).unwrap_or_else(|| "-".into()))
                            .monospace(),
                    );
                    ui.end_row();
                }
            });
        });

        ui.add_space(8.0);
        // opening eval bleed table
        subtle_card_frame().show(ui, |ui| {
            ui.set_min_width(ui.available_width());
            ui.label(RichText::new("OPENING EVAL BLEED").color(TEXT_MUTED).size(10.5).strong());
            if data.opening_bleed.is_empty() {
                ui.label(RichText::new("No reviewed openings yet.").color(TEXT_MUTED));
            } else {
                egui::Grid::new("bleed_grid").num_columns(6).spacing([14.0, 4.0]).striped(true).show(ui, |ui| {
                    for h in ["Color", "ECO", "Opening", "W/D/L", "Exit Eval", "Blunder %"] {
                        ui.label(RichText::new(h).color(TEXT_MUTED).size(11.0));
                    }
                    ui.end_row();
                    for row in data.opening_bleed.iter().take(12) {
                        ui.label(&row.color);
                        ui.label(RichText::new(&row.eco).monospace());
                        ui.label(&row.opening_name);
                        ui.label(RichText::new(format!("{}/{}/{}", row.wins, row.draws, row.losses)).monospace());
                        let ev_pawns = row.avg_eval_cp_at_exit / 100.0;
                        ui.label(
                            RichText::new(format!("{:+.2}", ev_pawns))
                                .monospace()
                                .color(if ev_pawns < -0.5 { ACCENT_RED } else { GREEN }),
                        );
                        ui.label(RichText::new(format!("{:.1}%", row.blunder_rate_pct)).monospace());
                        ui.end_row();
                    }
                });
            }
        });

        ui.add_space(8.0);
        // time trouble charts + worst moves
        ui.columns(2, |cols| {
            subtle_card_frame().show(&mut cols[0], |ui| {
                ui.label(RichText::new("BLUNDER RATE BY CLOCK").color(TEXT_MUTED).size(10.5).strong());
                render_blunder_bars(ui, &data.time_trouble.clock_buckets);
            });
            subtle_card_frame().show(&mut cols[1], |ui| {
                ui.label(RichText::new("BLUNDER RATE BY THINK TIME").color(TEXT_MUTED).size(10.5).strong());
                render_blunder_bars(ui, &data.time_trouble.think_buckets);
            });
        });

        if !data.time_trouble.worst_moves.is_empty() {
            ui.add_space(6.0);
            subtle_card_frame().show(ui, |ui| {
                ui.set_min_width(ui.available_width());
                ui.label(RichText::new("WORST TIME-TROUBLE MOVES (< 60s)").color(TEXT_MUTED).size(10.5).strong());
                for m in &data.time_trouble.worst_moves {
                    let meta = grade_meta(&m.classification);
                    let lbl = format!(
                        "{}. {} vs {}  ({:.0}s left, -{:.0}% win)  -  {}",
                        m.move_number, m.san, m.opponent, m.clock_seconds, m.win_loss, m.headline
                    );
                    if ui
                        .add(egui::Button::new(RichText::new(lbl).color(meta.color).size(11.5)).frame(false))
                        .clicked()
                    {
                        actions.inspect_move = Some((m.game_id, m.ply));
                    }
                }
            });
        }

        ui.add_space(8.0);
        // blown wins
        subtle_card_frame().show(ui, |ui| {
            ui.set_min_width(ui.available_width());
            ui.label(RichText::new("BLOWN WINNING POSITIONS (>= 80% WIN CHANCE)").color(TEXT_MUTED).size(10.5).strong());
            if data.blown_wins.is_empty() {
                ui.label(RichText::new("No blown wins recorded for this filter.").color(TEXT_MUTED));
            } else {
                for bw in &data.blown_wins {
                    ui.horizontal_wrapped(|ui| {
                        ui.label(
                            RichText::new(format!(
                                "vs {} ({}, {}) - peak {:.0}% -> slip {} (-{:.0}%)",
                                bw.opponent, bw.color, bw.result, bw.peak_win_pct, bw.slip_san, bw.slip_win_loss
                            ))
                            .size(11.5),
                        );
                        if ui.small_button("Inspect").clicked() {
                            actions.inspect_move = Some((bw.game_id, bw.slip_ply));
                        }
                        if ui.small_button("Spar").clicked() {
                            let col = if bw.color == "black" {
                                shakmaty::Color::Black
                            } else {
                                shakmaty::Color::White
                            };
                            actions.spar_blown_win = Some((
                                bw.fen_at_peak.clone(),
                                format!("vs {} ({:.0}% peak)", bw.opponent, bw.peak_win_pct),
                                col,
                            ));
                        }
                    });
                }
            }
        });

        ui.add_space(8.0);
        // recurring tactical motifs
        subtle_card_frame().show(ui, |ui| {
            ui.set_min_width(ui.available_width());
            ui.label(RichText::new("RECURRING TACTICAL THEMES").color(TEXT_MUTED).size(10.5).strong());
            if data.tactical_themes.is_empty() {
                ui.label(RichText::new("No tactical motif data yet.").color(TEXT_MUTED));
            } else {
                for theme in &data.tactical_themes {
                    ui.horizontal(|ui| {
                        ui.label(
                            RichText::new(theme.tag.replace('_', " "))
                                .strong()
                                .color(INFO_BLUE),
                        );
                        ui.label(
                            RichText::new(format!(
                                "{}x  ({} blunders, avg -{:.1}% win)",
                                theme.count, theme.blunder_count, theme.avg_win_loss
                            ))
                            .monospace()
                            .color(TEXT_SECONDARY)
                            .size(11.0),
                        );
                    });
                    ui.horizontal_wrapped(|ui| {
                        for ex in &theme.examples {
                            let lbl = format!(
                                "{}. {} vs {} (-{:.0}%)",
                                ex.move_number, ex.san, ex.opponent, ex.win_loss
                            );
                            if ui.small_button(lbl).clicked() {
                                actions.inspect_move = Some((ex.game_id, ex.ply));
                            }
                        }
                    });
                    ui.add_space(3.0);
                }
            }
        });
    });

    actions
}

fn kpi_card(ui: &mut Ui, label: &str, value: &str, sub: &str) {
    egui::Frame::new()
        .fill(crate::ui::theme::BG_SURFACE)
        .stroke(egui::Stroke::new(1.0, crate::ui::theme::BORDER_SUBTLE))
        .corner_radius(CornerRadius::same(8))
        .inner_margin(egui::Margin::symmetric(14, 10))
        .show(ui, |ui| {
            ui.set_min_width(150.0);
            ui.label(RichText::new(label).color(TEXT_MUTED).size(10.0).strong());
            ui.label(RichText::new(value).monospace().color(TEXT_PRIMARY).size(19.0).strong());
            ui.label(RichText::new(sub).color(TEXT_SECONDARY).size(11.0));
        });
}
