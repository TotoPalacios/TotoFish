use std::sync::Arc;

use crossbeam_channel::{unbounded, Receiver, Sender};
use egui::{Context, RichText, Ui};

use crate::analysis::explorer::query_tablebase;
use crate::analysis::reviewer::export_annotated_pgn;
use crate::chess_util::{count_pieces, format_clock, format_eval, format_nodes, pv_to_san};
use crate::config::ReviewMode;
use crate::db::store::Store;
use crate::models::{
    BaseMove, DeepDiveSnapshot, GameRecord, GameReview, MoveReview, ReviewProgress,
    TablebaseResponse,
};
use crate::ui::charts::{render_eval_chart, render_eval_timeline};
use crate::ui::explorer_panel::{ExplorerAction, ExplorerWidgetState};
use crate::ui::theme::{
    badge_chip, display_text, grade_meta, palette, primary_button, section_kicker,
    studio_card_elevated, subtle_card_frame, ACCENT_RED, GREEN, INFO_BLUE, TEXT_MUTED,
    TEXT_PRIMARY, TEXT_SECONDARY,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AnalysisTab {
    Review,
    Summary,
    Explorer,
    Deep,
}

pub struct ReviewPanelState {
    pub active_tab: AnalysisTab,
    pub explorer: ExplorerWidgetState,
    pub hovered_arrow_uci: Option<String>,
    pub tb_data: Option<TablebaseResponse>,
    tb_last_fen: String,
    tb_tx: Sender<(String, TablebaseResponse)>,
    tb_rx: Receiver<(String, TablebaseResponse)>,
    pub export_status: Option<String>,
    pub selected_grade_filter: Option<String>,
    last_scrolled_ply: usize,
}

impl Default for ReviewPanelState {
    fn default() -> Self {
        let (tb_tx, tb_rx) = unbounded();
        Self {
            active_tab: AnalysisTab::Summary,
            explorer: ExplorerWidgetState::default(),
            hovered_arrow_uci: None,
            tb_data: None,
            tb_last_fen: String::new(),
            tb_tx,
            tb_rx,
            export_status: None,
            selected_grade_filter: None,
            last_scrolled_ply: usize::MAX,
        }
    }
}

pub struct ReviewPanelProps<'a> {
    pub game: Option<&'a GameRecord>,
    pub base_moves: &'a [BaseMove],
    pub review: Option<&'a GameReview>,
    pub current_ply: usize,
    pub active_fen: &'a str,
    pub engine_available: bool,
    pub review_mode: ReviewMode,
    pub review_depth: u32,
    pub is_reviewing: bool,
    pub review_progress: Option<&'a ReviewProgress>,
    pub review_error: Option<&'a str>,
    pub is_deep_reviewing: bool,
    pub deep_review_progress: Option<&'a ReviewProgress>,
    pub deep_target_depth: u32,
    pub deep_multipv: usize,
    pub deep_running: bool,
    pub deep_auto_follow: bool,
    pub deep_snapshot: Option<&'a DeepDiveSnapshot>,
    pub deep_error: Option<&'a str>,
    pub llm_enabled: bool,
    pub narrating_ply: Option<usize>,
    pub pro_details: bool,
}

#[derive(Default)]
pub struct ReviewPanelActions {
    pub set_review_mode: Option<ReviewMode>,
    pub set_review_depth: Option<u32>,
    pub run_review: bool,
    pub cancel_review: bool,
    pub run_deep_review: bool,
    pub select_ply: Option<usize>,
    pub explore_line: Option<(String, Vec<String>)>,
    pub open_game_move: Option<(i64, usize)>,
    pub play_explorer_uci: Option<String>,
    pub set_deep_depth: Option<u32>,
    pub set_deep_multipv: Option<usize>,
    pub set_deep_auto_follow: Option<bool>,
    pub toggle_deep_dive: Option<bool>,
    pub narrate_ply: Option<usize>,
    pub spar_here: Option<(String, String, shakmaty::Color)>,
}

#[allow(clippy::too_many_arguments)]
pub fn render_review_panel(
    ui: &mut Ui,
    ctx: &Context,
    store: &Arc<Store>,
    st: &mut ReviewPanelState,
    props: &ReviewPanelProps<'_>,
) -> ReviewPanelActions {
    let mut actions = ReviewPanelActions::default();
    st.hovered_arrow_uci = None;
    let p = palette(ctx);

    // drain tablebase async responses
    while let Ok((fen, resp)) = st.tb_rx.try_recv() {
        if fen == st.tb_last_fen {
            st.tb_data = Some(resp);
        }
    }

    // Sleek editorial underline tabs matching the Game Review mockup
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 18.0;
        for (tab, label) in [
            (AnalysisTab::Summary, "Review Summary"),
            (AnalysisTab::Review, "Move-by-Move"),
            (
                AnalysisTab::Deep,
                if props.pro_details {
                    "Deep Dive"
                } else {
                    "Analysis Board"
                },
            ),
            (AnalysisTab::Explorer, "Explorer"),
        ] {
            let active = st.active_tab == tab;
            let resp = ui.add(
                egui::Button::new(
                    RichText::new(label)
                        .color(if active { p.text_primary } else { p.text_muted })
                        .size(12.2)
                        .strong(),
                )
                .frame(false),
            );
            if resp.hovered() {
                ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
            }
            if active {
                let r = resp.rect;
                ui.painter().line_segment(
                    [
                        egui::pos2(r.left(), r.bottom() + 4.0),
                        egui::pos2(r.right(), r.bottom() + 4.0),
                    ],
                    egui::Stroke::new(2.0, p.text_primary),
                );
            }
            if resp.clicked() {
                st.active_tab = tab;
            }
        }
    });
    ui.add_space(4.0);
    ui.separator();
    ui.add_space(6.0);

    match st.active_tab {
        AnalysisTab::Review => render_review_tab(ui, st, props, &mut actions),
        AnalysisTab::Summary => render_summary_tab(ui, st, props, &mut actions),
        AnalysisTab::Explorer => {
            match st.explorer.render(
                ui,
                ctx,
                store,
                props.active_fen,
                Some("Click to explore this move"),
                true,
            ) {
                ExplorerAction::SelectMove(mv) => {
                    actions.play_explorer_uci = Some(mv.uci);
                }
                ExplorerAction::OpenGame { game_id, ply } => {
                    actions.open_game_move = Some((game_id, ply));
                }
                ExplorerAction::None => {}
            }
        }
        AnalysisTab::Deep => render_deep_tab(ui, ctx, st, props, &mut actions),
    }

    actions
}

