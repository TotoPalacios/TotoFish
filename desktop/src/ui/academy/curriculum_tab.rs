use std::collections::{HashMap, HashSet};

use egui::{CornerRadius, Stroke, Ui};
use shakmaty::Color;

use crate::academy::curriculum::curriculum_lessons;
use crate::academy::models::{
    color_from_str, CurriculumTier, Lesson, LessonProgress, LessonStep, LessonStepKind,
};
use crate::academy::session::{AcademyBoardSession, MoveResolution, TrainingMode};
use crate::audio::{AudioPlayer, SoundKind};
use crate::config::BoardTheme;
use crate::db::store::Store;
use crate::ui::academy::{
    arrow_color_for, feedback_banner, highlights_from_specs, progress_bar_compact, AcademyHotkey,
};
use crate::ui::board::{render_board_stage, BoardArrow, BoardInteraction, BoardProps, PlayerStrip};
use crate::ui::pieces::PieceTextures;
use crate::ui::theme::{
    ACCENT_RED, BG_BASE, BG_ELEVATED, BG_SURFACE, BORDER, BORDER_SUBTLE, GREEN, INFO_BLUE,
    TEXT_MUTED, TEXT_PRIMARY, TEXT_SECONDARY,
};

pub struct CurriculumTabState {
    pub progress: HashMap<String, LessonProgress>,
    pub selected_lesson_idx: usize,
    pub selected_step_idx: usize,
    pub completed_step_ids: HashSet<String>,
    pub session: Option<AcademyBoardSession>,
    pub board: BoardInteraction,
}

impl Default for CurriculumTabState {
    fn default() -> Self {
        let mut st = Self {
            progress: HashMap::new(),
            selected_lesson_idx: 0,
            selected_step_idx: 0,
            completed_step_ids: HashSet::new(),
            session: None,
            board: BoardInteraction::default(),
        };
        st.load_active_step();
        st
    }
}

impl CurriculumTabState {
    pub fn reload(&mut self, store: &Store) {
        self.progress = store.list_lesson_progress().unwrap_or_default();
        for lesson in curriculum_lessons() {
            if self
                .progress
                .get(&lesson.id)
                .map(|p| p.completed)
                .unwrap_or(false)
            {
                for step in &lesson.steps {
                    self.completed_step_ids.insert(step.id.clone());
                }
            }
        }
        if self.session.is_none() {
            self.load_active_step();
        }
    }

    pub fn select_lesson(&mut self, idx: usize) {
        let lessons = curriculum_lessons();
        if idx >= lessons.len() {
            return;
        }
        self.selected_lesson_idx = idx;
        self.selected_step_idx = 0;
        self.load_active_step();
    }

    pub fn select_step(&mut self, step_idx: usize) {
        let lessons = curriculum_lessons();
        if let Some(lesson) = lessons.get(self.selected_lesson_idx) {
            if step_idx < lesson.steps.len() {
                self.selected_step_idx = step_idx;
                self.load_active_step();
            }
        }
    }

    fn active_lesson_and_step(&self) -> Option<(&'static Lesson, &'static LessonStep)> {
        let lesson = curriculum_lessons().get(self.selected_lesson_idx)?;
        let step = lesson.steps.get(self.selected_step_idx)?;
        Some((lesson, step))
    }

    fn load_active_step(&mut self) {
        self.board.clear_annotations();
        let Some((_, step)) = self.active_lesson_and_step() else {
            self.session = None;
            return;
        };
        let orient = color_from_str(&step.side_to_play);
        let mut session = match step.kind {
            LessonStepKind::Walkthrough => {
                AcademyBoardSession::load_walkthrough(&step.fen, &step.side_to_play, &step.walkthrough_uci)
            }
            LessonStepKind::Exercise => AcademyBoardSession::load_exercise(
                TrainingMode::Exercise,
                &step.fen,
                orient,
                &step.accepted_first_moves,
                &step.follow_up_pv,
                step.prompt.as_deref(),
            ),
        };
        session.set_annotations(&step.annotation.arrows, &step.annotation.highlights);
        self.session = Some(session);
    }

    fn mark_step_done(&mut self, store: &Store, lesson: &Lesson, step_id: &str) {
        self.completed_step_ids.insert(step_id.to_string());
        let done_count = lesson
            .steps
            .iter()
            .filter(|s| self.completed_step_ids.contains(&s.id))
            .count();
        let prev = self.progress.get(&lesson.id);
        let prev_done = prev.map(|p| p.completed_steps).unwrap_or(0);
        let merged_done = done_count.max(prev_done).min(lesson.steps.len());
        let completed = merged_done >= lesson.steps.len() || prev.map(|p| p.completed).unwrap_or(false);
        let acc = (merged_done as f64 / lesson.steps.len().max(1) as f64) * 100.0;
        let rec = LessonProgress {
            lesson_id: lesson.id.clone(),
            completed_steps: merged_done,
            total_steps: lesson.steps.len(),
            completed,
            best_accuracy: acc.max(prev.map(|p| p.best_accuracy).unwrap_or(0.0)),
            updated_at: String::new(),
        };
        let _ = store.upsert_lesson_progress(&rec);
        self.progress.insert(lesson.id.clone(), rec);
    }

