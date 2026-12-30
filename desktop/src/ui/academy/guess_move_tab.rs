use std::collections::HashMap;

use egui::{CornerRadius, Stroke, Ui};
use shakmaty::Color;

use crate::academy::guess_move::{curated_master_games, score_candidate_move};
use crate::academy::models::{
    color_from_str, CandidateScore, MasterGameProgress, MasterGameStudy,
};
use crate::academy::session::{
    AcademyBoardSession, FeedbackTone, MoveResolution, SessionFeedback, TrainingMode,
};
use crate::audio::AudioPlayer;
use crate::chess_util::format_eval;
use crate::config::BoardTheme;
use crate::db::store::Store;
use crate::importers::pgn::parse_pgn_game;
use crate::ui::academy::{
    arrow_color_for, arrows_from_specs, feedback_banner, AcademyHotkey, AcademyUiActions,
};
use crate::ui::board::{render_board_stage, BoardArrow, BoardInteraction, BoardProps, PlayerStrip};
use crate::ui::pieces::PieceTextures;
use crate::ui::theme::{
    ACCENT_RED, AMBER, BG_BASE, BG_ELEVATED, BG_SURFACE, BORDER, BORDER_SUBTLE, GREEN, INFO_BLUE,
    TEXT_MUTED, TEXT_PRIMARY, TEXT_SECONDARY,
};

pub struct GuessMoveTabState {
    pub progress: HashMap<String, MasterGameProgress>,
    pub selected_game_idx: usize,
    pub checkpoint_idx: usize,
    pub run_score: u32,
    pub scored_count: usize,
    pub last_score: Option<CandidateScore>,
    pub replay_mode: bool,
    pub session: Option<AcademyBoardSession>,
    pub board: BoardInteraction,
}

impl Default for GuessMoveTabState {
    fn default() -> Self {
        let mut st = Self {
            progress: HashMap::new(),
            selected_game_idx: 0,
            checkpoint_idx: 0,
            run_score: 0,
            scored_count: 0,
            last_score: None,
            replay_mode: false,
            session: None,
            board: BoardInteraction::default(),
        };
        st.load_active_checkpoint();
        st
    }
}

impl GuessMoveTabState {
    pub fn reload(&mut self, store: &Store) {
        self.progress = store.list_master_progress().unwrap_or_default();
        if self.session.is_none() {
            self.load_active_checkpoint();
        }
    }

    fn current_game(&self) -> Option<&'static MasterGameStudy> {
        curated_master_games().get(self.selected_game_idx)
    }

    pub fn select_game(&mut self, idx: usize) {
        if idx >= curated_master_games().len() {
            return;
        }
        self.selected_game_idx = idx;
        self.checkpoint_idx = 0;
        self.run_score = 0;
        self.scored_count = 0;
        self.last_score = None;
        self.replay_mode = false;
        self.load_active_checkpoint();
    }

    fn load_active_checkpoint(&mut self) {
        self.board.clear_annotations();
        self.last_score = None;
        let Some(game) = self.current_game() else {
            self.session = None;
            return;
        };
        let orient = color_from_str(&game.focus_color);
        if self.replay_mode {
            if let Some(parsed) = parse_pgn_game(&game.pgn, "academy", None) {
                let ucis: Vec<String> = parsed.moves.into_iter().map(|m| m.uci).collect();
                let mut sess = AcademyBoardSession::load_walkthrough(
                    crate::config::STARTING_FEN,
                    &game.focus_color,
                    &ucis,
                );
                sess.cursor = game.start_ply.min(sess.history.len());
                if sess.cursor > 0 {
                    sess.current_fen = sess.history[sess.cursor - 1].fen_after.clone();
                }
                self.session = Some(sess);
                return;
            }
        }
        if let Some(cp) = game.checkpoints.get(self.checkpoint_idx) {
            let sess = AcademyBoardSession::load_exercise(
                TrainingMode::GuessMove,
                &cp.fen,
                orient,
                &[cp.master_uci.clone()],
                &[cp.master_uci.clone()],
                Some(&cp.prompt),
            );
            self.session = Some(sess);
        }
    }

    pub fn apply_score(&mut self, store: &Store, game_id: &str, score: CandidateScore) {
        let Some(game) = self.current_game() else { return };
        if game.id != game_id {
            return;
        }
        self.run_score = self.run_score.saturating_add(score.points);
        self.scored_count += 1;
        if let Some(ref mut sess) = self.session {
            sess.awaiting_engine = false;
            sess.solved = true;
            if let Some(cp) = game.checkpoints.get(self.checkpoint_idx) {
                sess.set_annotations(&cp.plan_arrows, &[]);
            }
            let tone = if score.points >= 85 {
                FeedbackTone::Good
            } else if score.points >= 55 {
                FeedbackTone::Warn
            } else {
                FeedbackTone::Bad
            };
            sess.feedback = Some(SessionFeedback {
                tone,
                text: score.feedback.clone(),
            });
        }
        self.last_score = Some(score);

        let max_score = (game.checkpoints.len() as u32) * 100;
        let completed = self.checkpoint_idx + 1 >= game.checkpoints.len();
        let rec = MasterGameProgress {
            game_id: game.id.clone(),
            best_score: self.run_score,
            max_score,
            checkpoints_done: self.scored_count.min(game.checkpoints.len()),
            completed,
            updated_at: String::new(),
        };
        let _ = store.upsert_master_progress(&rec);
        self.progress = store.list_master_progress().unwrap_or_default();
    }

    pub fn handle_hotkey(&mut self, key: AcademyHotkey) {
        let Some(ref mut s) = self.session else { return };
        match key {
            AcademyHotkey::Flip => s.orientation = !s.orientation,
            AcademyHotkey::Left => s.step_prev(),
            AcademyHotkey::Right => s.step_next(),
            AcademyHotkey::Home => s.step_first(),
            AcademyHotkey::End => s.step_last(),
            _ => {}
        }
    }
}