fn render_review_tab(
    ui: &mut Ui,
    st: &mut ReviewPanelState,
    props: &ReviewPanelProps<'_>,
    actions: &mut ReviewPanelActions,
) {
    let has_game = props.game.is_some();
    if has_game {
        ui.horizontal_wrapped(|ui| {
            let mut mode = props.review_mode;
            egui::ComboBox::from_id_salt("panel_rev_mode")
                .width(120.0)
                .selected_text(mode.label())
                .show_ui(ui, |ui| {
                    for m in ReviewMode::ALL {
                        if ui
                            .selectable_value(&mut mode, m, format!("{} ({})", m.label(), m.hint()))
                            .clicked()
                        {
                            actions.set_review_mode = Some(m);
                        }
                    }
                });
            if props.review_mode == ReviewMode::Exact {
                let mut d = props.review_depth;
                if ui
                    .add(egui::DragValue::new(&mut d).range(6..=36).prefix("d"))
                    .changed()
                {
                    actions.set_review_depth = Some(d);
                }
            }
            if props.is_reviewing {
                if ui.button("Stop").clicked() {
                    actions.cancel_review = true;
                }
            } else {
                let label = if props.review.is_some() {
                    "Re-review"
                } else {
                    "Review Game"
                };
                if ui
                    .add_enabled(props.engine_available, primary_button(label))
                    .clicked()
                {
                    actions.run_review = true;
                }
            }
            if props.review.is_some() && !props.is_reviewing {
                let lbl = if props.is_deep_reviewing {
                    "Deepening..."
                } else {
                    "Deep Review"
                };
                if ui
                    .add_enabled(
                        props.engine_available && !props.is_deep_reviewing,
                        egui::Button::new(lbl),
                    )
                    .clicked()
                {
                    actions.run_deep_review = true;
                }
            }
        });

        if let Some(p) = props.review_progress.filter(|_| props.is_reviewing) {
            let frac = (p.percent / 100.0).clamp(0.0, 1.0) as f32;
            ui.add(
                egui::ProgressBar::new(frac)
                    .text(format!(
                        "{} {}/{} ({:.0}%)",
                        p.label.as_deref().unwrap_or("Reviewing"),
                        p.done,
                        p.total,
                        p.percent
                    )),
            );
        }
        if let Some(p) = props.deep_review_progress.filter(|_| props.is_deep_reviewing) {
            let frac = (p.percent / 100.0).clamp(0.0, 1.0) as f32;
            ui.add(
                egui::ProgressBar::new(frac)
                    .text(format!("Smart Deep Review {}/{}", p.done, p.total)),
            );
        }
        if let Some(err) = props.review_error {
            subtle_card_frame().show(ui, |ui| {
                ui.label(RichText::new(err).color(ACCENT_RED).size(11.5));
            });
        }
    }

    if let Some(review) = props.review {
        if let Some(clicked_ply) = render_eval_chart(ui, &review.moves, props.current_ply) {
            actions.select_ply = Some(clicked_ply);
        }
        ui.add_space(4.0);

        // active move grade card
        let p = palette(ui.ctx());
        if props.current_ply > 0 {
            if let Some(mv) = review.moves.get(props.current_ply - 1) {
                render_move_card(ui, st, mv, props, actions);
                ui.add_space(8.0);
            }
        } else {
            studio_card_elevated(p).show(ui, |ui| {
                let op = review
                    .opening_name
                    .as_deref()
                    .filter(|s| !s.is_empty())
                    .unwrap_or("Starting position");
                section_kicker(ui, p, "OPENING");
                ui.label(display_text(op, 16.0).color(p.text_primary).strong());
                ui.add_space(4.0);
                let line = if props.pro_details {
                    format!(
                        "White {:.1}% ({:.1} ACPL)  |  Black {:.1}% ({:.1} ACPL)",
                        review.white_accuracy,
                        review.white_acpl,
                        review.black_accuracy,
                        review.black_acpl
                    )
                } else {
                    format!(
                        "White {:.1}% accuracy  |  Black {:.1}% accuracy",
                        review.white_accuracy, review.black_accuracy
                    )
                };
                ui.label(RichText::new(line).color(p.text_secondary).size(12.0));
            });
            ui.add_space(8.0);
        }

        // scrollable move table (two columns per move number)
        render_move_table_reviewed(ui, &review.moves, props.current_ply, &mut st.last_scrolled_ply, actions);
    } else if !props.base_moves.is_empty() {
        let p = palette(ui.ctx());
        studio_card_elevated(p).show(ui, |ui| {
            ui.label(
                RichText::new("This game has not been reviewed yet. Click Review Game to analyze every move.")
                    .color(p.text_secondary)
                    .size(12.0),
            );
        });
        ui.add_space(6.0);
        render_move_table_base(ui, props.base_moves, props.current_ply, &mut st.last_scrolled_ply, actions);
    } else {
        let p = palette(ui.ctx());
        ui.label(
            RichText::new("Import a game from Chess.com, Lichess, or PGN to begin reviewing.")
                .color(p.text_muted)
                .size(12.5),
        );
    }
}

