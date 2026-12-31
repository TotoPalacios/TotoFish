use std::collections::HashMap;
use std::time::{Duration, Instant};

use egui::{CornerRadius, Stroke, Ui};
use shakmaty::{Color, Position};

use crate::academy::models::{TacticMotif, TacticsPuzzle, TacticsPuzzleStat, TimedDrillRun};
use crate::academy::session::{
    AcademyBoardSession, FeedbackTone, MoveResolution, SessionFeedback, TimedDrillSession,
    TrainingMode,
};
use crate::academy::tactics::{build_puzzle_queue, tactics_puzzles, update_tactics_rating};
use crate::audio::{AudioPlayer, SoundKind};
use crate::chess_util::{parse_fen, split_uci};
use crate::config::BoardTheme;
use crate::db::store::Store;
use crate::ui::academy::{arrow_color_for, feedback_banner, AcademyHotkey, AcademyUiActions};
use crate::ui::board::{render_board_stage, BoardArrow, BoardInteraction, BoardProps, PlayerStrip};
use crate::ui::pieces::PieceTextures;
use crate::ui::theme::{
    ACCENT_RED, AMBER, BG_BASE, BG_ELEVATED, BG_SURFACE, BORDER, BORDER_SUBTLE, GREEN, INFO_BLUE,
    TEXT_MUTED, TEXT_PRIMARY, TEXT_SECONDARY,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum TacticsSubMode {
    #[default]
    Standard,
    Timed,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum TimedPreset {
    #[default]
    Min3,
    Min5,
    Puzzles10,
}

pub struct TacticsTabState {
    pub sub_mode: TacticsSubMode,
    pub motif_filter: Option<TacticMotif>,
    pub rating: i32,
    pub stats: HashMap<String, TacticsPuzzleStat>,
    pub recent_runs: Vec<TimedDrillRun>,
    pub queue: Vec<usize>,
    pub queue_pos: usize,
    pub session: Option<AcademyBoardSession>,
    pub board: BoardInteraction,
    pub show_solution_text: bool,
    pub rated_this_puzzle: bool,
    pub auto_next: bool,
    pending_auto_next_at: Option<Instant>,

    pub timed_preset: TimedPreset,
    pub timed: Option<TimedDrillSession>,
    pub timed_saved: bool,
}

impl Default for TacticsTabState {
    fn default() -> Self {
        let mut st = Self {
            sub_mode: TacticsSubMode::Standard,
            motif_filter: None,
            rating: 1200,
            stats: HashMap::new(),
            recent_runs: Vec::new(),
            queue: Vec::new(),
            queue_pos: 0,
            session: None,
            board: BoardInteraction::default(),
            show_solution_text: false,
            rated_this_puzzle: false,
            auto_next: false,
            pending_auto_next_at: None,
            timed_preset: TimedPreset::Min3,
            timed: None,
            timed_saved: false,
        };
        st.rebuild_queue();
        st
    }
}

impl TacticsTabState {
    pub fn set_auto_next(&mut self, enabled: bool) {
        self.auto_next = enabled;
        if !enabled {
            self.pending_auto_next_at = None;
        }
    }

    pub fn schedule_auto_next(&mut self, now: Instant) {
        if self.auto_next && self.sub_mode == TacticsSubMode::Standard {
            self.pending_auto_next_at = Some(now + Duration::from_millis(850));
        }
    }

    pub fn poll_auto_next(&mut self, now: Instant) -> Option<Duration> {
        let at = self.pending_auto_next_at?;
        if !self.auto_next || self.sub_mode != TacticsSubMode::Standard {
            self.pending_auto_next_at = None;
            return None;
        }
        if now >= at {
            self.pending_auto_next_at = None;
            self.advance_puzzle();
            None
        } else {
            Some(
                at.saturating_duration_since(now)
                    .min(Duration::from_millis(80)),
            )
        }
    }

    pub fn reload(&mut self, store: &Store) {
        self.rating = store.get_academy_tactics_rating().unwrap_or(1200);
        self.stats = store.list_tactics_stats().unwrap_or_default();
        self.recent_runs = store.list_timed_drill_runs(10).unwrap_or_default();
        self.rebuild_queue();
    }

    pub fn rebuild_queue(&mut self) {
        self.queue = build_puzzle_queue(self.motif_filter, &self.stats);
        self.queue_pos = 0;
        self.load_active_puzzle();
    }

    fn current_puzzle(&self) -> Option<&'static TacticsPuzzle> {
        let idx = *self.queue.get(self.queue_pos)?;
        tactics_puzzles().get(idx)
    }

    fn load_active_puzzle(&mut self) {
        self.board.clear_annotations();
        self.show_solution_text = false;
        self.rated_this_puzzle = false;
        self.pending_auto_next_at = None;
        let Some(p) = self.current_puzzle() else {
            self.session = None;
            return;
        };
        let orient = parse_fen(&p.fen)
            .map(|pos| pos.turn())
            .unwrap_or(Color::White);
        let first = p.solution_pv.first().cloned().unwrap_or_default();
        let sess = AcademyBoardSession::load_exercise(
            TrainingMode::TacticsPuzzle,
            &p.fen,
            orient,
            &[first],
            &p.solution_pv,
            Some(&p.prompt),
        );
        self.session = Some(sess);
    }

    fn advance_puzzle(&mut self) {
        self.pending_auto_next_at = None;
        if self.queue.is_empty() {
            return;
        }
        self.queue_pos = (self.queue_pos + 1) % self.queue.len();
        self.load_active_puzzle();
    }

    fn start_timed_run(&mut self) {
        self.rebuild_queue();
        let (dur, limit) = match self.timed_preset {
            TimedPreset::Min3 => (180, None),
            TimedPreset::Min5 => (300, None),
            TimedPreset::Puzzles10 => (600, Some(10)),
        };
        self.timed = Some(TimedDrillSession::start(dur, 3, limit, self.queue.len()));
        self.timed_saved = false;
        self.load_active_puzzle();
    }

    fn finalize_timed_if_needed(&mut self, store: &Store) -> bool {
        let Some(ref mut td) = self.timed else {
            return false;
        };
        td.check_timeout();
        if td.finished && !self.timed_saved {
            self.timed_saved = true;
            let motif_key = self
                .motif_filter
                .map(|m| m.as_str().to_string())
                .unwrap_or_else(|| "all".to_string());
            let _ = store.save_timed_drill_run(
                &motif_key,
                td.duration_sec,
                td.solved,
                td.failed,
                self.rating,
            );
            self.recent_runs = store.list_timed_drill_runs(10).unwrap_or_default();
            return true;
        }
        false
    }

    pub fn apply_hint(&mut self, puzzle_id: &str, res: Result<(String, String), String>) {
        let Some(p) = self.current_puzzle() else { return };
        if p.id != puzzle_id {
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
        let Some(ref mut sess) = self.session else { return };
        match key {
            AcademyHotkey::Flip => sess.orientation = !sess.orientation,
            AcademyHotkey::Hint => {
                let _ = sess.reveal_hint();
            }
            _ => {}
        }
    }
}

pub fn render_tactics_tab(
    ui: &mut Ui,
    ctx: &egui::Context,
    store: &Store,
    pieces: &PieceTextures,
    audio: &AudioPlayer,
    board_theme: BoardTheme,
    engine_available: bool,
    st: &mut TacticsTabState,
) -> (bool, AcademyUiActions) {
    let mut dirty = false;
    let mut actions = AcademyUiActions::default();

    if let Some(wait) = st.poll_auto_next(Instant::now()) {
        ctx.request_repaint_after(wait);
    }

    if st.timed.as_ref().map(|t| t.active).unwrap_or(false) {
        ctx.request_repaint_after(Duration::from_millis(200));
        if st.finalize_timed_if_needed(store) {
            dirty = true;
        }
    }

    egui::Panel::left("academy_tactics_sidebar")
        .resizable(true)
        .default_size(270.0)
        .min_size(210.0)
        .max_size(350.0)
        .frame(
            egui::Frame::new()
                .fill(BG_SURFACE)
                .stroke(Stroke::new(1.0, BORDER_SUBTLE))
                .inner_margin(egui::Margin::same(10)),
        )
        .show(ui, |ui| {
            ui.label(
                egui::RichText::new("TACTICS & CALCULATION")
                    .color(TEXT_MUTED)
                    .size(10.5)
                    .strong(),
            );
            ui.add_space(6.0);
            ui.horizontal(|ui| {
                ui.selectable_value(&mut st.sub_mode, TacticsSubMode::Standard, "Standard");
                ui.selectable_value(&mut st.sub_mode, TacticsSubMode::Timed, "Timed Drill");
            });
            ui.add_space(6.0);

            let prev_motif = st.motif_filter;
            ui.horizontal_wrapped(|ui| {
                if ui.selectable_label(st.motif_filter.is_none(), "All").clicked() {
                    st.motif_filter = None;
                }
                for m in TacticMotif::ALL {
                    if ui
                        .selectable_label(st.motif_filter == Some(m), m.label())
                        .clicked()
                    {
                        st.motif_filter = Some(m);
                    }
                }
            });
            if st.motif_filter != prev_motif {
                st.rebuild_queue();
            }

            ui.separator();
            let solved_total = st.stats.values().filter(|s| s.solved > 0).count();
            let attempts_sum: usize = st.stats.values().map(|s| s.attempts).sum();
            let solved_sum: usize = st.stats.values().map(|s| s.solved).sum();
            let acc = if attempts_sum > 0 {
                (solved_sum as f64 / attempts_sum as f64) * 100.0
            } else {
                0.0
            };
            egui::Frame::new()
                .fill(BG_ELEVATED)
                .corner_radius(CornerRadius::same(6))
                .inner_margin(egui::Margin::same(8))
                .show(ui, |ui| {
                    ui.label(
                        egui::RichText::new(format!("Rating: {}", st.rating))
                            .color(INFO_BLUE)
                            .size(15.0)
                            .strong()
                            .monospace(),
                    );
                    ui.label(
                        egui::RichText::new(format!(
                            "Solved: {}/{}  |  Accuracy: {:.0}%",
                            solved_total,
                            tactics_puzzles().len(),
                            acc
                        ))
                        .color(TEXT_SECONDARY)
                        .size(11.0),
                    );
                });

            if st.sub_mode == TacticsSubMode::Timed {
                ui.add_space(8.0);
                ui.label(egui::RichText::new("Preset").color(TEXT_MUTED).size(10.5).strong());
                ui.horizontal_wrapped(|ui| {
                    ui.selectable_value(&mut st.timed_preset, TimedPreset::Min3, "3 min");
                    ui.selectable_value(&mut st.timed_preset, TimedPreset::Min5, "5 min");
                    ui.selectable_value(&mut st.timed_preset, TimedPreset::Puzzles10, "10 puzzles");
                });
                let active = st.timed.as_ref().map(|t| t.active).unwrap_or(false);
                if active {
                    if ui.button("Stop Run").clicked() {
                        if let Some(ref mut td) = st.timed {
                            td.active = false;
                            td.finished = true;
                        }
                        if st.finalize_timed_if_needed(store) {
                            dirty = true;
                        }
                    }
                } else if ui.button("Start Timed Run").clicked() {
                    st.start_timed_run();
                }

                ui.add_space(10.0);
                ui.label(egui::RichText::new("RECENT RUNS").color(TEXT_MUTED).size(10.5).strong());
                egui::ScrollArea::vertical()
                    .id_salt("timed_runs_list")
                    .show(ui, |ui| {
                        if st.recent_runs.is_empty() {
                            ui.label(
                                egui::RichText::new("No timed runs yet.")
                                    .color(TEXT_MUTED)
                                    .size(11.0),
                            );
                        }
                        for run in &st.recent_runs {
                            ui.label(
                                egui::RichText::new(format!(
                                    "{} | {}/{} | {}s | {}",
                                    run.motif,
                                    run.solved,
                                    run.solved + run.failed,
                                    run.duration_sec,
                                    run.rating_after
                                ))
                                .monospace()
                                .color(TEXT_SECONDARY)
                                .size(10.5),
                            );
                        }
                    });
            }
        });

    let Some(puzzle) = st.current_puzzle() else {
        return (dirty, actions);
    };

    egui::Panel::right("academy_tactics_panel")
        .resizable(true)
        .default_size(390.0)
        .min_size(300.0)
        .max_size(540.0)
        .frame(
            egui::Frame::new()
                .fill(BG_SURFACE)
                .stroke(Stroke::new(1.0, BORDER))
                .inner_margin(egui::Margin::same(12)),
        )
        .show(ui, |ui| {
            if st.sub_mode == TacticsSubMode::Timed {
                if let Some(ref td) = st.timed {
                    let rem = td.remaining_sec().ceil() as u32;
                    let mm = rem / 60;
                    let ss = rem % 60;
                    egui::Frame::new()
                        .fill(BG_ELEVATED)
                        .stroke(Stroke::new(
                            1.0,
                            if td.strikes >= 2 { ACCENT_RED } else { INFO_BLUE },
                        ))
                        .corner_radius(CornerRadius::same(6))
                        .inner_margin(egui::Margin::same(8))
                        .show(ui, |ui| {
                            ui.horizontal(|ui| {
                                ui.label(
                                    egui::RichText::new(format!("{:02}:{:02}", mm, ss))
                                        .color(if rem <= 20 { ACCENT_RED } else { TEXT_PRIMARY })
                                        .size(16.0)
                                        .strong()
                                        .monospace(),
                                );
                                ui.label(
                                    egui::RichText::new(format!(
                                        "Solved: {}  |  Streak: {}  |  Strikes: {}/{}",
                                        td.solved, td.streak, td.strikes, td.max_strikes
                                    ))
                                    .color(TEXT_SECONDARY)
                                    .size(11.5),
                                );
                            });
                            if td.finished {
                                ui.label(
                                    egui::RichText::new(format!(
                                        "Run complete! Best streak: {}  |  Rate: {:.1}/min",
                                        td.best_streak,
                                        td.puzzles_per_min()
                                    ))
                                    .color(AMBER)
                                    .strong()
                                    .size(12.0),
                                );
                            }
                        });
                    ui.add_space(8.0);
                }
            }

            ui.label(
                egui::RichText::new(format!("{}  |  Rated {}", puzzle.motif.label(), puzzle.rating))
                    .color(INFO_BLUE)
                    .size(11.0)
                    .strong(),
            );
            ui.label(
                egui::RichText::new(&puzzle.title)
                    .color(TEXT_PRIMARY)
                    .size(16.0)
                    .strong(),
            );
            ui.add_space(6.0);

            let mut do_advance = false;
            let mut toggled_auto: Option<bool> = None;
            let cur_auto_next = st.auto_next;
            if let Some(ref mut sess) = st.session {
                if let Some(ref fb) = sess.feedback {
                    feedback_banner(ui, fb);
                    ui.add_space(8.0);
                }

                if st.show_solution_text || sess.solved {
                    ui.label(
                        egui::RichText::new(&puzzle.explanation)
                            .color(GREEN)
                            .size(12.0),
                    );
                    ui.add_space(6.0);
                }

                ui.horizontal_wrapped(|ui| {
                    if ui.button("Hint").clicked() {
                        if sess.reveal_hint().is_none() && engine_available {
                            actions.request_academy_hint = Some((
                                format!("tactics:{}", puzzle.id),
                                sess.current_fen.clone(),
                            ));
                        }
                    }
                    if ui.button("Show Solution").clicked() {
                        let _ = sess.reveal_solution();
                        st.show_solution_text = true;
                        sess.solved = true;
                        if !st.rated_this_puzzle && st.sub_mode == TacticsSubMode::Standard {
                            st.rated_this_puzzle = true;
                            let new_r = update_tactics_rating(st.rating, puzzle.rating, false);
                            st.rating = new_r;
                            let _ = store.set_academy_tactics_rating(new_r);
                            let _ = store.record_tactics_attempt(&puzzle.id, false, sess.elapsed_ms());
                            st.stats = store.list_tactics_stats().unwrap_or_default();
                            dirty = true;
                        }
                    }
                    if ui.button("Next Puzzle").clicked() {
                        do_advance = true;
                    }
                    let mut auto_n = cur_auto_next;
                    if ui
                        .checkbox(&mut auto_n, "Auto-next")
                        .on_hover_text("Automatically advance to the next puzzle after solving")
                        .changed()
                    {
                        toggled_auto = Some(auto_n);
                    }
                    if ui.button("Open in Deep Dive").clicked() {
                        actions.open_deep_dive_fen = Some(sess.current_fen.clone());
                    }
                });
            }
            if let Some(enabled) = toggled_auto {
                st.set_auto_next(enabled);
            }
            if do_advance {
                st.advance_puzzle();
            }
        });

    egui::CentralPanel::default()
        .frame(egui::Frame::new().fill(BG_BASE).inner_margin(egui::Margin::same(14)))
        .show(ui, |ui| {
            let timed_blocked = st.sub_mode == TacticsSubMode::Timed
                && !st.timed.as_ref().map(|t| t.active).unwrap_or(false);
            enum MoveOutcome {
                Solved(bool, u64),
                Wrong(u64),
            }
            let move_outcome = {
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
                    id_salt: "academy_tactics_board",
                    fen: &sess.current_fen,
                    orientation: sess.orientation,
                    theme: board_theme,
                    last_move: sess.last_move(),
                    highlights: &highlights,
                    arrows: &arrows,
                    eval_cp: None,
                    eval_mate: None,
                    show_eval_bar: false,
                    grade_badge: None,
                    white_player: PlayerStrip {
                        name: "White",
                        elo: None,
                        clock: None,
                        accuracy: None,
                        color: Color::White,
                    },
                    black_player: PlayerStrip {
                        name: "Black",
                        elo: None,
                        clock: None,
                        accuracy: None,
                        color: Color::Black,
                    },
                    can_move: !timed_blocked && sess.can_move_pieces(),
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
                    match sess.submit_move(pm.from, pm.to, pm.promotion) {
                        MoveResolution::StepSolved { first_try, .. } => {
                            audio.play(SoundKind::Correct);
                            Some(MoveOutcome::Solved(first_try, sess.elapsed_ms()))
                        }
                        MoveResolution::StepProgress { played_san, .. } => {
                            audio.play_san(Some(&played_san));
                            None
                        }
                        MoveResolution::WrongMove { .. } => {
                            audio.play(SoundKind::Wrong);
                            Some(MoveOutcome::Wrong(sess.elapsed_ms()))
                        }
                        _ => None,
                    }
                } else {
                    None
                }
            };

            match move_outcome {
                Some(MoveOutcome::Solved(first_try, elapsed)) => {
                    let _ = store.record_tactics_attempt(&puzzle.id, first_try, elapsed);
                    st.stats = store.list_tactics_stats().unwrap_or_default();
                    if !st.rated_this_puzzle {
                        st.rated_this_puzzle = true;
                        let new_r = update_tactics_rating(st.rating, puzzle.rating, first_try);
                        st.rating = new_r;
                        let _ = store.set_academy_tactics_rating(new_r);
                    }
                    if st.sub_mode == TacticsSubMode::Timed {
                        if let Some(ref mut td) = st.timed {
                            td.record_result(true);
                        }
                        if !st.finalize_timed_if_needed(store) {
                            st.advance_puzzle();
                        }
                    } else {
                        st.schedule_auto_next(Instant::now());
                        if st.pending_auto_next_at.is_some() {
                            ctx.request_repaint_after(Duration::from_millis(80));
                        }
                    }
                    dirty = true;
                }
                Some(MoveOutcome::Wrong(elapsed)) => {
                    if st.sub_mode == TacticsSubMode::Timed {
                        if let Some(ref mut td) = st.timed {
                            td.record_result(false);
                        }
                        if !st.finalize_timed_if_needed(store) {
                            st.advance_puzzle();
                        }
                        dirty = true;
                    } else if !st.rated_this_puzzle {
                        st.rated_this_puzzle = true;
                        let new_r = update_tactics_rating(st.rating, puzzle.rating, false);
                        st.rating = new_r;
                        let _ = store.set_academy_tactics_rating(new_r);
                        let _ = store.record_tactics_attempt(&puzzle.id, false, elapsed);
                        st.stats = store.list_tactics_stats().unwrap_or_default();
                        dirty = true;
                    }
                }
                None => {}
            }
        });

    (dirty, actions)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tactics_auto_next_advances_cancels_and_avoids_double_advance() {
        let mut st = TacticsTabState::default();
        assert!(st.queue.len() >= 2);
        assert_eq!(st.queue_pos, 0);

        let t0 = Instant::now();
        // When off, scheduling is a no-op
        st.schedule_auto_next(t0);
        assert!(st.pending_auto_next_at.is_none());

        // Turn on, schedule, verify wait before deadline and advance at deadline
        st.set_auto_next(true);
        st.schedule_auto_next(t0);
        assert!(st.poll_auto_next(t0 + Duration::from_millis(200)).is_some());
        assert_eq!(st.queue_pos, 0);

        assert!(st.poll_auto_next(t0 + Duration::from_millis(900)).is_none());
        assert_eq!(st.queue_pos, 1);

        // Toggling off cancels any pending timer
        st.schedule_auto_next(t0);
        st.set_auto_next(false);
        assert!(st.pending_auto_next_at.is_none());

        // Manual advance clears pending timer so it never double-advances
        st.set_auto_next(true);
        st.schedule_auto_next(t0);
        st.advance_puzzle();
        assert_eq!(st.queue_pos, 2 % st.queue.len());
        assert!(st.pending_auto_next_at.is_none());
    }
}
