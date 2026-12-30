use std::collections::HashMap;

use egui::{CornerRadius, Stroke, Ui};
use shakmaty::Color;

use crate::academy::endgame_lab::{drill_color, endgame_drills};
use crate::academy::models::{EndgameCategory, EndgameDrill, EndgameGoal, EndgameProgress};
use crate::academy::session::{
    AcademyBoardSession, EndgameOutcome, FeedbackTone, MoveResolution, SessionFeedback,
};
use crate::audio::{AudioPlayer, SoundKind};
use crate::chess_util::split_uci;
use crate::config::BoardTheme;
use crate::db::store::Store;
use crate::models::SparringMoveResult;
use crate::ui::academy::{arrow_color_for, feedback_banner, AcademyHotkey, AcademyUiActions};
use crate::ui::board::{
    render_board_stage, BoardArrow, BoardInteraction, BoardProps, PlayerStrip,
};
use crate::ui::pieces::PieceTextures;
use crate::ui::theme::{
    ACCENT_RED, BG_BASE, BG_ELEVATED, BG_SURFACE, BORDER, BORDER_SUBTLE, GREEN, INFO_BLUE,
    TEXT_MUTED, TEXT_PRIMARY, TEXT_SECONDARY,
};

pub struct EndgameTabState {
    pub progress: HashMap<String, EndgameProgress>,
    pub category_filter: Option<EndgameCategory>,
    pub selected_drill_idx: usize,
    pub full_strength: bool,
    pub engine_elo: u32,
    pub show_eval_bar: bool,
    pub eval_cp: Option<i32>,
    pub eval_mate: Option<i32>,
    pub session: Option<AcademyBoardSession>,
    pub board: BoardInteraction,
}

impl Default for EndgameTabState {
    fn default() -> Self {
        let mut st = Self {
            progress: HashMap::new(),
            category_filter: None,
            selected_drill_idx: 0,
            full_strength: true,
            engine_elo: 2000,
            show_eval_bar: false,
            eval_cp: None,
            eval_mate: None,
            session: None,
            board: BoardInteraction::default(),
        };
        st.load_active_drill();
        st
    }
}

impl EndgameTabState {
    pub fn reload(&mut self, store: &Store) {
        self.progress = store.list_endgame_progress().unwrap_or_default();
        if self.session.is_none() {
            self.load_active_drill();
        }
    }

    fn current_drill(&self) -> Option<&'static EndgameDrill> {
        endgame_drills().get(self.selected_drill_idx)
    }

    pub fn select_drill(&mut self, idx: usize) {
        if idx >= endgame_drills().len() {
            return;
        }
        self.selected_drill_idx = idx;
        self.load_active_drill();
    }

    fn load_active_drill(&mut self) {
        self.board.clear_annotations();
        self.eval_cp = None;
        self.eval_mate = None;
        let Some(drill) = self.current_drill() else {
            self.session = None;
            return;
        };
        let sess = AcademyBoardSession::load_endgame(
            &drill.fen,
            drill_color(drill),
            drill.goal.clone(),
            &drill.key_idea,
        );
        self.session = Some(sess);
    }

    fn record_outcome(&mut self, store: &Store, drill_id: &str, outcome: &EndgameOutcome) {
        let solved = matches!(outcome, EndgameOutcome::Win | EndgameOutcome::DrawHeld);
        let label = match outcome {
            EndgameOutcome::Win => "win",
            EndgameOutcome::DrawHeld => "draw_held",
            EndgameOutcome::DrawUnachieved => "draw_missed",
            EndgameOutcome::Loss => "loss",
        };
        let moves = self
            .session
            .as_ref()
            .map(|s| ((s.history.len() + 1) / 2) as i32)
            .unwrap_or(0);
        if let Ok(rec) = store.record_endgame_result(drill_id, solved, moves, label) {
            self.progress.insert(drill_id.to_string(), rec);
        }
    }

    pub fn apply_engine_reply(
        &mut self,
        store: &Store,
        audio: &AudioPlayer,
        drill_id: &str,
        res: Result<SparringMoveResult, String>,
    ) {
        let Some(drill) = self.current_drill() else { return };
        if drill.id != drill_id {
            return;
        }
        let outcome = match res {
            Ok(reply) => {
                self.eval_cp = reply.eval_cp;
                self.eval_mate = reply.eval_mate;
                let Some(ref mut sess) = self.session else { return };
                let oc = if let Some(uci) = reply.uci.as_deref() {
                    audio.play_san(reply.san.as_deref());
                    sess.apply_engine_reply(uci)
                } else {
                    sess.apply_terminal_engine_check()
                };
                oc
            }
            Err(err) => {
                if let Some(ref mut sess) = self.session {
                    sess.awaiting_engine = false;
                    sess.feedback = Some(SessionFeedback {
                        tone: FeedbackTone::Bad,
                        text: format!("Engine error: {}", err),
                    });
                }
                None
            }
        };
        if let Some(ref oc) = outcome {
            audio.play(if matches!(oc, EndgameOutcome::Win | EndgameOutcome::DrawHeld) {
                SoundKind::Correct
            } else {
                SoundKind::Wrong
            });
            self.record_outcome(store, &drill.id, oc);
        }
    }

    pub fn apply_hint(&mut self, drill_id: &str, res: Result<(String, String), String>) {
        let Some(drill) = self.current_drill() else { return };
        if drill.id != drill_id {
            return;
        }
        let Some(ref mut sess) = self.session else { return };
        match res {
            Ok((uci, _san)) => {
                if let Some((f, _t)) = split_uci(&uci) {
                    sess.highlights.retain(|h| h.style != "hint");
                    sess.highlights.push(crate::academy::session::SessionHighlight {
                        square: f,
                        style: "hint".to_string(),
                    });
                    sess.feedback = Some(SessionFeedback {
                        tone: FeedbackTone::Neutral,
                        text: "Hint: look at the highlighted piece.".to_string(),
                    });
                }
            }
            Err(err) => {
                sess.feedback = Some(SessionFeedback {
                    tone: FeedbackTone::Bad,
                    text: format!("Hint failed: {}", err),
                });
            }
        }
    }

    pub fn handle_hotkey(&mut self, key: AcademyHotkey) {
        if let AcademyHotkey::Flip = key {
            if let Some(ref mut s) = self.session {
                s.orientation = !s.orientation;
            }
        }
    }
}