fn friendly_eval_label(cp: Option<i32>, mate: Option<i32>, pro_details: bool) -> String {
    let raw = format_eval(cp, mate);
    if pro_details {
        return raw;
    }
    if let Some(m) = mate {
        return if m > 0 {
            format!("White mates in {}", m)
        } else {
            format!("Black mates in {}", m.abs())
        };
    }
    let c = cp.unwrap_or(0);
    if c.abs() <= 35 {
        format!("Equal ({})", raw)
    } else if c > 250 {
        format!("White winning ({})", raw)
    } else if c > 0 {
        format!("White ahead ({})", raw)
    } else if c < -250 {
        format!("Black winning ({})", raw)
    } else {
        format!("Black ahead ({})", raw)
    }
}

fn render_move_card(
    ui: &mut Ui,
    st: &mut ReviewPanelState,
    mv: &MoveReview,
    props: &ReviewPanelProps<'_>,
    actions: &mut ReviewPanelActions,
) {
    let meta = grade_meta(&mv.classification);
    let p = palette(ui.ctx());

    let frame_resp = studio_card_elevated(p)
        .inner_margin(egui::Margin {
            left: 16,
            right: 14,
            top: 12,
            bottom: 12,
        })
        .show(ui, |ui| {
            // Header: display move notation + grade pill + eval readout
            ui.horizontal(|ui| {
                let sep = if mv.color == "white" { "." } else { "..." };
                ui.label(
                    display_text(format!("{}{} {}", mv.move_number, sep, mv.san), 18.0)
                        .color(p.text_primary)
                        .strong(),
                );
                ui.add_space(4.0);
                badge_chip(ui, &format!("{} {}", meta.glyph, meta.label), meta.color, meta.bg);
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    ui.label(
                        RichText::new(friendly_eval_label(
                            mv.eval_after_cp,
                            mv.mate_after,
                            props.pro_details,
                        ))
                        .monospace()
                        .color(p.text_secondary)
                        .size(11.5),
                    );
                });
            });

            ui.add_space(6.0);
            ui.label(
                display_text(&mv.headline, 14.0)
                    .color(p.text_primary)
                    .strong(),
            );
            if !mv.explanation.is_empty() {
                ui.add_space(2.0);
                ui.label(
                    RichText::new(&mv.explanation)
                        .color(p.text_secondary)
                        .size(12.2),
                );
            }

            if !mv.tactical_tags.is_empty() {
                ui.add_space(6.0);
                ui.horizontal_wrapped(|ui| {
                    for tag in &mv.tactical_tags {
                        badge_chip(
                            ui,
                            &tag.replace('_', " "),
                            p.info_blue,
                            egui::Color32::from_rgba_unmultiplied(0x58, 0xA6, 0xFF, 28),
                        );
                    }
                });
            }

            if !mv.best_pv.is_empty() {
                let san_pv = pv_to_san(&mv.fen_before, &mv.best_pv, 5);
                if !san_pv.is_empty() {
                    ui.add_space(6.0);
                    ui.horizontal_wrapped(|ui| {
                        let line_lbl = if props.pro_details {
                            "Best PV:"
                        } else {
                            "Stronger idea:"
                        };
                        ui.label(RichText::new(line_lbl).color(p.text_muted).size(11.0));
                        for (idx, san) in san_pv.iter().enumerate() {
                            let resp = ui.add(
                                egui::Button::new(RichText::new(san).monospace().size(11.0)).small(),
                            );
                            if resp.hovered() {
                                if let Some(uci) = mv.best_pv.get(idx) {
                                    st.hovered_arrow_uci = Some(uci.clone());
                                }
                            }
                            if resp.clicked() {
                                let slice: Vec<String> =
                                    mv.best_pv.iter().take(idx + 1).cloned().collect();
                                actions.explore_line = Some((mv.fen_before.clone(), slice));
                            }
                        }
                    });
                }
            }

            ui.add_space(8.0);
            ui.horizontal(|ui| {
                if props.llm_enabled {
                    let busy = props.narrating_ply == Some(mv.ply);
                    let lbl = if busy { "Explaining..." } else { "Explain Deeper" };
                    if ui.add_enabled(!busy, egui::Button::new(lbl).small()).clicked() {
                        actions.narrate_ply = Some(mv.ply);
                    }
                }
                if ui.small_button("Practice from here").clicked() {
                    let col = if mv.color == "white" {
                        shakmaty::Color::White
                    } else {
                        shakmaty::Color::Black
                    };
                    actions.spar_here = Some((
                        mv.fen_before.clone(),
                        format!(
                            "Move {}{}",
                            mv.move_number,
                            if mv.color == "white" { "." } else { "..." }
                        ),
                        col,
                    ));
                }
                if props.pro_details {
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        ui.label(
                            RichText::new(format!(
                                "d{} | -{:.1}% win",
                                mv.analyzed_depth, mv.win_loss
                            ))
                            .monospace()
                            .color(p.text_muted)
                            .size(10.5),
                        );
                    });
                }
            });
        });

    // Editorial left grade accent stripe
    let r = frame_resp.response.rect;
    let stripe = egui::Rect::from_min_max(
        egui::pos2(r.left() + 1.0, r.top() + 8.0),
        egui::pos2(r.left() + 4.0, r.bottom() - 8.0),
    );
    ui.painter()
        .rect_filled(stripe, egui::CornerRadius::same(2), meta.color);
}

fn render_move_table_reviewed(
    ui: &mut Ui,
    moves: &[MoveReview],
    current_ply: usize,
    last_scrolled_ply: &mut usize,
    actions: &mut ReviewPanelActions,
) {
    let should_scroll = *last_scrolled_ply != current_ply;
    egui::ScrollArea::vertical()
        .id_salt("reviewed_moves_scroll")
        .auto_shrink([false, false])
        .show(ui, |ui| {
            let mut i = 0usize;
            while i < moves.len() {
                let w = &moves[i];
                let b = moves.get(i + 1).filter(|m| m.move_number == w.move_number && m.color == "black");
                ui.horizontal(|ui| {
                    ui.add_sized(
                        [26.0, 22.0],
                        egui::Label::new(
                            RichText::new(format!("{}.", w.move_number))
                                .monospace()
                                .color(TEXT_MUTED)
                                .size(11.0),
                        ),
                    );
                    render_move_cell(ui, w, current_ply == w.ply, should_scroll, actions);
                    if let Some(bm) = b {
                        render_move_cell(ui, bm, current_ply == bm.ply, should_scroll, actions);
                    }
                });
                i += if b.is_some() { 2 } else { 1 };
            }
        });
    if should_scroll {
        *last_scrolled_ply = current_ply;
    }
}

