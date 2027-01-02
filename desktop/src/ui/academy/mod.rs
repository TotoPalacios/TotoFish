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
use crate::ui::theme::{palette, studio_underline_tabs};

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
    let p = palette(ctx);

    egui::Panel::top("academy_subnav")
        .exact_size(40.0)
        .frame(
            egui::Frame::new()
                .fill(p.bg_surface)
                .stroke(Stroke::NONE)
                .inner_margin(egui::Margin::symmetric(14, 8)),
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

                if let Some(next_tab) =
                    studio_underline_tabs(ui, "academy_subnav_tabs", &tabs, state.active_tab, p)
                {
                    state.active_tab = next_tab;
                    state.refresh_overview(store);
                }

                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    let (msg, col) = if engine_available {
                        ("Engine ready", p.green)
                    } else {
                        ("No engine (fallback scoring)", p.amber)
                    };
                    ui.label(egui::RichText::new(msg).color(col).size(11.0));
                });
            });
        });

    let mut overview_dirty = false;
    egui::CentralPanel::default()
        .frame(egui::Frame::new().fill(p.bg_base).inner_margin(egui::Margin::same(0)))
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
            Some(BoardArrow::new(from, to, arrow_color_for(st)))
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
    let p = palette(ui.ctx());
    let (accent, bg) = match fb.tone {
        FeedbackTone::Good => (p.green, Color32::from_rgba_unmultiplied(p.green.r(), p.green.g(), p.green.b(), 26)),
        FeedbackTone::Warn => (p.amber, Color32::from_rgba_unmultiplied(p.amber.r(), p.amber.g(), p.amber.b(), 26)),
        FeedbackTone::Bad => (
            p.accent,
            Color32::from_rgba_unmultiplied(p.accent.r(), p.accent.g(), p.accent.b(), 26),
        ),
        FeedbackTone::Neutral => (p.bg_nested, p.bg_nested),
    };
    egui::Frame::new()
        .fill(bg)
        .stroke(Stroke::NONE)
        .corner_radius(CornerRadius::same(8))
        .inner_margin(egui::Margin::symmetric(10, 8))
        .show(ui, |ui| {
            let text_col = if matches!(fb.tone, FeedbackTone::Neutral) {
                p.text_primary
            } else {
                accent
            };
            ui.label(egui::RichText::new(&fb.text).color(text_col).size(12.0));
        });
}

pub fn progress_bar_compact(ui: &mut Ui, fraction: f32, label: &str) {
    let p = palette(ui.ctx());
    let clamped = fraction.clamp(0.0, 1.0);
    let desired = egui::vec2(ui.available_width(), 16.0);
    let (rect, _) = ui.allocate_exact_size(desired, egui::Sense::hover());
    let anim_f = ui
        .ctx()
        .animate_value_with_time(
            egui::Id::unique(("acad_prog", ui.next_auto_id())),
            clamped,
            0.24,
        )
        .clamp(0.0, 1.0);
    ui.painter()
        .rect_filled(rect, CornerRadius::same(4), p.track);
    if anim_f > 0.004 {
        let mut fill = rect;
        fill.set_width(rect.width() * anim_f);
        ui.painter()
            .rect_filled(fill, CornerRadius::same(4), p.info_blue);
    }
    ui.painter().text(
        rect.center(),
        egui::Align2::CENTER_CENTER,
        label,
        egui::FontId::proportional(10.5),
        p.text_primary,
    );
}
