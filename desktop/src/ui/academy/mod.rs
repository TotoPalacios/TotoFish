pub mod curriculum_tab;
pub mod endgame_tab;
pub mod guess_move_tab;
pub mod openings_tab;
pub mod tactics_tab;

use egui::{Color32, CornerRadius, Stroke, Ui};
use shakmaty::Square;

use crate::academy::compute_academy_overview;
use crate::academy::models::{AcademyOverview, CandidateScore};
use crate::academy::session::{FeedbackTone, SessionFeedback};
use crate::audio::AudioPlayer;
use crate::config::BoardTheme;
use crate::db::store::Store;
use crate::models::SparringMoveResult;
use crate::ui::board::{
    amber_arrow_color, blue_arrow_color, green_arrow_color, red_arrow_color,
    square_highlight_color, BoardArrow,
};
use crate::ui::pieces::PieceTextures;
use crate::ui::theme::{
    ACCENT_RED, AMBER, BG_BASE, BG_ELEVATED, BG_SURFACE, BORDER, BORDER_SUBTLE, GREEN, INFO_BLUE,
    TEXT_MUTED, TEXT_PRIMARY, TEXT_SECONDARY,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum AcademySubTab {
    #[default]
    Curriculum,
    Openings,
    GuessMove,
    EndgameLab,
    Tactics,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AcademyHotkey {
    Left,
    Right,
    Home,
    End,
    Flip,
    Hint,
    Rate(u8),
}

#[derive(Debug, Default)]
pub struct AcademyUiActions {
    // (game_id, checkpoint_ply, played_uci, played_san, fen_before, fen_after)
    pub evaluate_guess_candidate: Option<(String, usize, String, String, String, String)>,
    // (drill_id, fen, elo, full_strength)
    pub request_endgame_engine_move: Option<(String, String, u32, bool)>,
    // (context_key, fen)
    pub request_academy_hint: Option<(String, String)>,
    pub open_deep_dive_fen: Option<String>,
}

pub struct AcademyViewState {
    pub active_tab: AcademySubTab,
    pub overview: AcademyOverview,
    pub curriculum: curriculum_tab::CurriculumTabState,
    pub openings: openings_tab::OpeningsTabState,
    pub guess_move: guess_move_tab::GuessMoveTabState,
    pub endgame: endgame_tab::EndgameTabState,
    pub tactics: tactics_tab::TacticsTabState,
    pub initialized: bool,
}

impl Default for AcademyViewState {
    fn default() -> Self {
        Self {
            active_tab: AcademySubTab::Curriculum,
            overview: AcademyOverview::default(),
            curriculum: curriculum_tab::CurriculumTabState::default(),
            openings: openings_tab::OpeningsTabState::default(),
            guess_move: guess_move_tab::GuessMoveTabState::default(),
            endgame: endgame_tab::EndgameTabState::default(),
            tactics: tactics_tab::TacticsTabState::default(),
            initialized: false,
        }
    }
}

impl AcademyViewState {
    pub fn ensure_loaded(&mut self, store: &Store) {
        if self.initialized {
            return;
        }
        self.initialized = true;
        self.refresh_all(store);
    }

    pub fn refresh_all(&mut self, store: &Store) {
        self.curriculum.reload(store);
        self.openings.reload(store);
        self.guess_move.reload(store);
        self.endgame.reload(store);
        self.tactics.reload(store);
        self.overview = compute_academy_overview(store);
    }

    pub fn refresh_overview(&mut self, store: &Store) {
        self.overview = compute_academy_overview(store);
    }

    pub fn apply_guess_score(&mut self, store: &Store, game_id: &str, score: CandidateScore) {
        self.guess_move.apply_score(store, game_id, score);
        self.refresh_overview(store);
    }

    pub fn apply_endgame_reply(
        &mut self,
        store: &Store,
        audio: &AudioPlayer,
        drill_id: &str,
        res: Result<SparringMoveResult, String>,
    ) {
        self.endgame.apply_engine_reply(store, audio, drill_id, res);
        self.refresh_overview(store);
    }

    pub fn apply_hint_ready(&mut self, context_key: &str, res: Result<(String, String), String>) {
        if let Some(drill_id) = context_key.strip_prefix("endgame:") {
            self.endgame.apply_hint(drill_id, res);
        } else if let Some(puzzle_id) = context_key.strip_prefix("tactics:") {
            self.tactics.apply_hint(puzzle_id, res);
        }
    }

    pub fn handle_hotkey(&mut self, store: &Store, key: AcademyHotkey) {
        match self.active_tab {
            AcademySubTab::Curriculum => self.curriculum.handle_hotkey(key),
            AcademySubTab::Openings => {
                self.openings.handle_hotkey(store, key);
                self.refresh_overview(store);
            }
            AcademySubTab::GuessMove => self.guess_move.handle_hotkey(key),
            AcademySubTab::EndgameLab => self.endgame.handle_hotkey(key),
            AcademySubTab::Tactics => self.tactics.handle_hotkey(key),
        }
    }
}

pub fn render_academy_view(
    ui: &mut Ui,
    ctx: &egui::Context,
    store: &Store,
    pieces: &PieceTextures,
    audio: &AudioPlayer,
    board_theme: BoardTheme,
    engine_available: bool,
    state: &mut AcademyViewState,
) -> AcademyUiActions {
    state.ensure_loaded(store);
    let mut actions = AcademyUiActions::default();

    egui::Panel::top("academy_subnav")
        .exact_size(40.0)
        .frame(
            egui::Frame::new()
                .fill(BG_SURFACE)
                .stroke(Stroke::new(1.0, BORDER_SUBTLE))
                .inner_margin(egui::Margin::symmetric(12, 4)),
        )
        .show(ui, |ui| {
            ui.horizontal(|ui| {
                let ov = &state.overview;
                let tabs = [
                    (
                        AcademySubTab::Curriculum,
                        format!("Curriculum  {}/{}", ov.lessons_completed, ov.lessons_total),
                    ),
                    (
                        AcademySubTab::Openings,
                        format!("Openings  {} due", ov.openings_due),
                    ),
                    (
                        AcademySubTab::GuessMove,
                        format!(
                            "Master Games  {}/{}",
                            ov.master_games_completed, ov.master_games_total
                        ),
                    ),
                    (
                        AcademySubTab::EndgameLab,
                        format!("Endgame Lab  {}/{}", ov.endgames_solved, ov.endgames_total),
                    ),
                    (
                        AcademySubTab::Tactics,
                        format!("Tactics  {}", ov.tactics_rating),
                    ),
                ];

                for (tab, label) in tabs {
                    let active = state.active_tab == tab;
                    let text = egui::RichText::new(label)
                        .color(if active { TEXT_PRIMARY } else { TEXT_SECONDARY })
                        .strong()
                        .size(12.0);
                    let resp = ui.selectable_label(active, text);
                    if resp.clicked() {
                        state.active_tab = tab;
                        state.refresh_overview(store);
                    }
                    ui.add_space(6.0);
                }

                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    let (msg, col) = if engine_available {
                        ("Engine ready", GREEN)
                    } else {
                        ("No engine (fallback scoring)", AMBER)
                    };
                    ui.label(egui::RichText::new(msg).color(col).size(11.0));
                });
            });
        });

    let mut overview_dirty = false;
    egui::CentralPanel::default()
        .frame(egui::Frame::new().fill(BG_BASE).inner_margin(egui::Margin::same(0)))
        .show(ui, |ui| match state.active_tab {
            AcademySubTab::Curriculum => {
                if curriculum_tab::render_curriculum_tab(
                    ui,
                    store,
                    pieces,
                    audio,
                    board_theme,
                    &mut state.curriculum,
                ) {
                    overview_dirty = true;
                }
            }
            AcademySubTab::Openings => {
                if openings_tab::render_openings_tab(
                    ui,
                    store,
                    pieces,
                    audio,
                    board_theme,
                    &mut state.openings,
                ) {
                    overview_dirty = true;
                }
            }
            AcademySubTab::GuessMove => {
                let (dirty, sub) = guess_move_tab::render_guess_move_tab(
                    ui,
                    store,
                    pieces,
                    audio,
                    board_theme,
                    engine_available,
                    &mut state.guess_move,
                );
                if dirty {
                    overview_dirty = true;
                }
                if sub.evaluate_guess_candidate.is_some() {
                    actions.evaluate_guess_candidate = sub.evaluate_guess_candidate;
                }
                if sub.open_deep_dive_fen.is_some() {
                    actions.open_deep_dive_fen = sub.open_deep_dive_fen;
                }
            }
            AcademySubTab::EndgameLab => {
                let (dirty, sub) = endgame_tab::render_endgame_tab(
                    ui,
                    store,
                    pieces,
                    audio,
                    board_theme,
                    engine_available,
                    &mut state.endgame,
                );
                if dirty {
                    overview_dirty = true;
                }
                if sub.request_endgame_engine_move.is_some() {
                    actions.request_endgame_engine_move = sub.request_endgame_engine_move;
                }
                if sub.request_academy_hint.is_some() {
                    actions.request_academy_hint = sub.request_academy_hint;
                }
                if sub.open_deep_dive_fen.is_some() {
                    actions.open_deep_dive_fen = sub.open_deep_dive_fen;
                }
            }
            AcademySubTab::Tactics => {
                let (dirty, sub) = tactics_tab::render_tactics_tab(
                    ui,
                    ctx,
                    store,
                    pieces,
                    audio,
                    board_theme,
                    engine_available,
                    &mut state.tactics,
                );
                if dirty {
                    overview_dirty = true;
                }
                if sub.request_academy_hint.is_some() {
                    actions.request_academy_hint = sub.request_academy_hint;
                }
                if sub.open_deep_dive_fen.is_some() {
                    actions.open_deep_dive_fen = sub.open_deep_dive_fen;
                }
            }
        });

    if overview_dirty {
        state.refresh_overview(store);
    }
    actions
}