fn render_move_cell(
    ui: &mut Ui,
    mv: &MoveReview,
    active: bool,
    should_scroll: bool,
    actions: &mut ReviewPanelActions,
) {
    let meta = grade_meta(&mv.classification);
    let clk = format_clock(mv.clock_seconds);
    let label = if clk.is_empty() {
        format!("{} {}", meta.glyph, mv.san)
    } else {
        format!("{} {}  {}", meta.glyph, mv.san, clk)
    };
    let text = RichText::new(label)
        .monospace()
        .size(11.5)
        .color(if active {
            TEXT_PRIMARY
        } else if matches!(
            mv.classification.as_str(),
            "blunder" | "missed_win" | "mistake" | "brilliant" | "great"
        ) {
            meta.color
        } else {
            TEXT_PRIMARY
        });
    let btn = egui::Button::new(text)
        .min_size(egui::vec2(126.0, 22.0))
        .fill(if active {
            egui::Color32::from_rgba_unmultiplied(0xE2, 0x21, 0x1C, 70)
        } else {
            egui::Color32::TRANSPARENT
        });
    let resp = ui.add(btn);
    if active && should_scroll {
        resp.scroll_to_me(Some(egui::Align::Center));
    }
    if resp.clicked() {
        actions.select_ply = Some(mv.ply);
    }
}

fn render_move_table_base(
    ui: &mut Ui,
    moves: &[BaseMove],
    current_ply: usize,
    last_scrolled_ply: &mut usize,
    actions: &mut ReviewPanelActions,
) {
    let should_scroll = *last_scrolled_ply != current_ply;
    egui::ScrollArea::vertical()
        .id_salt("base_moves_scroll")
        .auto_shrink([false, false])
        .show(ui, |ui| {
            let mut i = 0usize;
            while i < moves.len() {
                let w = &moves[i];
                let b = moves.get(i + 1).filter(|m| m.move_number == w.move_number && m.color == "black");
                ui.horizontal(|ui| {
                    ui.add_sized(
                        [26.0, 22.0],
                        egui::Label::new(
                            RichText::new(format!("{}.", w.move_number))
                                .monospace()
                                .color(TEXT_MUTED)
                                .size(11.0),
                        ),
                    );
                    for mv in std::iter::once(w).chain(b) {
                        let active = current_ply == mv.ply;
                        let clk = format_clock(mv.clock_seconds);
                        let label = if clk.is_empty() {
                            mv.san.clone()
                        } else {
                            format!("{}  {}", mv.san, clk)
                        };
                        let btn = egui::Button::new(RichText::new(label).monospace().size(11.5))
                            .min_size(egui::vec2(126.0, 22.0))
                            .fill(if active {
                                egui::Color32::from_rgba_unmultiplied(0xE2, 0x21, 0x1C, 70)
                            } else {
                                egui::Color32::TRANSPARENT
                            });
                        let resp = ui.add(btn);
                        if active && should_scroll {
                            resp.scroll_to_me(Some(egui::Align::Center));
                        }
                        if resp.clicked() {
                            actions.select_ply = Some(mv.ply);
                        }
                    }
                });
                i += if b.is_some() { 2 } else { 1 };
            }
        });
    if should_scroll {
        *last_scrolled_ply = current_ply;
    }
}