pub fn render_endgame_tab(
    ui: &mut Ui,
    store: &Store,
    pieces: &PieceTextures,
    audio: &AudioPlayer,
    board_theme: BoardTheme,
    engine_available: bool,
    st: &mut EndgameTabState,
) -> (bool, AcademyUiActions) {
    let mut dirty = false;
    let mut actions = AcademyUiActions::default();
    let drills = endgame_drills();

    egui::Panel::left("academy_endgame_sidebar")
        .resizable(true)
        .default_size(275.0)
        .min_size(210.0)
        .max_size(360.0)
        .frame(
            egui::Frame::new()
                .fill(BG_SURFACE)
                .stroke(Stroke::new(1.0, BORDER_SUBTLE))
                .inner_margin(egui::Margin::same(10)),
        )
        .show(ui, |ui| {
            ui.label(
                egui::RichText::new("ENDGAME LAB")
                    .color(TEXT_MUTED)
                    .size(10.5)
                    .strong(),
            );
            ui.add_space(4.0);
            ui.horizontal_wrapped(|ui| {
                if ui.selectable_label(st.category_filter.is_none(), "All").clicked() {
                    st.category_filter = None;
                }
                for cat in EndgameCategory::ALL {
                    if ui
                        .selectable_label(st.category_filter == Some(cat), cat.label())
                        .clicked()
                    {
                        st.category_filter = Some(cat);
                    }
                }
            });
            ui.separator();

            let mut pick_idx = None;
            egui::ScrollArea::vertical()
                .id_salt("endgame_drill_list")
                .show(ui, |ui| {
                    for (idx, d) in drills.iter().enumerate() {
                        if let Some(cat) = st.category_filter {
                            if d.category != cat {
                                continue;
                            }
                        }
                        let active = st.selected_drill_idx == idx;
                        let prog = st.progress.get(&d.id);
                        let solved = prog.map(|p| p.solved).unwrap_or(0);
                        let goal_lbl = match d.goal {
                            EndgameGoal::Win => "Win".to_string(),
                            EndgameGoal::HoldDraw { target_plies } => {
                                format!("Hold {} plies", target_plies)
                            }
                        };
                        egui::Frame::new()
                            .fill(if active {
                                BG_ELEVATED
                            } else {
                                egui::Color32::TRANSPARENT
                            })
                            .stroke(Stroke::new(
                                1.0,
                                if active { ACCENT_RED } else { BORDER_SUBTLE },
                            ))
                            .corner_radius(CornerRadius::same(6))
                            .inner_margin(egui::Margin::symmetric(8, 6))
                            .show(ui, |ui| {
                                let mark = if solved > 0 { "[x] " } else { "" };
                                if ui
                                    .add(
                                        egui::Button::new(
                                            egui::RichText::new(format!("{}{}", mark, d.title))
                                                .color(if solved > 0 { GREEN } else { TEXT_PRIMARY })
                                                .size(11.5)
                                                .strong(),
                                        )
                                        .frame(false),
                                    )
                                    .clicked()
                                {
                                    pick_idx = Some(idx);
                                }
                                ui.label(
                                    egui::RichText::new(format!(
                                        "{}  |  {}  |  {}",
                                        d.category.label(),
                                        goal_lbl,
                                        d.difficulty
                                    ))
                                    .color(TEXT_MUTED)
                                    .size(10.5),
                                );
                            });
                        ui.add_space(4.0);
                    }
                });
            if let Some(idx) = pick_idx {
                st.select_drill(idx);
            }
        });

    let Some(drill) = drills.get(st.selected_drill_idx) else {
        return (false, actions);
    };

    egui::Panel::right("academy_endgame_panel")
        .resizable(true)
        .default_size(400.0)
        .min_size(310.0)
        .max_size(560.0)
        .frame(
            egui::Frame::new()
                .fill(BG_SURFACE)
                .stroke(Stroke::new(1.0, BORDER))
                .inner_margin(egui::Margin::same(12)),
        )
        .show(ui, |ui| {
            egui::ScrollArea::vertical()
                .id_salt("endgame_detail_scroll")
                .show(ui, |ui| {
                    ui.label(
                        egui::RichText::new(drill.category.label())
                            .color(INFO_BLUE)
                            .size(11.0)
                            .strong(),
                    );
                    ui.label(
                        egui::RichText::new(&drill.title)
                            .color(TEXT_PRIMARY)
                            .size(16.0)
                            .strong(),
                    );
                    let goal_txt = match drill.goal {
                        EndgameGoal::Win => "Objective: Win against the engine".to_string(),
                        EndgameGoal::HoldDraw { target_plies } => {
                            format!("Objective: Hold the draw for {} plies", target_plies)
                        }
                    };
                    ui.label(egui::RichText::new(goal_txt).color(TEXT_SECONDARY).size(12.0));
                    ui.add_space(8.0);

                    egui::Frame::new()
                        .fill(BG_ELEVATED)
                        .corner_radius(CornerRadius::same(6))
                        .inner_margin(egui::Margin::same(10))
                        .show(ui, |ui| {
                            ui.label(
                                egui::RichText::new(&drill.key_idea)
                                    .color(TEXT_PRIMARY)
                                    .size(12.0),
                            );
                        });
                    ui.add_space(8.0);

                    ui.checkbox(&mut st.full_strength, "Full-strength engine defense");
                    if !st.full_strength {
                        st.engine_elo = st.engine_elo.clamp(200, 3190);
                        ui.horizontal(|ui| {
                            ui.label(
                                egui::RichText::new("Elo Strength")
                                    .color(TEXT_PRIMARY)
                                    .strong()
                                    .size(12.0),
                            );
                            let badge = if st.engine_elo <= 200 {
                                format!("Chud ({})", st.engine_elo)
                            } else if st.engine_elo >= 3190 {
                                format!("Chad ({})", st.engine_elo)
                            } else {
                                format!("{} Elo", st.engine_elo)
                            };
                            ui.label(
                                egui::RichText::new(badge)
                                    .monospace()
                                    .color(INFO_BLUE)
                                    .size(11.5),
                            );
                        });
                        ui.horizontal(|ui| {
                            if ui.small_button("Chud (200)").clicked() {
                                st.engine_elo = 200;
                            }
                            ui.add(egui::Slider::new(&mut st.engine_elo, 200..=3190));
                            if ui.small_button("Chad (3190)").clicked() {
                                st.engine_elo = 3190;
                            }
                        });
                    }
                    ui.checkbox(&mut st.show_eval_bar, "Show eval bar");
                    ui.add_space(6.0);

                    if let Some(ref mut sess) = st.session {
                        if let Some(ref fb) = sess.feedback {
                            feedback_banner(ui, fb);
                            ui.add_space(8.0);
                        }

                        ui.horizontal_wrapped(|ui| {
                            if ui
                                .add_enabled(
                                    !sess.awaiting_engine && sess.endgame_outcome.is_none(),
                                    egui::Button::new("Engine Hint"),
                                )
                                .clicked()
                            {
                                if engine_available {
                                    actions.request_academy_hint = Some((
                                        format!("endgame:{}", drill.id),
                                        sess.current_fen.clone(),
                                    ));
                                } else if let Some(ref h) = drill.hint_uci {
                                    if let Some((f, _t)) = split_uci(h) {
                                        sess.highlights.retain(|hl| hl.style != "hint");
                                        sess.highlights.push(crate::academy::session::SessionHighlight {
                                            square: f,
                                            style: "hint".to_string(),
                                        });
                                        sess.feedback = Some(SessionFeedback {
                                            tone: FeedbackTone::Neutral,
                                            text: "Hint: look at the highlighted piece.".to_string(),
                                        });
                                    }
                                }
                            }
                            if ui.button("Undo").clicked() {
                                sess.undo_endgame_turn();
                            }
                            if ui.button("Reset").clicked() {
                                sess.reset();
                                st.eval_cp = None;
                                st.eval_mate = None;
                            }
                            if ui.button("Open in Deep Dive").clicked() {
                                actions.open_deep_dive_fen = Some(sess.current_fen.clone());
                            }
                        });

                        ui.add_space(8.0);
                        ui.label(
                            egui::RichText::new(format!("Moves played: {}", sess.history.len()))
                                .color(TEXT_MUTED)
                                .monospace()
                                .size(11.0),
                        );
                        ui.horizontal_wrapped(|ui| {
                            for (i, ply) in sess.history.iter().enumerate() {
                                let label = if i % 2 == 0 {
                                    format!("{}. {}", i / 2 + 1, ply.san)
                                } else {
                                    ply.san.clone()
                                };
                                ui.label(egui::RichText::new(label).monospace().size(11.5));
                            }
                        });
                    }

                    if let Some(prog) = st.progress.get(&drill.id) {
                        ui.add_space(10.0);
                        ui.separator();
                        let best_txt = prog
                            .best_moves
                            .map(|m| format!("{} moves", m))
                            .unwrap_or_else(|| "-".to_string());
                        ui.label(
                            egui::RichText::new(format!(
                                "Stats: {} solved / {} attempts  |  Best: {}",
                                prog.solved, prog.attempts, best_txt
                            ))
                            .color(TEXT_MUTED)
                            .monospace()
                            .size(11.0),
                        );
                    }
                });
        });

    egui::CentralPanel::default()
        .frame(egui::Frame::new().fill(BG_BASE).inner_margin(egui::Margin::same(14)))
        .show(ui, |ui| {
            let Some(ref mut sess) = st.session else {
                return;
            };
            let arrows: Vec<BoardArrow> = sess
                .arrows
                .iter()
                .map(|a| BoardArrow {
                    from: a.from,
                    to: a.to,
                    color: arrow_color_for(&a.style),
                })
                .collect();
            let highlights: Vec<(shakmaty::Square, egui::Color32)> = sess
                .highlights
                .iter()
                .map(|h| (h.square, crate::ui::board::square_highlight_color(&h.style)))
                .collect();
            let props = BoardProps {
                id_salt: "academy_endgame_board",
                fen: &sess.current_fen,
                orientation: sess.orientation,
                theme: board_theme,
                last_move: sess.last_move(),
                highlights: &highlights,
                arrows: &arrows,
                eval_cp: st.eval_cp,
                eval_mate: st.eval_mate,
                show_eval_bar: st.show_eval_bar,
                grade_badge: None,
                white_player: PlayerStrip {
                    name: if drill.player_color == "white" {
                        "You"
                    } else {
                        "Stockfish"
                    },
                    elo: None,
                    clock: None,
                    accuracy: None,
                    color: Color::White,
                },
                black_player: PlayerStrip {
                    name: if drill.player_color == "black" {
                        "You"
                    } else {
                        "Stockfish"
                    },
                    elo: None,
                    clock: None,
                    accuracy: None,
                    color: Color::Black,
                },
                can_move: engine_available && sess.can_move_pieces(),
                is_exploring: false,
                can_prev: false,
                can_next: false,
                show_autoplay: false,
                is_playing: false,
                autoplay_speed_label: None,
                max_board_size: 1200.0,
            };
            let act = render_board_stage(ui, pieces, &props, &mut st.board);
            if act.flip {
                sess.orientation = !sess.orientation;
            }
            if let Some(pm) = act.user_move {
                if let MoveResolution::EndgameMoved {
                    san,
                    fen_after,
                    outcome,
                    ..
                } = sess.submit_move(pm.from, pm.to, pm.promotion)
                {
                    audio.play_san(Some(&san));
                    if let Some(oc) = outcome {
                        audio.play(if matches!(oc, EndgameOutcome::Win | EndgameOutcome::DrawHeld) {
                            SoundKind::Correct
                        } else {
                            SoundKind::Wrong
                        });
                        st.record_outcome(store, &drill.id, &oc);
                        dirty = true;
                    } else if engine_available {
                        actions.request_endgame_engine_move = Some((
                            drill.id.clone(),
                            fen_after,
                            st.engine_elo,
                            st.full_strength,
                        ));
                    }
                }
            }
        });

    (dirty, actions)
}