pub fn render_guess_move_tab(
    ui: &mut Ui,
    store: &Store,
    pieces: &PieceTextures,
    audio: &AudioPlayer,
    board_theme: BoardTheme,
    engine_available: bool,
    st: &mut GuessMoveTabState,
) -> (bool, AcademyUiActions) {
    let mut dirty = false;
    let mut actions = AcademyUiActions::default();
    let games = curated_master_games();

    egui::Panel::left("academy_guess_sidebar")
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
                egui::RichText::new("MASTER GAME STUDIES")
                    .color(TEXT_MUTED)
                    .size(10.5)
                    .strong(),
            );
            ui.add_space(6.0);
            let mut pick_idx = None;
            egui::ScrollArea::vertical()
                .id_salt("guess_game_list")
                .show(ui, |ui| {
                    for (idx, g) in games.iter().enumerate() {
                        let active = st.selected_game_idx == idx;
                        let prog = st.progress.get(&g.id);
                        let done = prog.map(|p| p.completed).unwrap_or(false);
                        let max_s = (g.checkpoints.len() as u32) * 100;
                        let best = prog.map(|p| p.best_score).unwrap_or(0);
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
                                let mark = if done { "[x] " } else { "" };
                                if ui
                                    .add(
                                        egui::Button::new(
                                            egui::RichText::new(format!("{}{}", mark, g.title))
                                                .color(if done { GREEN } else { TEXT_PRIMARY })
                                                .size(12.0)
                                                .strong(),
                                        )
                                        .frame(false),
                                    )
                                    .clicked()
                                {
                                    pick_idx = Some(idx);
                                }
                                ui.label(
                                    egui::RichText::new(format!("{}  |  {}", g.theme, g.difficulty))
                                        .color(TEXT_SECONDARY)
                                        .size(10.5),
                                );
                                ui.label(
                                    egui::RichText::new(format!(
                                        "Side: {}  |  Best: {}/{}",
                                        g.focus_color, best, max_s
                                    ))
                                    .color(TEXT_MUTED)
                                    .monospace()
                                    .size(10.5),
                                );
                            });
                        ui.add_space(5.0);
                    }
                });
            if let Some(idx) = pick_idx {
                st.select_game(idx);
            }
        });

    let Some(game) = games.get(st.selected_game_idx) else {
        return (false, actions);
    };

    egui::Panel::right("academy_guess_panel")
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
                .id_salt("guess_detail_scroll")
                .show(ui, |ui| {
                    ui.label(
                        egui::RichText::new(format!("{}  |  {}", game.theme, game.difficulty))
                            .color(INFO_BLUE)
                            .size(11.0)
                            .strong(),
                    );
                    ui.label(
                        egui::RichText::new(&game.title)
                            .color(TEXT_PRIMARY)
                            .size(16.0)
                            .strong(),
                    );
                    ui.label(
                        egui::RichText::new(&game.summary)
                            .color(TEXT_SECONDARY)
                            .size(12.0),
                    );
                    ui.add_space(6.0);

                    let max_s = (game.checkpoints.len() as u32) * 100;
                    egui::Frame::new()
                        .fill(BG_ELEVATED)
                        .corner_radius(CornerRadius::same(6))
                        .inner_margin(egui::Margin::symmetric(10, 6))
                        .show(ui, |ui| {
                            ui.horizontal(|ui| {
                                ui.label(
                                    egui::RichText::new(format!(
                                        "Checkpoint {}/{}",
                                        (st.checkpoint_idx + 1).min(game.checkpoints.len()),
                                        game.checkpoints.len()
                                    ))
                                    .color(TEXT_PRIMARY)
                                    .monospace(),
                                );
                                ui.with_layout(
                                    egui::Layout::right_to_left(egui::Align::Center),
                                    |ui| {
                                        ui.label(
                                            egui::RichText::new(format!(
                                                "Score: {}/{}",
                                                st.run_score, max_s
                                            ))
                                            .color(GREEN)
                                            .strong()
                                            .monospace(),
                                        );
                                    },
                                );
                            });
                        });
                    ui.add_space(8.0);

                    if st.replay_mode {
                        ui.label(
                            egui::RichText::new("Replaying full study game. Use < / > or arrow keys.")
                                .color(INFO_BLUE)
                                .size(12.0),
                        );
                        ui.add_space(6.0);
                        if ui.button("Back to Checkpoints").clicked() {
                            st.replay_mode = false;
                            st.load_active_checkpoint();
                        }
                        if let Some(ref mut sess) = st.session {
                            ui.add_space(6.0);
                            ui.horizontal_wrapped(|ui| {
                                for (i, ply) in sess.history.iter().enumerate() {
                                    let active = sess.cursor == i + 1;
                                    if ui.selectable_label(active, &ply.san).clicked() {
                                        sess.cursor = i + 1;
                                        sess.current_fen = ply.fen_after.clone();
                                    }
                                }
                            });
                        }
                        return;
                    }

                    if let Some(cp) = game.checkpoints.get(st.checkpoint_idx) {
                        ui.label(
                            egui::RichText::new(format!("Theme: {}", cp.theme_tag))
                                .color(TEXT_MUTED)
                                .size(11.0),
                        );
                        if let Some(ref sess) = st.session {
                            if let Some(ref fb) = sess.feedback {
                                feedback_banner(ui, fb);
                                ui.add_space(8.0);
                            }
                        }
                    }

                    if let Some(ref sc) = st.last_score {
                        egui::Frame::new()
                            .fill(BG_ELEVATED)
                            .stroke(Stroke::new(1.0, BORDER))
                            .corner_radius(CornerRadius::same(6))
                            .inner_margin(egui::Margin::same(10))
                            .show(ui, |ui| {
                                let pts_col = if sc.points >= 85 {
                                    GREEN
                                } else if sc.points >= 55 {
                                    AMBER
                                } else {
                                    ACCENT_RED
                                };
                                ui.label(
                                    egui::RichText::new(format!("{} pts", sc.points))
                                        .color(pts_col)
                                        .size(16.0)
                                        .strong(),
                                );
                                ui.label(format!("Your move: {}", sc.played_san));
                                ui.label(format!("Study move: {}", sc.master_san));
                                if let Some(ref top) = sc.engine_best_san {
                                    ui.label(format!("Engine top: {}", top));
                                }
                                if sc.used_engine {
                                    let ev_txt = format_eval(sc.eval_after_cp, sc.eval_after_mate);
                                    ui.label(format!(
                                        "Eval after: {}  |  Win loss: {:.1}%",
                                        ev_txt, sc.win_loss_pct
                                    ));
                                }
                            });
                        ui.add_space(8.0);
                    }

                    ui.horizontal_wrapped(|ui| {
                        if st.last_score.is_some() {
                            if st.checkpoint_idx + 1 < game.checkpoints.len() {
                                if ui.button("Continue").clicked() {
                                    st.checkpoint_idx += 1;
                                    st.load_active_checkpoint();
                                }
                            } else if ui.button("Restart Study").clicked() {
                                st.checkpoint_idx = 0;
                                st.run_score = 0;
                                st.scored_count = 0;
                                st.load_active_checkpoint();
                            }
                        } else if let Some(cp) = game.checkpoints.get(st.checkpoint_idx) {
                            if ui.button("Show Study Move").clicked() {
                                let sc = score_candidate_move(
                                    cp,
                                    &cp.master_uci,
                                    &cp.master_san,
                                    None,
                                    None,
                                    None,
                                    None,
                                    None,
                                );
                                // revealing study move awards 0 points
                                let mut revealed = sc;
                                revealed.points = 0;
                                revealed.feedback =
                                    format!("Study move: {}. {}", cp.master_san, cp.reveal_note);
                                st.apply_score(store, &game.id, revealed);
                                dirty = true;
                            }
                        }
                        if ui.button("Replay Full Game").clicked() {
                            st.replay_mode = true;
                            st.load_active_checkpoint();
                        }
                        if let Some(ref sess) = st.session {
                            if ui.button("Open in Deep Dive").clicked() {
                                actions.open_deep_dive_fen = Some(sess.current_fen.clone());
                            }
                        }
                    });
                });
        });

    egui::CentralPanel::default()
        .frame(egui::Frame::new().fill(BG_BASE).inner_margin(egui::Margin::same(14)))
        .show(ui, |ui| {
            let Some(ref mut sess) = st.session else {
                return;
            };
            let arrows: Vec<BoardArrow> = if st.last_score.is_some() {
                game.checkpoints
                    .get(st.checkpoint_idx)
                    .map(|cp| arrows_from_specs(&cp.plan_arrows))
                    .unwrap_or_default()
            } else {
                sess.arrows
                    .iter()
                    .map(|a| BoardArrow {
                        from: a.from,
                        to: a.to,
                        color: arrow_color_for(&a.style),
                    })
                    .collect()
            };
            let props = BoardProps {
                id_salt: "academy_guess_board",
                fen: &sess.current_fen,
                orientation: sess.orientation,
                theme: board_theme,
                last_move: sess.last_move(),
                highlights: &[],
                arrows: &arrows,
                eval_cp: st.last_score.as_ref().and_then(|s| s.eval_after_cp),
                eval_mate: st.last_score.as_ref().and_then(|s| s.eval_after_mate),
                show_eval_bar: st.last_score.as_ref().map(|s| s.used_engine).unwrap_or(false),
                grade_badge: None,
                white_player: PlayerStrip {
                    name: &game.white_label,
                    elo: None,
                    clock: None,
                    accuracy: None,
                    color: Color::White,
                },
                black_player: PlayerStrip {
                    name: &game.black_label,
                    elo: None,
                    clock: None,
                    accuracy: None,
                    color: Color::Black,
                },
                can_move: !st.replay_mode && sess.can_move_pieces(),
                is_exploring: false,
                can_prev: sess.can_prev(),
                can_next: sess.can_next(),
                show_autoplay: false,
                is_playing: false,
                autoplay_speed_label: None,
                max_board_size: 1200.0,
            };
            let act = render_board_stage(ui, pieces, &props, &mut st.board);
            if act.first {
                sess.step_first();
            } else if act.prev {
                sess.step_prev();
            } else if act.next {
                sess.step_next();
            } else if act.last {
                sess.step_last();
            }
            if act.flip {
                sess.orientation = !sess.orientation;
            }
            if let Some(pm) = act.user_move {
                if let MoveResolution::CandidateSubmitted {
                    uci,
                    san,
                    fen_before,
                    fen_after,
                } = sess.submit_move(pm.from, pm.to, pm.promotion)
                {
                    audio.play_san(Some(&san));
                    if let Some(cp) = game.checkpoints.get(st.checkpoint_idx) {
                        if engine_available {
                            actions.evaluate_guess_candidate = Some((
                                game.id.clone(),
                                cp.ply,
                                uci,
                                san,
                                fen_before,
                                fen_after,
                            ));
                        } else {
                            let sc = score_candidate_move(
                                cp, &uci, &san, None, None, None, None, None,
                            );
                            st.apply_score(store, &game.id, sc);
                            dirty = true;
                        }
                    }
                }
            }
        });

    (dirty, actions)
}