fn render_summary_tab(
    ui: &mut Ui,
    st: &mut ReviewPanelState,
    props: &ReviewPanelProps<'_>,
    actions: &mut ReviewPanelActions,
) {
    let p = palette(ui.ctx());
    let Some(game) = props.game else {
        studio_card_elevated(p).show(ui, |ui| {
            ui.label(
                RichText::new("Import a game from Chess.com, Lichess, or PGN to see your Match Analysis.")
                    .color(p.text_secondary)
                    .size(12.5),
            );
        });
        return;
    };

    // Review controls strip (always reachable right from Summary)
    ui.horizontal(|ui| {
        ui.label(
            display_text(format!("GAME SUMMARY  -  Match #{}", game.id), 12.5)
                .color(p.text_primary)
                .strong(),
        );
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            if props.is_reviewing {
                if ui.small_button("Stop").clicked() {
                    actions.cancel_review = true;
                }
            } else {
                let lbl = if props.review.is_some() {
                    "Re-review"
                } else {
                    "Review Game"
                };
                if ui
                    .add_enabled(props.engine_available, primary_button(lbl).small())
                    .clicked()
                {
                    actions.run_review = true;
                }
            }
            if props.review.is_some() && !props.is_reviewing {
                let dlbl = if props.is_deep_reviewing {
                    "Deepening..."
                } else {
                    "Deep Review"
                };
                if ui
                    .add_enabled(
                        props.engine_available && !props.is_deep_reviewing,
                        egui::Button::new(dlbl).small(),
                    )
                    .clicked()
                {
                    actions.run_deep_review = true;
                }
            }
        });
    });

    if let Some(prog) = props.review_progress.filter(|_| props.is_reviewing) {
        ui.add_space(4.0);
        let frac = (prog.percent / 100.0).clamp(0.0, 1.0) as f32;
        ui.add(egui::ProgressBar::new(frac).text(format!(
            "{} {}/{} ({:.0}%)",
            prog.label.as_deref().unwrap_or("Reviewing"),
            prog.done,
            prog.total,
            prog.percent
        )));
    }
    if let Some(prog) = props.deep_review_progress.filter(|_| props.is_deep_reviewing) {
        ui.add_space(4.0);
        let frac = (prog.percent / 100.0).clamp(0.0, 1.0) as f32;
        ui.add(egui::ProgressBar::new(frac).text(format!(
            "Smart Deep Review {}/{}",
            prog.done, prog.total
        )));
    }

    let Some(review) = props.review else {
        ui.add_space(10.0);
        studio_card_elevated(p).show(ui, |ui| {
            ui.label(
                display_text(format!("{} vs {}", game.white_player, game.black_player), 16.0)
                    .color(p.text_primary)
                    .strong(),
            );
            ui.add_space(4.0);
            ui.label(
                RichText::new("This match has not been reviewed yet. Click Review Game above to score every move with Stockfish.")
                    .color(p.text_secondary)
                    .size(12.0),
            );
        });
        return;
    };

    ui.add_space(10.0);
    egui::ScrollArea::vertical()
        .id_salt("summary_scroll")
        .auto_shrink([false, false])
        .show(ui, |ui| {
            // 1. White vs Black Matchup Comparison Bar (2 clean borderless columns, zero width inflation)
            ui.columns(2, |cols| {
                render_player_matchup_card(
                    &mut cols[0],
                    p,
                    true,
                    &game.white_player,
                    review.white_accuracy,
                    review.white_acpl,
                    review.summary.estimated_elo.as_ref().map(|e| e.white),
                    props.pro_details,
                );
                render_player_matchup_card(
                    &mut cols[1],
                    p,
                    false,
                    &game.black_player,
                    review.black_accuracy,
                    review.black_acpl,
                    review.summary.estimated_elo.as_ref().map(|e| e.black),
                    props.pro_details,
                );
            });

            ui.add_space(10.0);

            // 2. Editorial One-Line Game Narrative
            let giga_total = review.summary.white.get("brilliant").copied().unwrap_or(0)
                + review.summary.black.get("brilliant").copied().unwrap_or(0);
            let troll_total = review.summary.white.get("blunder").copied().unwrap_or(0)
                + review.summary.black.get("blunder").copied().unwrap_or(0);
            let narrative = if giga_total > 0 && troll_total > 0 {
                format!(
                    "Sharp match featuring {} Giga sequence{} and {} Troll move{} to tighten up.",
                    giga_total,
                    if giga_total == 1 { "" } else { "s" },
                    troll_total,
                    if troll_total == 1 { "" } else { "s" }
                )
            } else if giga_total > 0 {
                format!(
                    "Relentless precision with {} Giga move{} and zero Troll blunders.",
                    giga_total,
                    if giga_total == 1 { "" } else { "s" }
                )
            } else if troll_total > 0 {
                format!(
                    "Solid fight decided by {} Troll move{} - click any grade or key moment below to jump straight to it.",
                    troll_total,
                    if troll_total == 1 { "" } else { "s" }
                )
            } else {
                format!(
                    "Clean, disciplined match ({:.1}% / {:.1}% accuracy) with no major blunders.",
                    review.white_accuracy, review.black_accuracy
                )
            };
            ui.label(RichText::new(narrative).color(p.text_secondary).size(13.0));

            ui.add_space(12.0);

            // 3. Clickable 2x4 Move Classification Pill Grid (readable sizing, zero panel widening)
            const PILL_ROWS: [[&str; 2]; 4] = [
                ["brilliant", "great"],
                ["best", "excellent"],
                ["book", "inaccuracy"],
                ["mistake", "blunder"],
            ];
            let mut clicked_grade: Option<&'static str> = None;
            for row in PILL_ROWS {
                ui.columns(2, |cols| {
                    for (ci, cls) in row.iter().enumerate() {
                        let meta = grade_meta(cls);
                        let wc = review.summary.white.get(*cls).copied().unwrap_or(0);
                        let bc = review.summary.black.get(*cls).copied().unwrap_or(0);
                        let total = wc + bc;
                        let is_selected = st.selected_grade_filter.as_deref() == Some(*cls);
                        if render_grade_stat_pill(
                            &mut cols[ci],
                            p,
                            meta.label,
                            meta.glyph,
                            meta.color,
                            total,
                            wc,
                            bc,
                            is_selected,
                            props.pro_details,
                        ) {
                            clicked_grade = Some(*cls);
                        }
                    }
                });
                ui.add_space(6.0);
            }

            if let Some(cls) = clicked_grade {
                if st.selected_grade_filter.as_deref() == Some(cls) {
                    st.selected_grade_filter = None;
                } else {
                    st.selected_grade_filter = Some(cls.to_string());
                    if let Some(first) = review.moves.iter().find(|m| m.classification == cls) {
                        actions.select_ply = Some(first.ply);
                    }
                }
            }

            // Show all matching moves immediately when a grade pill is selected!
            if let Some(filter_cls) = st.selected_grade_filter.clone() {
                let meta = grade_meta(&filter_cls);
                let matching: Vec<&MoveReview> = review
                    .moves
                    .iter()
                    .filter(|m| m.classification == filter_cls)
                    .collect();
                ui.add_space(6.0);
                studio_card_elevated(p).show(ui, |ui| {
                    ui.horizontal(|ui| {
                        ui.label(
                            display_text(
                                format!(
                                    "{} {} MOVES ({})",
                                    meta.label.to_uppercase(),
                                    meta.glyph,
                                    matching.len()
                                ),
                                12.0,
                            )
                            .color(meta.color)
                            .strong(),
                        );
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            if ui.small_button("Clear").clicked() {
                                st.selected_grade_filter = None;
                            }
                        });
                    });
                    ui.add_space(6.0);
                    if matching.is_empty() {
                        ui.label(
                            RichText::new(format!("No {} moves in this match.", meta.label))
                                .color(p.text_muted)
                                .size(12.5),
                        );
                    } else {
                        for mv in matching {
                            let sep = if mv.color == "white" { "." } else { "..." };
                            let active = props.current_ply == mv.ply;
                            let eval_s = format_eval(mv.eval_after_cp, mv.mate_after);
                            let line_bg = if active {
                                egui::Color32::from_rgba_unmultiplied(
                                    meta.color.r(),
                                    meta.color.g(),
                                    meta.color.b(),
                                    34,
                                )
                            } else {
                                egui::Color32::TRANSPARENT
                            };
                            egui::Frame::new()
                                .fill(line_bg)
                                .corner_radius(egui::CornerRadius::same(6))
                                .inner_margin(egui::Margin::symmetric(8, 5))
                                .show(ui, |ui| {
                                    ui.horizontal(|ui| {
                                        let label = format!("{}{} {}", mv.move_number, sep, mv.san);
                                        let resp = ui.add(
                                            egui::Button::new(
                                                RichText::new(label)
                                                    .monospace()
                                                    .strong()
                                                    .color(if active { meta.color } else { p.text_primary })
                                                    .size(13.0),
                                            )
                                            .frame(false),
                                        );
                                        if resp.hovered() {
                                            ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
                                        }
                                        if resp.clicked() {
                                            actions.select_ply = Some(mv.ply);
                                        }
                                        if !mv.headline.is_empty() {
                                            ui.label(
                                                RichText::new(format!("- {}", mv.headline))
                                                    .color(p.text_secondary)
                                                    .size(12.0),
                                            );
                                        }
                                        ui.with_layout(
                                            egui::Layout::right_to_left(egui::Align::Center),
                                            |ui| {
                                                ui.label(
                                                    RichText::new(eval_s)
                                                        .monospace()
                                                        .color(p.text_muted)
                                                        .size(12.0),
                                                );
                                            },
                                        );
                                    });
                                });
                        }
                    }
                });
            }

            ui.add_space(12.0);

            // 4. EVALUATION TIMELINE
            section_kicker(ui, p, "EVALUATION TIMELINE");
            ui.add_space(6.0);
            if let Some(clicked_ply) = render_eval_timeline(ui, &review.moves, props.current_ply) {
                actions.select_ply = Some(clicked_ply);
            }

            ui.add_space(14.0);

            // 5. KEY MOMENTS
            section_kicker(ui, p, "KEY MOMENTS");
            ui.add_space(6.0);
            if review.summary.key_moments.is_empty() {
                ui.label(
                    RichText::new("No dramatic swings detected in this match.")
                        .color(p.text_muted)
                        .size(12.5),
                );
            } else {
                for km in review.summary.key_moments.iter().take(5) {
                    let meta = grade_meta(&km.classification);
                    let sep = if km.color == "white" { "." } else { "..." };
                    let eval_str = review
                        .moves
                        .get(km.ply.saturating_sub(1))
                        .map(|m| format!(" ({})", format_eval(m.eval_after_cp, m.mate_after)))
                        .unwrap_or_default();
                    let active = props.current_ply == km.ply;
                    let bg = if active { p.bg_elevated } else { egui::Color32::TRANSPARENT };
                    egui::Frame::new()
                        .fill(bg)
                        .corner_radius(egui::CornerRadius::same(7))
                        .inner_margin(egui::Margin::symmetric(8, 6))
                        .show(ui, |ui| {
                            let title = format!(
                                "* {} {} - {}{} {}{}",
                                meta.label, meta.glyph, km.move_number, sep, km.san, eval_str
                            );
                            let resp = ui.add(
                                egui::Button::new(
                                    RichText::new(title).color(meta.color).strong().size(13.0),
                                )
                                .frame(false),
                            );
                            if resp.hovered() {
                                ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
                            }
                            if resp.clicked() {
                                actions.select_ply = Some(km.ply);
                            }
                            if !km.headline.is_empty() {
                                ui.label(
                                    RichText::new(&km.headline)
                                        .color(p.text_secondary)
                                        .size(12.0),
                                );
                            }
                        });
                }
            }

            if props.pro_details {
                if let Some(ref pa) = review.summary.phase_accuracy {
                    ui.add_space(12.0);
                    section_kicker(ui, p, "PHASE ACCURACY");
                    ui.add_space(4.0);
                    egui::Grid::new("phase_acc_grid")
                        .num_columns(3)
                        .spacing([20.0, 5.0])
                        .show(ui, |ui| {
                            ui.label(RichText::new("Phase").color(p.text_muted).size(12.0));
                            ui.label(RichText::new("White").color(p.text_muted).size(12.0));
                            ui.label(RichText::new("Black").color(p.text_muted).size(12.0));
                            ui.end_row();
                            for (name, wv, bv) in [
                                ("Opening", pa.white.opening, pa.black.opening),
                                ("Middlegame", pa.white.middlegame, pa.black.middlegame),
                                ("Endgame", pa.white.endgame, pa.black.endgame),
                            ] {
                                ui.label(RichText::new(name).size(12.5));
                                ui.label(
                                    RichText::new(
                                        wv.map(|v| format!("{:.1}%", v)).unwrap_or_else(|| "-".into()),
                                    )
                                    .monospace()
                                    .size(12.5),
                                );
                                ui.label(
                                    RichText::new(
                                        bv.map(|v| format!("{:.1}%", v)).unwrap_or_else(|| "-".into()),
                                    )
                                    .monospace()
                                    .size(12.5),
                                );
                                ui.end_row();
                            }
                        });
                }
            }

            ui.add_space(12.0);
            ui.horizontal(|ui| {
                if ui.button("Export Annotated PGN").clicked() {
                    let default_name = format!(
                        "{}_vs_{}_reviewed.pgn",
                        game.white_player.replace(' ', "_"),
                        game.black_player.replace(' ', "_")
                    );
                    if let Some(path) = rfd::FileDialog::new()
                        .add_filter("PGN", &["pgn"])
                        .set_file_name(&default_name)
                        .save_file()
                    {
                        let pgn = export_annotated_pgn(game, review);
                        match std::fs::write(&path, pgn) {
                            Ok(()) => st.export_status = Some(format!("Saved to {}", path.display())),
                            Err(e) => st.export_status = Some(format!("Export failed: {}", e)),
                        }
                    }
                }
                if let Some(ref op) = review.opening_name {
                    if !op.is_empty() {
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            let lbl = if props.pro_details {
                                match review.eco.as_deref() {
                                    Some(eco) if !eco.is_empty() => format!("{} - {}", eco, op),
                                    _ => op.clone(),
                                }
                            } else {
                                op.clone()
                            };
                            ui.label(RichText::new(lbl).color(p.text_muted).size(12.0));
                        });
                    }
                }
            });
            if let Some(ref msg) = st.export_status {
                ui.label(RichText::new(msg).color(p.text_secondary).size(12.0));
            }

            if props.pro_details {
                if let Some(ref t) = review.summary.timing {
                    ui.add_space(10.0);
                    studio_card_elevated(p).show(ui, |ui| {
                        section_kicker(ui, p, "REVIEW TELEMETRY");
                        ui.label(
                            RichText::new(format!(
                                "{:.2}s  |  mode: {}  |  avg d{:.1}  |  workers: {}",
                                t.elapsed_ms as f64 / 1000.0,
                                t.mode,
                                t.avg_depth,
                                t.workers
                            ))
                            .monospace()
                            .color(p.text_secondary)
                            .size(11.5),
                        );
                        ui.label(
                            RichText::new(format!(
                                "cache hits: {}  |  forced skips: {}  |  pass-2 MultiPV=2: {}",
                                t.cache_hits, t.forced_skips, t.pass2_positions
                            ))
                            .monospace()
                            .color(p.text_muted)
                            .size(11.0),
                        );
                    });
                }
            }
        });
}

