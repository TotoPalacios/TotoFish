use std::sync::Arc;
use std::time::Instant;

use egui::{RichText, Ui};
use shakmaty::{CastlingMode, Color, Position, Square};

use crate::analysis::drills::{compute_sm2, extract_drills_from_review, summarize_woodpecker_groups};
use crate::audio::{AudioPlayer, SoundKind};
use crate::chess_util::{
    find_legal_move, format_eval, move_to_san, parse_fen, pos_to_fen, split_uci, turn_color_str,
    uci_to_move,
};
use crate::config::{BoardTheme, EngineSettings, STARTING_FEN};
use crate::db::store::Store;
use crate::models::{BlownWin, DrillItem, SparringMoveResult, WoodpeckerCycle, WoodpeckerGroup};
use crate::ui::board::{
    green_arrow_color, render_board_stage, square_highlight_color, BoardArrow, BoardInteraction,
    BoardProps, PlayerStrip,
};
use crate::ui::charts::render_woodpecker_chart;
use crate::ui::pieces::PieceTextures;
use crate::ui::theme::{
    badge_chip, format_duration_ms, grade_meta, palette, primary_button, studio_card_elevated,
    studio_empty_state, studio_underline_tabs,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DrillsSubTab {
    Srs,
    Woodpecker,
    Sparring,
}

#[derive(Debug, Clone)]
pub struct SparringSeed {
    pub fen: String,
    pub label: String,
    pub color: Color,
}

#[derive(Debug, Clone)]
struct SparHistMove {
    fen: String,
    san: String,
    uci: String,
}

pub struct DrillsViewState {
    pub sub_tab: DrillsSubTab,
    pub loaded: bool,

    // SRS state
    pub drills: Vec<DrillItem>,
    pub tags: Vec<String>,
    pub due_only: bool,
    pub tag_filter: String,
    pub srs_index: usize,
    pub auto_advance: bool,
    pending_advance_at: Option<Instant>,
    active_drill_id: Option<i64>,
    drill_fen: String,
    drill_last_move: Option<(Square, Square)>,
    drill_pv_step: usize,
    drill_solved: bool,
    drill_failed_once: bool,
    drill_attempt_recorded: bool,
    show_hint: bool,
    show_solution: bool,
    drill_banner: Option<(i8, String)>, // -1 bad, 0 neutral, 1 ok
    drill_start: Instant,
    drill_board: BoardInteraction,

    // Woodpecker state
    pub cycles: Vec<WoodpeckerCycle>,
    pub groups: Vec<WoodpeckerGroup>,
    pub active_cycle: Option<WoodpeckerCycle>,
    pub cycle_drills: Vec<DrillItem>,
    pub new_set_name: String,
    pub new_set_size: usize,
    pub new_set_tag: String,
    pub new_set_color: String,
    pub new_set_min_gap: f64,

    // Sparring state
    pub spar_start_fen: String,
    pub spar_fen: String,
    spar_history: Vec<SparHistMove>,
    pub spar_color: Color,
    pub spar_elo: u32,
    pub spar_full: bool,
    pub spar_use_custom: bool,
    pub spar_thinking: bool,
    pub spar_eval_cp: Option<i32>,
    pub spar_eval_mate: Option<i32>,
    pub spar_status: String,
    pub spar_game_over: bool,
    pub custom_fen_input: String,
    spar_board: BoardInteraction,
}

impl DrillsViewState {
    pub fn new(settings: &EngineSettings) -> Self {
        Self {
            sub_tab: DrillsSubTab::Srs,
            loaded: false,
            drills: Vec::new(),
            tags: Vec::new(),
            due_only: false,
            tag_filter: String::new(),
            srs_index: 0,
            auto_advance: true,
            pending_advance_at: None,
            active_drill_id: None,
            drill_fen: STARTING_FEN.to_string(),
            drill_last_move: None,
            drill_pv_step: 0,
            drill_solved: false,
            drill_failed_once: false,
            drill_attempt_recorded: false,
            show_hint: false,
            show_solution: false,
            drill_banner: None,
            drill_start: Instant::now(),
            drill_board: BoardInteraction::default(),
            cycles: Vec::new(),
            groups: Vec::new(),
            active_cycle: None,
            cycle_drills: Vec::new(),
            new_set_name: "Blunder Cycle".to_string(),
            new_set_size: 10,
            new_set_tag: String::new(),
            new_set_color: "all".to_string(),
            new_set_min_gap: 8.0,
            spar_start_fen: STARTING_FEN.to_string(),
            spar_fen: STARTING_FEN.to_string(),
            spar_history: Vec::new(),
            spar_color: Color::White,
            spar_elo: settings.sparring_elo,
            spar_full: false,
            spar_use_custom: false,
            spar_thinking: false,
            spar_eval_cp: None,
            spar_eval_mate: None,
            spar_status: "Play against Stockfish from any position.".to_string(),
            spar_game_over: false,
            custom_fen_input: String::new(),
            spar_board: BoardInteraction::default(),
        }
    }

    pub fn load_all(&mut self, store: &Store) {
        self.loaded = true;
        self.reload_drills(store);
        self.reload_cycles(store);
    }

    pub fn reload_drills(&mut self, store: &Store) {
        let tag_opt = if self.tag_filter.is_empty() {
            None
        } else {
            Some(self.tag_filter.as_str())
        };
        if let Ok(list) = store.list_drills(None, self.due_only, tag_opt, None, None, 300) {
            self.drills = list;
            self.srs_index = 0;
        }
        if let Ok(tags) = store.list_drill_tags() {
            self.tags = tags;
        }
    }

    pub fn reload_cycles(&mut self, store: &Store) {
        if let Ok(list) = store.list_woodpecker_cycles() {
            self.groups = summarize_woodpecker_groups(&list);
            self.cycles = list;
        }
    }

    pub fn apply_sparring_seed(&mut self, seed: SparringSeed) {
        self.spar_start_fen = seed.fen.clone();
        self.spar_fen = seed.fen.clone();
        self.spar_color = seed.color;
        self.spar_history.clear();
        self.spar_game_over = false;
        self.spar_eval_cp = None;
        self.spar_eval_mate = None;
        self.spar_status = format!("Conversion rematch: {}", seed.label);
        self.custom_fen_input = seed.fen;
        self.spar_board.clear_annotations();
        self.sub_tab = DrillsSubTab::Sparring;
    }

    pub fn apply_sparring_reply(&mut self, res: Result<SparringMoveResult, String>, audio: &AudioPlayer) {
        self.spar_thinking = false;
        match res {
            Ok(reply) => {
                if let (Some(uci), Some(san)) = (reply.uci, reply.san) {
                    audio.play_san(Some(&san));
                    self.spar_history.push(SparHistMove {
                        fen: reply.fen_after.clone(),
                        san: san.clone(),
                        uci,
                    });
                    self.spar_fen = reply.fen_after;
                    self.spar_eval_cp = reply.eval_cp;
                    self.spar_eval_mate = reply.eval_mate;
                    if reply.game_over {
                        self.spar_game_over = true;
                        self.spar_status = format!(
                            "Game over ({}).",
                            reply.winner.as_deref().unwrap_or("finished")
                        );
                    } else if self.spar_full || self.spar_use_custom {
                        self.spar_status = format!("{} played {}.", reply.engine_name, san);
                    } else {
                        self.spar_status = format!(
                            "{} (~{}) played {}.",
                            reply.engine_name, self.spar_elo, san
                        );
                    }
                } else if reply.game_over {
                    self.spar_game_over = true;
                    self.spar_status = "Game over.".to_string();
                }
            }
            Err(err) => {
                self.spar_status = err;
            }
        }
    }

    fn current_drill(&self) -> Option<&DrillItem> {
        if self.sub_tab == DrillsSubTab::Woodpecker {
            let cyc = self.active_cycle.as_ref()?;
            if cyc.status != "active" {
                return None;
            }
            self.cycle_drills.get(cyc.current_index)
        } else {
            self.drills.get(self.srs_index)
        }
    }

    fn sync_active_drill(&mut self) {
        let next_id = self.current_drill().map(|d| d.id);
        if next_id != self.active_drill_id {
            self.active_drill_id = next_id;
            self.pending_advance_at = None;
            if let Some(d) = self.current_drill().cloned() {
                self.drill_fen = d.fen.clone();
                self.drill_last_move = None;
                self.drill_pv_step = 0;
                self.drill_solved = false;
                self.drill_failed_once = false;
                self.drill_attempt_recorded = false;
                self.show_hint = false;
                self.show_solution = false;
                let side = d
                    .player_color
                    .as_deref()
                    .unwrap_or_else(|| turn_color_str(&d.fen));
                self.drill_banner = Some((
                    0,
                    format!(
                        "Find the best move for {}. You played {} in the game.",
                        side,
                        d.played_san.as_deref().unwrap_or("?")
                    ),
                ));
                self.drill_start = Instant::now();
                self.drill_board.clear_annotations();
            } else {
                self.drill_fen = STARTING_FEN.to_string();
                self.drill_last_move = None;
                self.drill_banner = None;
                self.drill_attempt_recorded = false;
            }
        }
    }

    pub fn can_move_on_board(&self) -> bool {
        self.current_drill().is_some() && !self.drill_solved
    }

    /// Reveals the solution arrow and banner while leaving the board interactive
    /// so the user can still play through the solution move. Records the failed
    /// SRS attempt once immediately so playing the revealed move cannot inflate ease/reps.
    pub fn reveal_solution(&mut self, store: &Store) {
        if self.drill_solved || self.show_solution {
            return;
        }
        let Some(d) = self.current_drill().cloned() else {
            return;
        };
        self.drill_failed_once = true;
        self.show_hint = false;
        self.show_solution = true;
        let best_txt = d.best_san.as_deref().unwrap_or(&d.solution_uci);
        self.drill_banner = Some((
            -1,
            if self.sub_tab == DrillsSubTab::Srs {
                format!(
                    "Solution: {} (pv gap +{:.0} win%).",
                    best_txt,
                    d.pv_gap_win.unwrap_or(0.0)
                )
            } else {
                format!("Solution: {}", best_txt)
            },
        ));
        if !self.drill_attempt_recorded {
            self.record_attempt(store, false);
            self.drill_attempt_recorded = true;
        }
    }

    /// Applies a legal user move on the active drill board.
    /// Returns `true` if auto-advance was scheduled so the UI can wake its repaint loop.
    pub fn submit_user_move(
        &mut self,
        store: &Store,
        audio: &AudioPlayer,
        pm: crate::ui::board::PendingMove,
        now: Instant,
    ) -> bool {
        if self.drill_solved {
            return false;
        }
        let Some(d) = self.current_drill().cloned() else {
            return false;
        };
        let Ok(mut board) = parse_fen(&self.drill_fen) else {
            return false;
        };
        let Some(mv) = find_legal_move(&board, pm.from, pm.to, pm.promotion) else {
            return false;
        };
        let san = move_to_san(&board, mv);
        let played_uci = mv.to_uci(CastlingMode::Standard).to_string();
        let expected_uci = d
            .solution_pv
            .get(self.drill_pv_step)
            .map(String::as_str)
            .unwrap_or(d.solution_uci.as_str());

        if played_uci == expected_uci
            || played_uci[..4] == expected_uci[..4.min(expected_uci.len())]
        {
            board.play_unchecked(mv);
            let mut next_fen = pos_to_fen(&board);
            let mut next_last = split_uci(&played_uci);
            let mut next_step = self.drill_pv_step + 1;

            if next_step == 1 {
                if let Some(reply_uci) = d.solution_pv.get(1) {
                    if let Some(rm) = uci_to_move(&board, reply_uci) {
                        board.play_unchecked(rm);
                        next_fen = pos_to_fen(&board);
                        next_last = split_uci(reply_uci);
                        next_step += 1;
                    }
                }
            }

            self.drill_fen = next_fen;
            self.drill_last_move = next_last;
            self.drill_pv_step = next_step;
            self.show_hint = false;
            self.show_solution = false;

            let finished = next_step >= d.solution_pv.len().min(3) || next_step == 1;
            if finished {
                audio.play(SoundKind::Correct);
                self.drill_solved = true;
                let best_txt = d.best_san.as_deref().unwrap_or(expected_uci);
                if !self.drill_attempt_recorded {
                    self.record_attempt(store, !self.drill_failed_once);
                    self.drill_attempt_recorded = true;
                }
                let is_last = self.sub_tab == DrillsSubTab::Srs
                    && self.srs_index + 1 >= self.drills.len();
                let banner = if self.drill_failed_once {
                    if is_last {
                        format!("Solution played ({}). Queue complete.", best_txt)
                    } else {
                        format!("Solution played ({}).", best_txt)
                    }
                } else if is_last {
                    format!("Correct ({}). Queue complete.", best_txt)
                } else {
                    format!("Correct. Best move was {}.", best_txt)
                };
                self.drill_banner = Some((1, banner));
                // Schedule auto-advance even if the user revealed or missed once before finishing.
                return self.schedule_auto_advance(now);
            } else {
                audio.play_san(Some(&san));
                self.drill_banner = Some((0, "Good move. Find the follow-up.".to_string()));
                false
            }
        } else {
            audio.play(SoundKind::Wrong);
            self.drill_failed_once = true;
            let msg = if self.show_solution {
                format!("Not {}. Follow the green arrow to play the solution.", san)
            } else {
                format!("Not {}. Try again or click Hint.", san)
            };
            self.drill_banner = Some((-1, msg));
            false
        }
    }

    pub fn set_auto_advance(&mut self, enabled: bool) {
        self.auto_advance = enabled;
        if !enabled {
            self.pending_advance_at = None;
        }
    }

    pub fn schedule_auto_advance(&mut self, now: Instant) -> bool {
        if self.sub_tab == DrillsSubTab::Srs
            && self.auto_advance
            && self.srs_index + 1 < self.drills.len()
        {
            self.pending_advance_at = Some(now + std::time::Duration::from_millis(650));
            true
        } else {
            self.pending_advance_at = None;
            false
        }
    }

    pub fn advance_next_srs_drill(&mut self) -> bool {
        self.pending_advance_at = None;
        if self.sub_tab == DrillsSubTab::Srs && self.srs_index + 1 < self.drills.len() {
            self.srs_index += 1;
            self.sync_active_drill();
            true
        } else {
            false
        }
    }

    pub fn jump_srs_drill(&mut self, target: usize) {
        self.pending_advance_at = None;
        if self.sub_tab == DrillsSubTab::Srs && !self.drills.is_empty() {
            self.srs_index = target.min(self.drills.len() - 1);
            self.sync_active_drill();
        }
    }

    pub fn poll_auto_advance(&mut self, now: Instant) -> Option<std::time::Duration> {
        let at = self.pending_advance_at?;
        if !self.auto_advance || self.sub_tab != DrillsSubTab::Srs {
            self.pending_advance_at = None;
            return None;
        }
        if now >= at {
            self.advance_next_srs_drill();
            None
        } else {
            Some(at.saturating_duration_since(now))
        }
    }

    fn record_attempt(&mut self, store: &Store, solved: bool) {
        let Some(drill) = self.current_drill().cloned() else {
            return;
        };
        let elapsed_ms = self.drill_start.elapsed().as_millis() as u64;
        let srs = compute_sm2(
            drill.reps,
            drill.interval_days,
            drill.ease_factor,
            drill.lapses,
            solved,
            elapsed_ms,
            None,
        );
        let is_wp = self.sub_tab == DrillsSubTab::Woodpecker;
        let mode_str = if is_wp { "woodpecker" } else { "srs" };
        let cycle_id = if is_wp {
            self.active_cycle.as_ref().map(|c| c.id)
        } else {
            None
        };
        if let Ok(Some(updated)) = store.record_drill_attempt(
            drill.id,
            solved,
            elapsed_ms,
            mode_str,
            cycle_id,
            Some(&srs),
        ) {
            if let Some(slot) = self.drills.iter_mut().find(|d| d.id == updated.id) {
                *slot = updated;
            }
        }
        if self.sub_tab == DrillsSubTab::Woodpecker {
            if let Some(cyc) = self.active_cycle.clone() {
                if let Ok(Some(updated_cyc)) = store.record_woodpecker_step(cyc.id, solved, elapsed_ms) {
                    self.active_cycle = Some(updated_cyc);
                    self.reload_cycles(store);
                }
            }
        }
    }
}

#[derive(Default)]
pub struct DrillsActions {
    pub inspect_move: Option<(i64, usize)>,
    pub open_deep_fen: Option<String>,
    pub request_sparring_move: Option<(String, u32, bool, bool)>,
}

pub fn render_drills_view(
    ui: &mut Ui,
    store: &Arc<Store>,
    pieces: &PieceTextures,
    audio: &AudioPlayer,
    settings: &EngineSettings,
    engine_available: bool,
    blown_wins: &[BlownWin],
    st: &mut DrillsViewState,
) -> DrillsActions {
    if !st.loaded {
        st.load_all(store);
    }
    if let Some(remaining) = st.poll_auto_advance(Instant::now()) {
        ui.ctx()
            .request_repaint_after(remaining.min(std::time::Duration::from_millis(100)));
    }

    let mut actions = DrillsActions::default();
    let p = palette(ui.ctx());

    egui::Panel::top("drills_subnav")
        .exact_size(40.0)
        .frame(
            egui::Frame::new()
                .fill(p.bg_surface)
                .stroke(egui::Stroke::NONE)
                .inner_margin(egui::Margin::symmetric(14, 8)),
        )
        .show(ui, |ui| {
            let tabs = [
                (DrillsSubTab::Srs, "Blunder Drills (SRS)".to_string()),
                (DrillsSubTab::Woodpecker, "Woodpecker Cycles".to_string()),
                (DrillsSubTab::Sparring, "Conversion Sparring".to_string()),
            ];
            if let Some(next_tab) = studio_underline_tabs(ui, "drills_subnav_tabs", &tabs, st.sub_tab, p) {
                st.sub_tab = next_tab;
            }
        });

    if st.sub_tab == DrillsSubTab::Sparring {
        render_sparring(ui, pieces, audio, settings, engine_available, blown_wins, st, &mut actions);
    } else {
        st.sync_active_drill();
        render_puzzle_workspace(ui, store, pieces, audio, settings.board_theme, st, &mut actions);
    }

    actions
}

fn render_sparring(
    ui: &mut Ui,
    pieces: &PieceTextures,
    audio: &AudioPlayer,
    settings: &EngineSettings,
    engine_available: bool,
    blown_wins: &[BlownWin],
    st: &mut DrillsViewState,
    actions: &mut DrillsActions,
) {
    let p = palette(ui.ctx());
    let last_mv = st.spar_history.last().and_then(|m| split_uci(&m.uci));
    let opp_name = if st.spar_use_custom {
        "Custom UCI"
    } else {
        "Stockfish"
    };
    let turn_matches = turn_color_str(&st.spar_fen)
        == if st.spar_color == Color::White {
            "white"
        } else {
            "black"
        };

    let avail = ui.available_size();
    let target_board_w = (avail.y - 104.0).clamp(340.0, 1200.0) + 64.0;
    let right_default = (avail.x - target_board_w).clamp(380.0, 860.0);

    egui::Panel::right("drills_panel_v2")
        .resizable(true)
        .default_size(right_default)
        .min_size(340.0)
        .max_size(960.0)
        .frame(
            egui::Frame::new()
                .fill(p.bg_surface)
                .stroke(egui::Stroke::NONE)
                .inner_margin(egui::Margin::same(12)),
        )
        .show(ui, |ui| {
            egui::ScrollArea::vertical().id_salt("spar_scroll").show(ui, |ui| {
                studio_card_elevated(p).show(ui, |ui| {
                    ui.set_min_width(ui.available_width());
                    ui.label(RichText::new("OPPONENT STRENGTH").color(p.text_muted).size(10.5).strong());
                    ui.horizontal(|ui| {
                        ui.label(RichText::new("Side:").color(p.text_secondary));
                        let prev_col = st.spar_color;
                        ui.selectable_value(&mut st.spar_color, Color::White, "White");
                        ui.selectable_value(&mut st.spar_color, Color::Black, "Black");
                        if st.spar_color != prev_col
                            && st.spar_history.is_empty()
                            && st.spar_color == Color::Black
                            && turn_color_str(&st.spar_fen) == "white"
                            && engine_available
                            && !st.spar_thinking
                            && !st.spar_game_over
                        {
                            st.spar_thinking = true;
                            st.spar_status = "Thinking...".to_string();
                            actions.request_sparring_move = Some((
                                st.spar_fen.clone(),
                                st.spar_elo,
                                st.spar_full,
                                st.spar_use_custom,
                            ));
                        }
                    });
                    ui.checkbox(&mut st.spar_full, "Full-strength Stockfish");
                    if !st.spar_full && !st.spar_use_custom {
                        st.spar_elo = st.spar_elo.clamp(200, 3190);
                        ui.horizontal(|ui| {
                            ui.label(
                                RichText::new("Elo Strength")
                                    .color(p.text_primary)
                                    .strong()
                                    .size(12.0),
                            );
                            let badge = if st.spar_elo <= 200 {
                                format!("Chud ({})", st.spar_elo)
                            } else if st.spar_elo >= 3190 {
                                format!("Chad ({})", st.spar_elo)
                            } else {
                                format!("{} Elo", st.spar_elo)
                            };
                            ui.label(
                                RichText::new(badge)
                                    .monospace()
                                    .color(p.info_blue)
                                    .size(11.5),
                            );
                        });
                        ui.horizontal(|ui| {
                            if ui.small_button("Chud (200)").clicked() {
                                st.spar_elo = 200;
                            }
                            ui.add(egui::Slider::new(&mut st.spar_elo, 200..=3190));
                            if ui.small_button("Chad (3190)").clicked() {
                                st.spar_elo = 3190;
                            }
                        });
                    }
                    if settings.sparring_engine_cmd.is_some() {
                        ui.checkbox(&mut st.spar_use_custom, "Use custom UCI engine (Maia/lc0)");
                    }
                    ui.label(RichText::new(&st.spar_status).color(p.text_primary).size(12.0));
                    ui.horizontal_wrapped(|ui| {
                        if ui
                            .add_enabled(!st.spar_history.is_empty() && !st.spar_thinking, egui::Button::new("Undo"))
                            .clicked()
                        {
                            let drop = if st.spar_history.len() >= 2 && turn_matches { 2 } else { 1 };
                            let new_len = st.spar_history.len().saturating_sub(drop);
                            st.spar_history.truncate(new_len);
                            st.spar_fen = st
                                .spar_history
                                .last()
                                .map(|m| m.fen.clone())
                                .unwrap_or_else(|| st.spar_start_fen.clone());
                            st.spar_game_over = false;
                            st.spar_status = "Undid last turn.".to_string();
                        }
                        if ui.button("Reset").clicked() {
                            st.spar_fen = st.spar_start_fen.clone();
                            st.spar_history.clear();
                            st.spar_game_over = false;
                            st.spar_eval_cp = None;
                            st.spar_eval_mate = None;
                            st.spar_status = "Position reset.".to_string();
                        }
                        if ui.button("Open in Deep Dive").clicked() {
                            actions.open_deep_fen = Some(st.spar_fen.clone());
                        }
                        if !turn_matches && !st.spar_game_over {
                            if ui
                                .add_enabled(engine_available && !st.spar_thinking, primary_button("Engine move now"))
                                .clicked()
                            {
                                st.spar_thinking = true;
                                st.spar_status = "Thinking...".to_string();
                                actions.request_sparring_move = Some((
                                    st.spar_fen.clone(),
                                    st.spar_elo,
                                    st.spar_full,
                                    st.spar_use_custom,
                                ));
                            }
                        }
                    });
                });

                if !blown_wins.is_empty() {
                    ui.add_space(6.0);
                    studio_card_elevated(p).show(ui, |ui| {
                        ui.set_min_width(ui.available_width());
                        ui.label(RichText::new("LOAD FROM BLOWN WINS").color(p.text_muted).size(10.5).strong());
                        for bw in blown_wins.iter().take(5) {
                            let lbl = format!(
                                "vs {} ({})  |  {}",
                                bw.opponent,
                                bw.color,
                                format_eval(bw.peak_eval_cp, bw.peak_mate)
                            );
                            if ui.button(lbl).clicked() {
                                let col = if bw.color == "black" {
                                    Color::Black
                                } else {
                                    Color::White
                                };
                                st.apply_sparring_seed(SparringSeed {
                                    fen: bw.fen_at_peak.clone(),
                                    label: format!(
                                        "vs {} (peak {})",
                                        bw.opponent,
                                        format_eval(bw.peak_eval_cp, bw.peak_mate)
                                    ),
                                    color: col,
                                });
                            }
                        }
                    });
                }

                ui.add_space(6.0);
                studio_card_elevated(p).show(ui, |ui| {
                    ui.set_min_width(ui.available_width());
                    ui.label(RichText::new("CUSTOM FEN").color(p.text_muted).size(10.5).strong());
                    ui.horizontal(|ui| {
                        ui.add(
                            egui::TextEdit::singleline(&mut st.custom_fen_input)
                                .font(egui::TextStyle::Monospace)
                                .hint_text("Paste FEN...")
                                .desired_width((ui.available_width() - 62.0).max(160.0)),
                        );
                        if ui.button("Load").clicked() {
                            match parse_fen(st.custom_fen_input.trim()) {
                                Ok(pos) => {
                                    let fen = pos_to_fen(&pos);
                                    let col = pos.turn();
                                    st.apply_sparring_seed(SparringSeed {
                                        fen,
                                        label: "Custom FEN".to_string(),
                                        color: col,
                                    });
                                }
                                Err(_) => st.spar_status = "Invalid FEN string.".to_string(),
                            }
                        }
                    });
                });

                ui.add_space(6.0);
                studio_card_elevated(p).show(ui, |ui| {
                    ui.set_min_width(ui.available_width());
                    ui.label(RichText::new("SPARRING MOVES").color(p.text_muted).size(10.5).strong());
                    if st.spar_history.is_empty() {
                        ui.label(RichText::new("Make a move on the board to begin.").color(p.text_muted));
                    } else {
                        let line = st
                            .spar_history
                            .iter()
                            .enumerate()
                            .map(|(i, m)| format!("{}. {}", i + 1, m.san))
                            .collect::<Vec<_>>()
                            .join("  ");
                        ui.label(RichText::new(line).monospace().color(p.text_secondary));
                    }
                });
            });
        });

    egui::CentralPanel::default()
        .frame(
            egui::Frame::new()
                .fill(p.bg_base)
                .inner_margin(egui::Margin::same(10)),
        )
        .show(ui, |ui| {
            let props = BoardProps {
                id_salt: "sparring_board",
                fen: &st.spar_fen,
                orientation: st.spar_color,
                theme: settings.board_theme,
                last_move: last_mv,
                highlights: &[],
                arrows: &[],
                eval_cp: st.spar_eval_cp,
                eval_mate: st.spar_eval_mate,
                show_eval_bar: true,
                grade_badge: None,
                white_player: PlayerStrip {
                    name: if st.spar_color == Color::White { "You" } else { opp_name },
                    elo: if st.spar_color == Color::White || st.spar_full || st.spar_use_custom {
                        None
                    } else {
                        Some(st.spar_elo as i32)
                    },
                    clock: None,
                    accuracy: None,
                    color: Color::White,
                },
                black_player: PlayerStrip {
                    name: if st.spar_color == Color::Black { "You" } else { opp_name },
                    elo: if st.spar_color == Color::Black || st.spar_full || st.spar_use_custom {
                        None
                    } else {
                        Some(st.spar_elo as i32)
                    },
                    clock: None,
                    accuracy: None,
                    color: Color::Black,
                },
                can_move: !st.spar_thinking && !st.spar_game_over && turn_matches,
                is_exploring: false,
                can_prev: !st.spar_history.is_empty() && !st.spar_thinking,
                can_next: false,
                show_autoplay: false,
                is_playing: false,
                autoplay_speed_label: None,
                max_board_size: 1200.0,
            };
            let b_act = render_board_stage(ui, pieces, &props, &mut st.spar_board);
            if b_act.flip {
                st.spar_color = !st.spar_color;
            }
            if b_act.first {
                st.spar_fen = st.spar_start_fen.clone();
                st.spar_history.clear();
                st.spar_game_over = false;
                st.spar_eval_cp = None;
                st.spar_eval_mate = None;
                st.spar_status = "Reset to start position.".to_string();
            }
            if b_act.prev && !st.spar_history.is_empty() && !st.spar_thinking {
                let drop = if st.spar_history.len() >= 2 && turn_matches {
                    2
                } else {
                    1
                };
                let new_len = st.spar_history.len().saturating_sub(drop);
                st.spar_history.truncate(new_len);
                st.spar_fen = st
                    .spar_history
                    .last()
                    .map(|m| m.fen.clone())
                    .unwrap_or_else(|| st.spar_start_fen.clone());
                st.spar_game_over = false;
                st.spar_status = "Undid last turn.".to_string();
            }
            if let Some(pm) = b_act.user_move {
                if let Ok(mut board) = parse_fen(&st.spar_fen) {
                    if let Some(mv) = find_legal_move(&board, pm.from, pm.to, pm.promotion) {
                        let san = move_to_san(&board, mv);
                        let uci = mv.to_uci(CastlingMode::Standard).to_string();
                        board.play_unchecked(mv);
                        let next_fen = pos_to_fen(&board);
                        audio.play_san(Some(&san));
                        st.spar_history.push(SparHistMove {
                            fen: next_fen.clone(),
                            san,
                            uci,
                        });
                        st.spar_fen = next_fen.clone();
                        if board.is_game_over() {
                            st.spar_game_over = true;
                            st.spar_status = if board.is_checkmate() {
                                "Checkmate.".to_string()
                            } else {
                                "Draw / game over.".to_string()
                            };
                        } else if engine_available {
                            st.spar_thinking = true;
                            st.spar_status = "Thinking...".to_string();
                            actions.request_sparring_move = Some((
                                next_fen,
                                st.spar_elo,
                                st.spar_full,
                                st.spar_use_custom,
                            ));
                        }
                    }
                }
            }
        });
}

fn render_puzzle_workspace(
    ui: &mut Ui,
    store: &Arc<Store>,
    pieces: &PieceTextures,
    audio: &AudioPlayer,
    board_theme: BoardTheme,
    st: &mut DrillsViewState,
    actions: &mut DrillsActions,
) {
    let active_drill = st.current_drill().cloned();
    let orientation = active_drill
        .as_ref()
        .and_then(|d| d.player_color.as_deref())
        .map(|c| if c == "black" { Color::Black } else { Color::White })
        .unwrap_or_else(|| {
            if turn_color_str(&st.drill_fen) == "black" {
                Color::Black
            } else {
                Color::White
            }
        });

    let mut highlights = Vec::new();
    let mut arrows = Vec::new();
    if let Some(ref d) = active_drill {
        let uci = d
            .solution_pv
            .get(st.drill_pv_step)
            .map(String::as_str)
            .unwrap_or(d.solution_uci.as_str());
        if st.show_solution {
            if let Some(a) = BoardArrow::from_uci(uci, green_arrow_color()) {
                arrows.push(a);
            }
        } else if st.show_hint {
            if let Some((from, _to)) = split_uci(uci) {
                highlights.push((from, square_highlight_color("hint")));
            }
        }
    }

    let w_name = active_drill
        .as_ref()
        .and_then(|d| d.white_player.as_deref())
        .unwrap_or("White")
        .to_string();
    let b_name = active_drill
        .as_ref()
        .and_then(|d| d.black_player.as_deref())
        .unwrap_or("Black")
        .to_string();

    let p = palette(ui.ctx());
    let avail = ui.available_size();
    let target_board_w = (avail.y - 104.0).clamp(340.0, 1200.0) + 64.0;
    let right_default = (avail.x - target_board_w).clamp(380.0, 860.0);

    egui::Panel::right("drills_panel_v2")
        .resizable(true)
        .default_size(right_default)
        .min_size(340.0)
        .max_size(960.0)
        .frame(
            egui::Frame::new()
                .fill(p.bg_surface)
                .stroke(egui::Stroke::NONE)
                .inner_margin(egui::Margin::same(12)),
        )
        .show(ui, |ui| {
            egui::ScrollArea::vertical()
                .id_salt("drill_panel_scroll")
                .show(ui, |ui| {
                    if st.sub_tab == DrillsSubTab::Srs {
                        studio_card_elevated(p).show(ui, |ui| {
                            ui.set_min_width(ui.available_width());
                            ui.horizontal(|ui| {
                                ui.label(RichText::new("BLUNDER PUZZLE QUEUE").color(p.text_muted).size(10.5).strong());
                                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                    if ui.button("Extract Drills").clicked() {
                                        if let Ok((scanned, bundles)) =
                                            store.get_reviewed_games_and_moves(None, None, None)
                                        {
                                            let mut added = 0usize;
                                            for b in &bundles {
                                                for c in extract_drills_from_review(&b.game, &b.review, None, 8.0) {
                                                    if let Ok((_, created)) = store.upsert_drill(&c) {
                                                        if created {
                                                            added += 1;
                                                        }
                                                    }
                                                }
                                            }
                                            st.reload_drills(store);
                                            st.drill_banner = Some((
                                                1,
                                                format!(
                                                    "Scanned {} game(s). Added {} new drill(s) ({} total).",
                                                    scanned,
                                                    added,
                                                    st.drills.len()
                                                ),
                                            ));
                                        }
                                    }
                                });
                            });
                            ui.horizontal_wrapped(|ui| {
                                let prev_due = st.due_only;
                                let prev_tag = st.tag_filter.clone();
                                ui.checkbox(&mut st.due_only, "Due only");
                                let mut auto_next = st.auto_advance;
                                if ui.checkbox(&mut auto_next, "Auto-next").changed() {
                                    st.set_auto_advance(auto_next);
                                }
                                egui::ComboBox::from_id_salt("drill_tag_filter")
                                    .selected_text(if st.tag_filter.is_empty() {
                                        "All motifs".to_string()
                                    } else {
                                        st.tag_filter.replace('_', " ")
                                    })
                                    .show_ui(ui, |ui| {
                                        ui.selectable_value(&mut st.tag_filter, String::new(), "All motifs");
                                        for t in &st.tags {
                                            ui.selectable_value(
                                                &mut st.tag_filter,
                                                t.clone(),
                                                t.replace('_', " "),
                                            );
                                        }
                                    });
                                if prev_due != st.due_only || prev_tag != st.tag_filter {
                                    st.reload_drills(store);
                                }
                            });
                        });

                        ui.add_space(6.0);
                        if let Some(ref d) = active_drill {
                            studio_card_elevated(p).show(ui, |ui| {
                                ui.set_min_width(ui.available_width());
                                ui.horizontal(|ui| {
                                    ui.label(
                                        RichText::new(format!(
                                            "Drill {} / {}",
                                            st.srs_index + 1,
                                            st.drills.len()
                                        ))
                                        .monospace()
                                        .color(p.text_secondary),
                                    );
                                    if let Some(ref cls) = d.classification {
                                        let meta = grade_meta(cls);
                                        badge_chip(
                                            ui,
                                            d.headline.as_deref().unwrap_or(meta.label),
                                            meta.color,
                                            meta.bg,
                                        );
                                    }
                                });
                                if let Some((kind, ref text)) = st.drill_banner {
                                    let col = match kind {
                                        1 => p.green,
                                        -1 => p.accent,
                                        _ => p.text_primary,
                                    };
                                    ui.label(RichText::new(text).color(col));
                                }
                                ui.label(
                                    RichText::new(format!(
                                        "Reps: {}  |  Ease: {:.2}  |  PV gap: +{:.0}%",
                                        d.reps,
                                        d.ease_factor,
                                        d.pv_gap_win.unwrap_or(0.0)
                                    ))
                                    .monospace()
                                    .color(p.text_muted)
                                    .size(11.0),
                                );
                                ui.horizontal_wrapped(|ui| {
                                    if ui.button("Hint").clicked() {
                                        st.show_hint = true;
                                    }
                                    if ui
                                        .add_enabled(
                                            !st.drill_solved && !st.show_solution,
                                            egui::Button::new("Show Solution"),
                                        )
                                        .clicked()
                                    {
                                        st.reveal_solution(store);
                                    }
                                    if ui
                                        .add_enabled(
                                            st.srs_index + 1 < st.drills.len(),
                                            primary_button("Next Drill"),
                                        )
                                        .clicked()
                                    {
                                        st.advance_next_srs_drill();
                                    }
                                });
                                ui.horizontal(|ui| {
                                    if ui.small_button("Open Game").clicked() {
                                        actions.inspect_move = Some((d.game_id, d.ply));
                                    }
                                    if ui.small_button("Spar Position").clicked() {
                                        let col = if d.player_color.as_deref() == Some("black") {
                                            Color::Black
                                        } else {
                                            Color::White
                                        };
                                        st.apply_sparring_seed(SparringSeed {
                                            fen: d.fen.clone(),
                                            label: format!("Drill from {} vs {}", w_name, b_name),
                                            color: col,
                                        });
                                    }
                                });
                            });
                        } else if studio_empty_state(
                            ui,
                            "drills_empty_srs",
                            "No drills in queue",
                            "Review games or scan your existing reviews to build MultiPV-verified blunder puzzles.",
                            Some("Extract Drills"),
                            p,
                        ) {
                            if let Ok((scanned, bundles)) =
                                store.get_reviewed_games_and_moves(None, None, None)
                            {
                                let mut added = 0usize;
                                for b in &bundles {
                                    for c in extract_drills_from_review(&b.game, &b.review, None, 8.0) {
                                        if let Ok((_, created)) = store.upsert_drill(&c) {
                                            if created {
                                                added += 1;
                                            }
                                        }
                                    }
                                }
                                st.reload_drills(store);
                                st.drill_banner = Some((
                                    1,
                                    format!(
                                        "Scanned {} game(s). Added {} new drill(s) ({} total).",
                                        scanned,
                                        added,
                                        st.drills.len()
                                    ),
                                ));
                            }
                        }
                    } else {
                        // Woodpecker Cycles
                        studio_card_elevated(p).show(ui, |ui| {
                            ui.set_min_width(ui.available_width());
                            ui.label(RichText::new("NEW WOODPECKER SET").color(p.text_muted).size(10.5).strong());
                            ui.add(
                                egui::TextEdit::singleline(&mut st.new_set_name)
                                    .hint_text("Set name")
                                    .desired_width(f32::INFINITY),
                            );
                            ui.horizontal_wrapped(|ui| {
                                egui::ComboBox::from_id_salt("wp_size")
                                    .selected_text(if st.new_set_size >= 200 {
                                        "All".to_string()
                                    } else {
                                        format!("{} puzzles", st.new_set_size)
                                    })
                                    .show_ui(ui, |ui| {
                                        for n in [5usize, 10, 20, 50, 200] {
                                            ui.selectable_value(
                                                &mut st.new_set_size,
                                                n,
                                                if n == 200 { "All".to_string() } else { format!("{} puzzles", n) },
                                            );
                                        }
                                    });
                                egui::ComboBox::from_id_salt("wp_tag")
                                    .selected_text(if st.new_set_tag.is_empty() {
                                        "All motifs".to_string()
                                    } else {
                                        st.new_set_tag.replace('_', " ")
                                    })
                                    .show_ui(ui, |ui| {
                                        ui.selectable_value(&mut st.new_set_tag, String::new(), "All motifs");
                                        for t in &st.tags {
                                            ui.selectable_value(&mut st.new_set_tag, t.clone(), t.replace('_', " "));
                                        }
                                    });
                                egui::ComboBox::from_id_salt("wp_col")
                                    .selected_text(&st.new_set_color)
                                    .show_ui(ui, |ui| {
                                        for c in ["all", "white", "black"] {
                                            ui.selectable_value(&mut st.new_set_color, c.to_string(), c);
                                        }
                                    });
                                egui::ComboBox::from_id_salt("wp_gap")
                                    .selected_text(format!("Gap >= {:.0}%", st.new_set_min_gap))
                                    .show_ui(ui, |ui| {
                                        for g in [8.0_f64, 12.0, 18.0] {
                                            ui.selectable_value(&mut st.new_set_min_gap, g, format!("Gap >= {:.0}%", g));
                                        }
                                    });
                            });
                            if ui.add(primary_button("Create Woodpecker Set")).clicked() {
                                let tag_opt = if st.new_set_tag.is_empty() {
                                    None
                                } else {
                                    Some(st.new_set_tag.as_str())
                                };
                                let col_opt = if st.new_set_color == "all" {
                                    None
                                } else {
                                    Some(st.new_set_color.as_str())
                                };
                                let matching = store
                                    .list_drills(None, false, tag_opt, col_opt, Some(st.new_set_min_gap), st.new_set_size)
                                    .unwrap_or_default();
                                let ids: Vec<i64> = matching.iter().map(|d| d.id).collect();
                                if ids.is_empty() {
                                    st.drill_banner = Some((-1, "No drills matched those filters.".to_string()));
                                } else if let Ok(cyc) = store.create_woodpecker_cycle(
                                    &st.new_set_name,
                                    &ids,
                                    1,
                                    tag_opt,
                                    col_opt,
                                    Some(st.new_set_min_gap),
                                ) {
                                    st.cycle_drills = store.get_woodpecker_drills(&cyc).unwrap_or_default();
                                    st.active_cycle = Some(cyc);
                                    st.reload_cycles(store);
                                }
                            }
                        });

                        if let (Some(ref cyc), Some(ref _d)) = (st.active_cycle.clone(), active_drill.clone()) {
                            if cyc.status == "active" {
                                ui.add_space(6.0);
                                studio_card_elevated(p).show(ui, |ui| {
                                    ui.set_min_width(ui.available_width());
                                    ui.label(
                                        RichText::new(format!("{} - Cycle {}", cyc.name, cyc.cycle_number))
                                            .strong(),
                                    );
                                    ui.label(
                                        RichText::new(format!(
                                            "Puzzle {} / {}  |  {} ok / {} miss",
                                            cyc.current_index + 1,
                                            cyc.drill_ids.len(),
                                            cyc.solved_count,
                                            cyc.failed_count
                                        ))
                                        .monospace()
                                        .color(p.text_secondary)
                                        .size(11.5),
                                    );
                                    if let Some((kind, ref text)) = st.drill_banner {
                                        let col = match kind {
                                            1 => p.green,
                                            -1 => p.accent,
                                            _ => p.text_primary,
                                        };
                                        ui.label(RichText::new(text).color(col));
                                    }
                                    ui.horizontal(|ui| {
                                        if ui.button("Hint").clicked() {
                                            st.show_hint = true;
                                        }
                                        if ui
                                            .add_enabled(
                                                !st.drill_solved && !st.show_solution,
                                                egui::Button::new("Skip / Reveal"),
                                            )
                                            .clicked()
                                        {
                                            st.reveal_solution(store);
                                        }
                                    });
                                });
                            }
                        }

                        if !st.groups.is_empty() {
                            ui.add_space(6.0);
                            studio_card_elevated(p).show(ui, |ui| {
                                ui.set_min_width(ui.available_width());
                                ui.label(RichText::new("CYCLE PROGRESSION").color(p.text_muted).size(10.5).strong());
                                for g in &st.groups {
                                    ui.label(RichText::new(&g.name).strong());
                                    render_woodpecker_chart(ui, g);
                                    egui::Grid::new(("wp_tbl", &g.name))
                                        .num_columns(5)
                                        .spacing([12.0, 2.0])
                                        .show(ui, |ui| {
                                            for h in ["Cycle", "Acc", "Time", "Sec/P", "Speedup"] {
                                                ui.label(RichText::new(h).color(p.text_muted).size(10.5));
                                            }
                                            ui.end_row();
                                            for r in &g.cycles {
                                                ui.label(RichText::new(format!("#{}", r.cycle_number)).monospace());
                                                ui.label(RichText::new(format!("{:.0}%", r.accuracy_pct)).monospace());
                                                ui.label(RichText::new(format_duration_ms(r.total_elapsed_ms)).monospace());
                                                ui.label(RichText::new(format!("{:.1}s", r.sec_per_puzzle)).monospace());
                                                let sp = if r.speedup_pct > 0.0 {
                                                    format!("+{:.0}%", r.speedup_pct)
                                                } else {
                                                    "-".to_string()
                                                };
                                                ui.label(
                                                    RichText::new(sp)
                                                        .monospace()
                                                        .color(if r.speedup_pct > 0.0 { p.green } else { p.text_muted }),
                                                );
                                                ui.end_row();
                                            }
                                        });
                                }
                            });
                        }

                        ui.add_space(6.0);
                        studio_card_elevated(p).show(ui, |ui| {
                            ui.set_min_width(ui.available_width());
                            ui.label(RichText::new("MANAGE CYCLES").color(p.text_muted).size(10.5).strong());
                            if st.cycles.is_empty() {
                                ui.label(RichText::new("Create a set to train repeat-cycle pattern speed.").color(p.text_muted));
                            } else {
                                for c in st.cycles.clone() {
                                    ui.horizontal_wrapped(|ui| {
                                        ui.label(format!(
                                            "{} (C{}) | {} | {}/{} | {}",
                                            c.name,
                                            c.cycle_number,
                                            c.status,
                                            c.solved_count,
                                            c.drill_ids.len(),
                                            format_duration_ms(c.total_elapsed_ms)
                                        ));
                                        if c.status == "active" {
                                            if ui.small_button("Resume").clicked() {
                                                st.cycle_drills = store.get_woodpecker_drills(&c).unwrap_or_default();
                                                st.active_cycle = Some(c.clone());
                                            }
                                        } else if ui.small_button("Next Cycle").clicked() {
                                            if let Ok(Some(next_c)) = store.start_next_woodpecker_cycle(c.id) {
                                                st.cycle_drills = store.get_woodpecker_drills(&next_c).unwrap_or_default();
                                                st.active_cycle = Some(next_c);
                                                st.reload_cycles(store);
                                            }
                                        }
                                        if ui.small_button("x").clicked() {
                                            let _ = store.delete_woodpecker_cycle(c.id);
                                            if st.active_cycle.as_ref().map(|a| a.id) == Some(c.id) {
                                                st.active_cycle = None;
                                                st.cycle_drills.clear();
                                            }
                                            st.reload_cycles(store);
                                        }
                                    });
                                }
                            }
                        });
                    }
                });
        });

    egui::CentralPanel::default()
        .frame(
            egui::Frame::new()
                .fill(p.bg_base)
                .inner_margin(egui::Margin::same(10)),
        )
        .show(ui, |ui| {
            let props = BoardProps {
                id_salt: "drill_board",
                fen: &st.drill_fen,
                orientation,
                theme: board_theme,
                last_move: st.drill_last_move,
                highlights: &highlights,
                arrows: &arrows,
                eval_cp: None,
                eval_mate: None,
                show_eval_bar: false,
                grade_badge: None,
                white_player: PlayerStrip {
                    name: &w_name,
                    elo: None,
                    clock: None,
                    accuracy: None,
                    color: Color::White,
                },
                black_player: PlayerStrip {
                    name: &b_name,
                    elo: None,
                    clock: None,
                    accuracy: None,
                    color: Color::Black,
                },
                can_move: st.can_move_on_board(),
                is_exploring: false,
                can_prev: st.sub_tab == DrillsSubTab::Srs && st.srs_index > 0,
                can_next: st.sub_tab == DrillsSubTab::Srs && st.srs_index + 1 < st.drills.len(),
                show_autoplay: false,
                is_playing: false,
                autoplay_speed_label: None,
                max_board_size: 1200.0,
            };
            let b_act = render_board_stage(ui, pieces, &props, &mut st.drill_board);
            if b_act.first && st.sub_tab == DrillsSubTab::Srs {
                st.jump_srs_drill(0);
            } else if b_act.prev && st.sub_tab == DrillsSubTab::Srs && st.srs_index > 0 {
                st.jump_srs_drill(st.srs_index - 1);
            } else if b_act.next && st.sub_tab == DrillsSubTab::Srs {
                st.advance_next_srs_drill();
            } else if b_act.last && st.sub_tab == DrillsSubTab::Srs {
                st.jump_srs_drill(st.drills.len().saturating_sub(1));
            }

            if let Some(pm) = b_act.user_move {
                if st.submit_user_move(store, audio, pm, Instant::now()) {
                    ui.ctx()
                        .request_repaint_after(std::time::Duration::from_millis(80));
                }
            }
        });
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    fn sample_drill(id: i64) -> DrillItem {
        DrillItem {
            id,
            game_id: 1,
            ply: id as usize,
            fen: STARTING_FEN.to_string(),
            solution_uci: "e2e4".to_string(),
            solution_pv: vec!["e2e4".to_string()],
            pv_gap_win: Some(20.0),
            tactical_tags: vec![],
            due_at: None,
            interval_days: 1.0,
            ease_factor: 2.5,
            reps: 0,
            lapses: 0,
            player_color: Some("white".to_string()),
            played_uci: Some("a2a3".to_string()),
            played_san: Some("a3".to_string()),
            best_san: Some("e4".to_string()),
            classification: Some("blunder".to_string()),
            headline: None,
            last_reviewed_at: None,
            created_at: String::new(),
            white_player: None,
            black_player: None,
            opening_name: None,
            eco: None,
            played_at: None,
        }
    }

    #[test]
    fn auto_next_fires_cancels_and_handles_end_of_queue() {
        let mut st = DrillsViewState::new(&EngineSettings::default());
        st.drills = vec![sample_drill(1), sample_drill(2)];
        st.sync_active_drill();

        let t0 = Instant::now();
        assert!(st.schedule_auto_advance(t0));
        assert!(st.poll_auto_advance(t0 + Duration::from_millis(200)).is_some());
        assert_eq!(st.srs_index, 0);

        // Timer fires and transitions via the same path as manual Next
        assert!(st.poll_auto_advance(t0 + Duration::from_millis(700)).is_none());
        assert_eq!(st.srs_index, 1);
        assert_eq!(st.active_drill_id, Some(2));
        assert!(st.pending_advance_at.is_none());

        // End of queue does not schedule or panic
        assert!(!st.schedule_auto_advance(t0));
        assert!(!st.advance_next_srs_drill());
        assert_eq!(st.srs_index, 1);

        // Toggling Auto-next off cancels any pending timer
        st.jump_srs_drill(0);
        assert!(st.schedule_auto_advance(t0));
        st.set_auto_advance(false);
        assert!(st.pending_advance_at.is_none());
        assert!(st.poll_auto_advance(t0 + Duration::from_secs(2)).is_none());
        assert_eq!(st.srs_index, 0);

        // Manual Next cancels pending timer (no double-advance)
        st.set_auto_advance(true);
        assert!(st.schedule_auto_advance(t0));
        assert!(st.advance_next_srs_drill());
        assert_eq!(st.srs_index, 1);
        assert!(st.pending_advance_at.is_none());
    }

    fn seed_two_drills(store: &Store) -> (DrillItem, DrillItem) {
        let pgn = "[Event \"Test\"]\n[White \"palaci0s\"]\n[Black \"opp\"]\n[Result \"1-0\"]\n\n1. e4 e5 2. Nf3 Nc6 1-0";
        let parsed = crate::importers::pgn::parse_pgn_games(pgn, "chesscom").remove(0);
        let (game, _) = store.upsert_game(&parsed).unwrap();
        let make = |ply: usize| crate::models::DrillCandidate {
            game_id: game.id,
            ply,
            fen: STARTING_FEN.to_string(),
            solution_uci: "e2e4".to_string(),
            solution_pv: vec!["e2e4".to_string()],
            pv_gap_win: 21.0,
            tactical_tags: vec!["blunder".to_string()],
            player_color: "white".to_string(),
            played_uci: Some("a2a3".to_string()),
            played_san: Some("a3".to_string()),
            best_san: Some("e4".to_string()),
            classification: Some("blunder".to_string()),
            headline: Some("drops a pawn".to_string()),
        };
        let (d1, _) = store.upsert_drill(&make(1)).unwrap();
        let (d2, _) = store.upsert_drill(&make(2)).unwrap();
        (d1, d2)
    }

    #[test]
    fn show_solution_keeps_board_unlocked_advances_cleanly_and_preserves_srs_grading() {
        let store = Store::open_in_memory().unwrap();
        let (mut d1, d2) = seed_two_drills(&store);
        // Simulate a drill that already had 2 successful reps before revealing solution.
        let srs_up = compute_sm2(0, 1.0, 2.5, 0, true, 500, None);
        d1 = store
            .record_drill_attempt(d1.id, true, 500, "srs", None, Some(&srs_up))
            .unwrap()
            .unwrap();
        let srs_up2 = compute_sm2(d1.reps, d1.interval_days, d1.ease_factor, d1.lapses, true, 500, None);
        d1 = store
            .record_drill_attempt(d1.id, true, 500, "srs", None, Some(&srs_up2))
            .unwrap()
            .unwrap();
        assert_eq!(d1.reps, 2);

        let mut st = DrillsViewState::new(&EngineSettings::default());
        st.drills = vec![d1.clone(), d2];
        st.sync_active_drill();
        let audio = AudioPlayer::new(true);

        st.reveal_solution(&store);
        assert!(st.can_move_on_board(), "board must stay unlocked after Show Solution");
        assert!(st.show_solution);
        assert!(!st.drill_solved);
        assert!(st.drill_attempt_recorded);

        let after_reveal = store.get_drill(d1.id).unwrap().unwrap();
        assert_eq!(after_reveal.reps, 0);
        assert_eq!(after_reveal.lapses, 1);
        assert!(after_reveal.ease_factor < d1.ease_factor);

        // Playing the revealed move completes and schedules Auto-next without re-recording SRS.
        let t0 = Instant::now();
        let scheduled = st.submit_user_move(
            &store,
            &audio,
            crate::ui::board::PendingMove {
                from: Square::E2,
                to: Square::E4,
                promotion: None,
            },
            t0,
        );
        assert!(scheduled);
        assert!(st.drill_solved);
        assert!(!st.show_solution);

        let after_play = store.get_drill(d1.id).unwrap().unwrap();
        assert_eq!(after_play.reps, after_reveal.reps);
        assert_eq!(after_play.lapses, after_reveal.lapses);
        assert!((after_play.ease_factor - after_reveal.ease_factor).abs() < 1e-6);

        // Auto-next advances to drill 2 and resets all reveal flags.
        assert!(st.poll_auto_advance(t0 + Duration::from_millis(700)).is_none());
        assert_eq!(st.srs_index, 1);
        assert!(st.can_move_on_board());
        assert!(!st.show_solution);
        assert!(!st.drill_solved);
        assert!(!st.drill_attempt_recorded);
    }

    #[test]
    fn next_drill_after_show_solution_resets_reveal_state() {
        let store = Store::open_in_memory().unwrap();
        let (d1, d2) = seed_two_drills(&store);
        let mut st = DrillsViewState::new(&EngineSettings::default());
        st.drills = vec![d1, d2];
        st.sync_active_drill();

        st.reveal_solution(&store);
        assert!(st.show_solution);
        assert!(st.can_move_on_board());
        assert!(st.advance_next_srs_drill());
        assert_eq!(st.srs_index, 1);
        assert!(!st.show_solution);
        assert!(!st.drill_solved);
        assert!(!st.drill_failed_once);
        assert!(!st.drill_attempt_recorded);
        assert!(st.can_move_on_board());
    }
}