pub fn arrow_color_for(style: &str) -> Color32 {
    match style {
        "green" => green_arrow_color(),
        "blue" => blue_arrow_color(),
        "amber" => amber_arrow_color(),
        "red" => red_arrow_color(),
        _ => green_arrow_color(),
    }
}

pub fn arrows_from_specs(specs: &[(String, String, String)]) -> Vec<BoardArrow> {
    specs
        .iter()
        .filter_map(|(f, t, st)| {
            let from = Square::from_ascii(f.as_bytes()).ok()?;
            let to = Square::from_ascii(t.as_bytes()).ok()?;
            Some(BoardArrow {
                from,
                to,
                color: arrow_color_for(st),
            })
        })
        .collect()
}

pub fn highlights_from_specs(specs: &[(String, String)]) -> Vec<(Square, Color32)> {
    specs
        .iter()
        .filter_map(|(sq, st)| {
            let parsed = Square::from_ascii(sq.as_bytes()).ok()?;
            Some((parsed, square_highlight_color(st)))
        })
        .collect()
}

pub fn feedback_banner(ui: &mut Ui, fb: &SessionFeedback) {
    let (accent, bg) = match fb.tone {
        FeedbackTone::Good => (GREEN, Color32::from_rgba_unmultiplied(GREEN.r(), GREEN.g(), GREEN.b(), 26)),
        FeedbackTone::Warn => (AMBER, Color32::from_rgba_unmultiplied(AMBER.r(), AMBER.g(), AMBER.b(), 26)),
        FeedbackTone::Bad => (
            ACCENT_RED,
            Color32::from_rgba_unmultiplied(ACCENT_RED.r(), ACCENT_RED.g(), ACCENT_RED.b(), 26),
        ),
        FeedbackTone::Neutral => (BG_ELEVATED, BG_ELEVATED),
    };
    let border = if matches!(fb.tone, FeedbackTone::Neutral) {
        BORDER
    } else {
        accent
    };
    egui::Frame::new()
        .fill(bg)
        .stroke(Stroke::new(1.0, border))
        .corner_radius(CornerRadius::same(6))
        .inner_margin(egui::Margin::symmetric(10, 8))
        .show(ui, |ui| {
            let text_col = if matches!(fb.tone, FeedbackTone::Neutral) {
                TEXT_PRIMARY
            } else {
                accent
            };
            ui.label(egui::RichText::new(&fb.text).color(text_col).size(12.0));
        });
}

pub fn progress_bar_compact(ui: &mut Ui, fraction: f32, label: &str) {
    let clamped = fraction.clamp(0.0, 1.0);
    let desired = egui::vec2(ui.available_width(), 16.0);
    let (rect, _) = ui.allocate_exact_size(desired, egui::Sense::hover());
    ui.painter()
        .rect_filled(rect, CornerRadius::same(4), BG_ELEVATED);
    if clamped > 0.0 {
        let mut fill = rect;
        fill.set_width(rect.width() * clamped);
        ui.painter()
            .rect_filled(fill, CornerRadius::same(4), INFO_BLUE);
    }
    ui.painter().text(
        rect.center(),
        egui::Align2::CENTER_CENTER,
        label,
        egui::FontId::proportional(10.5),
        TEXT_PRIMARY,
    );
    let _ = TEXT_MUTED;
}