#[allow(clippy::too_many_arguments)]
fn render_player_matchup_card(
    ui: &mut Ui,
    p: crate::ui::theme::Palette,
    is_white: bool,
    name: &str,
    accuracy: f64,
    acpl: f64,
    est_elo: Option<i32>,
    pro_details: bool,
) {
    let bg = p.bg_surface;
    egui::Frame::new()
        .fill(bg)
        .stroke(egui::Stroke::NONE)
        .corner_radius(egui::CornerRadius::same(10))
        .inner_margin(egui::Margin::symmetric(12, 10))
        .show(ui, |ui| {
            ui.horizontal(|ui| {
                let (cr, _) = ui.allocate_exact_size(egui::vec2(28.0, 28.0), egui::Sense::hover());
                let badge_fill = if is_white {
                    egui::Color32::from_rgb(0xEB, 0xEF, 0xF5)
                } else {
                    egui::Color32::from_rgb(0x23, 0x29, 0x34)
                };
                let badge_fg = if is_white {
                    egui::Color32::from_rgb(0x11, 0x15, 0x1C)
                } else {
                    egui::Color32::from_rgb(0xEB, 0xEF, 0xF5)
                };
                ui.painter().circle_filled(cr.center(), 13.0, badge_fill);
                ui.painter().text(
                    cr.center(),
                    egui::Align2::CENTER_CENTER,
                    if is_white { "W" } else { "B" },
                    egui::FontId::monospace(11.0),
                    badge_fg,
                );

                ui.add_space(6.0);
                ui.vertical(|ui| {
                    let side_lbl = if is_white { "White" } else { "Black" };
                    ui.label(RichText::new(side_lbl).color(p.text_muted).size(11.0));
                    ui.label(
                        RichText::new(format!("{}  {:.1}%", name, accuracy))
                            .color(p.text_primary)
                            .strong()
                            .size(13.0),
                    );
                    if pro_details {
                        let sub = match est_elo {
                            Some(e) => format!("ACPL {:.1}  |  ~{}", acpl, e),
                            None => format!("ACPL {:.1}", acpl),
                        };
                        ui.label(RichText::new(sub).monospace().color(p.text_muted).size(10.5));
                    }
                });
            });
        });
}