    pub fn handle_hotkey(&mut self, key: AcademyHotkey) {
        let Some(ref mut s) = self.session else { return };
        match key {
            AcademyHotkey::Left => s.step_prev(),
            AcademyHotkey::Right => s.step_next(),
            AcademyHotkey::Home => s.step_first(),
            AcademyHotkey::End => s.step_last(),
            AcademyHotkey::Flip => s.orientation = !s.orientation,
            AcademyHotkey::Hint => {
                let _ = s.reveal_hint();
            }
            AcademyHotkey::Rate(_) => {}
        }
    }
}

pub fn render_curriculum_tab(
    ui: &mut Ui,
    store: &Store,
    pieces: &PieceTextures,
    audio: &AudioPlayer,
    board_theme: BoardTheme,
    st: &mut CurriculumTabState,
) -> bool {
    let lessons = curriculum_lessons();
    let mut dirty = false;

    egui::Panel::left("academy_curriculum_sidebar")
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
                egui::RichText::new("STRUCTURED CURRICULUM")
                    .color(TEXT_MUTED)
                    .size(10.5)
                    .strong(),
            );
            ui.add_space(6.0);

            let mut pick_idx = None;
            egui::ScrollArea::vertical()
                .id_salt("curriculum_syllabus")
                .show(ui, |ui| {
                    for tier in CurriculumTier::ALL {
                        let tier_items: Vec<(usize, &Lesson)> = lessons
                            .iter()
                            .enumerate()
                            .filter(|(_, l)| l.tier == tier)
                            .collect();
                        let tier_done = tier_items
                            .iter()
                            .filter(|(_, l)| {
                                st.progress.get(&l.id).map(|p| p.completed).unwrap_or(false)
                            })
                            .count();
                        ui.label(
                            egui::RichText::new(tier.short_label())
                                .color(TEXT_SECONDARY)
                                .size(11.5)
                                .strong(),
                        );
                        progress_bar_compact(
                            ui,
                            tier_done as f32 / tier_items.len().max(1) as f32,
                            &format!("{}/{}", tier_done, tier_items.len()),
                        );
                        ui.add_space(4.0);

                        for (idx, lesson) in tier_items {
                            let active = st.selected_lesson_idx == idx;
                            let done = st
                                .progress
                                .get(&lesson.id)
                                .map(|p| p.completed)
                                .unwrap_or(false);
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
                                    let mark = if done { "[x]" } else { "[ ]" };
                                    let title = format!("{} {}. {}", mark, lesson.order, lesson.title);
                                    if ui
                                        .add(
                                            egui::Button::new(
                                                egui::RichText::new(title)
                                                    .color(if done { GREEN } else { TEXT_PRIMARY })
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
                                        egui::RichText::new(&lesson.subtitle)
                                            .color(TEXT_MUTED)
                                            .size(10.5),
                                    );
                                });
                            ui.add_space(4.0);
                        }
                        ui.add_space(8.0);
                    }
                });

            if let Some(idx) = pick_idx {
                st.select_lesson(idx);
            }
        });

    let Some(lesson) = lessons.get(st.selected_lesson_idx) else {
        return false;
    };
    let Some(step) = lesson.steps.get(st.selected_step_idx) else {
        return false;
    };

    egui::Panel::right("academy_curriculum_panel")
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
                .id_salt("curriculum_detail")
                .show(ui, |ui| {
                    ui.label(
                        egui::RichText::new(lesson.tier.label())
                            .color(INFO_BLUE)
                            .size(11.0)
                            .strong(),
                    );
                    ui.label(
                        egui::RichText::new(&lesson.title)
                            .color(TEXT_PRIMARY)
                            .size(16.0)
                            .strong(),
                    );
                    ui.label(
                        egui::RichText::new(&lesson.subtitle)
                            .color(TEXT_SECONDARY)
                            .size(12.0),
                    );
                    ui.add_space(8.0);

                    egui::Frame::new()
                        .fill(BG_ELEVATED)
                        .stroke(Stroke::new(1.0, BORDER_SUBTLE))
                        .corner_radius(CornerRadius::same(6))
                        .inner_margin(egui::Margin::same(10))
                        .show(ui, |ui| {
                            ui.label(
                                egui::RichText::new(&lesson.theory_summary)
                                    .color(TEXT_PRIMARY)
                                    .size(12.0),
                            );
                            ui.add_space(6.0);
                            for t in &lesson.takeaways {
                                ui.label(
                                    egui::RichText::new(format!("- {}", t))
                                        .color(TEXT_SECONDARY)
                                        .size(11.5),
                                );
                            }
                        });

                    ui.add_space(10.0);
                    let mut next_step_pick = None;
                    ui.horizontal_wrapped(|ui| {
                        for (i, s) in lesson.steps.iter().enumerate() {
                            let tag = match s.kind {
                                LessonStepKind::Walkthrough => "Walkthrough",
                                LessonStepKind::Exercise => "Exercise",
                            };
                            let done = st.completed_step_ids.contains(&s.id);
                            let lbl = format!(
                                "{}{}. {}",
                                if done { "[x] " } else { "" },
                                i + 1,
                                tag
                            );
                            if ui.selectable_label(st.selected_step_idx == i, lbl).clicked() {
                                next_step_pick = Some(i);
                            }
                        }
                    });
                    if let Some(i) = next_step_pick {
                        st.select_step(i);
                        return;
                    }

                    ui.separator();
                    ui.label(
                        egui::RichText::new(&step.title)
                            .color(TEXT_PRIMARY)
                            .size(13.5)
                            .strong(),
                    );
                    ui.label(
                        egui::RichText::new(&step.commentary)
                            .color(TEXT_SECONDARY)
                            .size(12.0),
                    );
                    ui.add_space(8.0);

                    let mut mark_walkthrough_done = false;
                    let mut go_next_step = false;
                    let mut go_next_lesson = false;
                    if let Some(ref mut sess) = st.session {
                        if let Some(ref fb) = sess.feedback {
                            feedback_banner(ui, fb);
                            ui.add_space(6.0);
                        }

                        match step.kind {
                            LessonStepKind::Walkthrough => {
                                ui.horizontal_wrapped(|ui| {
                                    for (i, ply) in sess.history.iter().enumerate() {
                                        let active = sess.cursor == i + 1;
                                        if ui.selectable_label(active, &ply.san).clicked() {
                                            sess.cursor = i + 1;
                                            sess.current_fen = ply.fen_after.clone();
                                        }
                                    }
                                });
                                ui.add_space(8.0);
                                ui.horizontal(|ui| {
                                    if ui.button("Mark Walkthrough Complete").clicked() {
                                        mark_walkthrough_done = true;
                                        if st.selected_step_idx + 1 < lesson.steps.len() {
                                            go_next_step = true;
                                        }
                                    }
                                });
                            }
                            LessonStepKind::Exercise => {
                                if sess.solved {
                                    if let Some(ref note) = step.solution_note {
                                        ui.label(
                                            egui::RichText::new(note)
                                                .color(GREEN)
                                                .size(12.0),
                                        );
                                    }
                                }
                                ui.add_space(6.0);
                                ui.horizontal(|ui| {
                                    if ui.button("Hint").clicked() {
                                        let _ = sess.reveal_hint();
                                        if let Some(ref h) = step.hint {
                                            sess.feedback = Some(crate::academy::session::SessionFeedback {
                                                tone: crate::academy::session::FeedbackTone::Neutral,
                                                text: h.clone(),
                                            });
                                        }
                                    }
                                    if ui.button("Retry").clicked() {
                                        sess.reset();
                                        sess.set_annotations(
                                            &step.annotation.arrows,
                                            &step.annotation.highlights,
                                        );
                                    }
                                    if sess.solved {
                                        if st.selected_step_idx + 1 < lesson.steps.len() {
                                            if ui.button("Next Step").clicked() {
                                                go_next_step = true;
                                            }
                                        } else if st.selected_lesson_idx + 1 < lessons.len()
                                            && ui.button("Next Lesson").clicked()
                                        {
                                            go_next_lesson = true;
                                        }
                                    }
                                });
                            }
                        }
                    }
                    if mark_walkthrough_done {
                        st.mark_step_done(store, lesson, &step.id);
                        dirty = true;
                    }
                    if go_next_step {
                        st.select_step(st.selected_step_idx + 1);
                    } else if go_next_lesson {
                        st.select_lesson(st.selected_lesson_idx + 1);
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
            let mut highlights = highlights_from_specs(&step.annotation.highlights);
            for h in &sess.highlights {
                highlights.push((h.square, crate::ui::board::square_highlight_color(&h.style)));
            }
            let props = BoardProps {
                id_salt: "academy_curriculum_board",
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
                can_move: sess.can_move_pieces(),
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
                match sess.submit_move(pm.from, pm.to, pm.promotion) {
                    MoveResolution::StepSolved { played_san, .. } => {
                        audio.play(SoundKind::Correct);
                        let _ = played_san;
                        st.mark_step_done(store, lesson, &step.id);
                        dirty = true;
                    }
                    MoveResolution::StepProgress { played_san, .. } => {
                        audio.play_san(Some(&played_san));
                    }
                    MoveResolution::WrongMove { .. } => {
                        audio.play(SoundKind::Wrong);
                    }
                    _ => {}
                }
            }
        });

    dirty
}