#[allow(clippy::too_many_arguments)]
fn render_grade_stat_pill(
    ui: &mut Ui,
    p: crate::ui::theme::Palette,
    label: &str,
    glyph: &str,
    color: egui::Color32,
    total: usize,
    wc: usize,
    bc: usize,
    selected: bool,
    pro_details: bool,
) -> bool {
    let w = ui.available_width().max(80.0);
    let h = 36.0;
    let (rect, resp) = ui.allocate_exact_size(egui::vec2(w, h), egui::Sense::click());
    if resp.hovered() && total > 0 {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }

    let bg = if selected {
        egui::Color32::from_rgba_unmultiplied(color.r(), color.g(), color.b(), 54)
    } else if resp.hovered() && total > 0 {
        egui::Color32::from_rgba_unmultiplied(color.r(), color.g(), color.b(), 36)
    } else if total > 0 {
        egui::Color32::from_rgba_unmultiplied(color.r(), color.g(), color.b(), 20)
    } else {
        p.bg_surface
    };

    let painter = ui.painter();
    painter.rect_filled(rect, egui::CornerRadius::same(8), bg);

    // Circular grade glyph on left
    let icon_c = egui::pos2(rect.left() + 18.0, rect.center().y);
    painter.circle_filled(
        icon_c,
        9.0,
        if total > 0 { color } else { p.bg_elevated },
    );
    painter.text(
        icon_c,
        egui::Align2::CENTER_CENTER,
        glyph,
        egui::FontId::monospace(9.0),
        if total > 0 {
            egui::Color32::from_rgb(0x05, 0x06, 0x08)
        } else {
            p.text_muted
        },
    );

    // Grade label
    painter.text(
        egui::pos2(rect.left() + 34.0, rect.center().y),
        egui::Align2::LEFT_CENTER,
        format!("{} {}", label, glyph),
        egui::FontId::proportional(13.0),
        if total > 0 { color } else { p.text_muted },
    );

    // Right-aligned count
    let count_str = if pro_details && total > 0 {
        format!("{}/{}", wc, bc)
    } else {
        total.to_string()
    };
    painter.text(
        egui::pos2(rect.right() - 12.0, rect.center().y),
        egui::Align2::RIGHT_CENTER,
        count_str,
        egui::FontId::monospace(13.5),
        if total > 0 { p.text_primary } else { p.text_muted },
    );

    let tip = if total > 0 {
        format!("Click to show all {} {} moves ({} White / {} Black)", total, label, wc, bc)
    } else {
        format!("No {} moves in this match", label)
    };
    resp.clone().on_hover_text(tip);
    resp.clicked() && total > 0
}

fn render_deep_tab(
    ui: &mut Ui,
    ctx: &Context,
    st: &mut ReviewPanelState,
    props: &ReviewPanelProps<'_>,
    actions: &mut ReviewPanelActions,
) {
    ui.horizontal_wrapped(|ui| {
        let btn_label = if props.deep_running { "Stop" } else { "Start" };
        let btn = if props.deep_running {
            egui::Button::new(btn_label)
        } else {
            primary_button(btn_label)
        };
        if ui.add_enabled(props.engine_available || props.deep_running, btn).clicked() {
            actions.toggle_deep_dive = Some(!props.deep_running);
        }

        let mut follow = props.deep_auto_follow;
        if ui.checkbox(&mut follow, "Auto-follow").changed() {
            actions.set_deep_auto_follow = Some(follow);
        }

        let mut depth = props.deep_target_depth;
        if ui
            .add(egui::DragValue::new(&mut depth).range(10..=50).prefix("d"))
            .changed()
        {
            actions.set_deep_depth = Some(depth);
        }

        let mut mpv = props.deep_multipv;
        if ui
            .add(egui::DragValue::new(&mut mpv).range(1..=5).prefix("PV "))
            .changed()
        {
            actions.set_deep_multipv = Some(mpv);
        }
    });

    if let Some(err) = props.deep_error {
        subtle_card_frame().show(ui, |ui| {
            ui.label(RichText::new(err).color(ACCENT_RED).size(11.5));
        });
    }

    if let Some(snap) = props.deep_snapshot {
        ui.horizontal(|ui| {
            ui.label(
                RichText::new(format!(
                    "{}  |  d{}  |  {} nodes  |  {}/s  |  {:.1}s",
                    snap.engine_name,
                    snap.depth,
                    format_nodes(snap.nodes),
                    format_nodes(snap.nps),
                    snap.time_ms as f64 / 1000.0
                ))
                .monospace()
                .color(TEXT_SECONDARY)
                .size(11.0),
            );
            if snap.cached {
                badge_chip(
                    ui,
                    "CACHED",
                    GREEN,
                    egui::Color32::from_rgba_unmultiplied(0x4A, 0xDE, 0x80, 32),
                );
            }
        });
        ui.add_space(4.0);
        for line in &snap.lines {
            subtle_card_frame().show(ui, |ui| {
                ui.horizontal_wrapped(|ui| {
                    ui.label(
                        RichText::new(format!("#{} {}", line.multipv, format_eval(line.cp, line.mate)))
                            .monospace()
                            .strong()
                            .color(if line.multipv == 1 { GREEN } else { TEXT_PRIMARY }),
                    );
                    let san_list = if line.san_pv.is_empty() {
                        pv_to_san(&snap.fen, &line.pv, 8)
                    } else {
                        line.san_pv.iter().take(8).cloned().collect()
                    };
                    for (idx, san) in san_list.iter().enumerate() {
                        let resp = ui.add(
                            egui::Button::new(RichText::new(san).monospace().size(11.0)).small(),
                        );
                        if resp.hovered() {
                            if let Some(uci) = line.pv.get(idx) {
                                st.hovered_arrow_uci = Some(uci.clone());
                            }
                        }
                        if resp.clicked() {
                            let slice: Vec<String> = line.pv.iter().take(idx + 1).cloned().collect();
                            actions.explore_line = Some((snap.fen.clone(), slice));
                        }
                    }
                });
            });
        }
    } else if !props.deep_running {
        ui.label(
            RichText::new("Press Start (or enable Auto-follow) to stream native MultiPV evaluations.")
                .color(TEXT_MUTED)
                .size(11.5),
        );
    }

    // automatic 7-piece tablebase lookup
    if count_pieces(props.active_fen) <= 7 {
        if st.tb_last_fen != props.active_fen {
            st.tb_last_fen = props.active_fen.to_string();
            st.tb_data = None;
            let fen_owned = props.active_fen.to_string();
            let tx = st.tb_tx.clone();
            let ctx_c = ctx.clone();
            std::thread::spawn(move || {
                let res = query_tablebase(&fen_owned);
                let _ = tx.send((fen_owned, res));
                ctx_c.request_repaint();
            });
        }
        ui.add_space(10.0);
        ui.label(RichText::new("7-PIECE TABLEBASE").color(TEXT_MUTED).size(10.5).strong());
        if let Some(ref tb) = st.tb_data {
            if tb.available {
                subtle_card_frame().show(ui, |ui| {
                    let cat = tb.category.as_deref().unwrap_or("unknown");
                    let mut meta = format!("Verdict: {}", cat);
                    if let Some(dtm) = tb.dtm {
                        meta.push_str(&format!("  |  DTM {}", dtm));
                    }
                    if let Some(dtz) = tb.dtz {
                        meta.push_str(&format!("  |  DTZ {}", dtz));
                    }
                    ui.label(RichText::new(meta).monospace().strong().color(INFO_BLUE));
                    ui.horizontal_wrapped(|ui| {
                        for m in tb.moves.iter().take(6) {
                            let label = format!(
                                "{} ({})",
                                m.san,
                                m.category.as_deref().unwrap_or("?")
                            );
                            if ui.small_button(label).clicked() {
                                actions.play_explorer_uci = Some(m.uci.clone());
                            }
                        }
                    });
                });
            } else if let Some(ref err) = tb.error {
                ui.label(RichText::new(format!("Tablebase unavailable: {}", err)).color(TEXT_MUTED).size(11.0));
            }
        } else {
            ui.label(RichText::new("Querying tablebase...").color(TEXT_MUTED).size(11.0));
        }
    }
}
