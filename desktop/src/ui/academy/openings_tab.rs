use std::collections::HashMap;

use egui::{CornerRadius, Stroke, Ui};
use shakmaty::Color;

use crate::academy::models::{color_from_str, OpeningCourse, OpeningLineNode, OpeningSrsState};
use crate::academy::openings::{
    builtin_opening_courses, course_from_custom_rep, course_mastery_pct, due_nodes_for_course,
    import_custom_opening_pgn, schedule_opening_node,
};
use crate::academy::session::{
    AcademyBoardSession, FeedbackTone, MoveResolution, SessionFeedback, TrainingMode,
};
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

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum OpeningSubMode {
    #[default]
    Study,
    Drill,
}

pub struct OpeningsTabState {
    pub courses: Vec<OpeningCourse>,
    pub selected_course_idx: usize,
    pub selected_line: String,
    pub sub_mode: OpeningSubMode,
    pub srs_by_course: HashMap<String, HashMap<String, OpeningSrsState>>,
    pub study_step_idx: usize,
    pub drill_queue_keys: Vec<String>,
    pub drill_pos: usize,
    pub awaiting_rating: bool,
    pub session: Option<AcademyBoardSession>,
    pub board: BoardInteraction,

    pub show_import: bool,
    pub import_name: String,
    pub import_color: String,
    pub import_pgn: String,
    pub import_status: Option<(bool, String)>,
}

impl Default for OpeningsTabState {
    fn default() -> Self {
        Self {
            courses: Vec::new(),
            selected_course_idx: 0,
            selected_line: String::new(),
            sub_mode: OpeningSubMode::Study,
            srs_by_course: HashMap::new(),
            study_step_idx: 0,
            drill_queue_keys: Vec::new(),
            drill_pos: 0,
            awaiting_rating: false,
            session: None,
            board: BoardInteraction::default(),
            show_import: false,
            import_name: String::new(),
            import_color: "white".to_string(),
            import_pgn: String::new(),
            import_status: None,
        }
    }
}

impl OpeningsTabState {
    pub fn reload(&mut self, store: &Store) {
        let mut all: Vec<OpeningCourse> = builtin_opening_courses().to_vec();
        if let Ok(reps) = store.list_repertoires() {
            for rep in reps {
                if let Some(c) = course_from_custom_rep(store, rep.id) {
                    all.push(c);
                }
            }
        }
        self.courses = all;
        self.srs_by_course.clear();
        for c in &self.courses {
            let map = store.list_opening_srs(&c.id).unwrap_or_default();
            self.srs_by_course.insert(c.id.clone(), map);
        }
        if self.selected_course_idx >= self.courses.len() {
            self.selected_course_idx = 0;
        }
        self.ensure_line_selected();
        self.rebuild_session();
    }

    fn current_course(&self) -> Option<&OpeningCourse> {
        self.courses.get(self.selected_course_idx)
    }

    fn line_names(&self) -> Vec<String> {
        let Some(c) = self.current_course() else {
            return Vec::new();
        };
        let mut names = Vec::new();
        for n in &c.nodes {
            if !names.contains(&n.line_name) {
                names.push(n.line_name.clone());
            }
        }
        names
    }

    fn ensure_line_selected(&mut self) {
        let lines = self.line_names();
        if !lines.contains(&self.selected_line) {
            self.selected_line = lines.first().cloned().unwrap_or_default();
        }
    }

    fn line_nodes(&self) -> Vec<&OpeningLineNode> {
        let Some(c) = self.current_course() else {
            return Vec::new();
        };
        c.nodes
            .iter()
            .filter(|n| n.line_name == self.selected_line)
            .collect()
    }

    fn select_course(&mut self, idx: usize) {
        if idx >= self.courses.len() {
            return;
        }
        self.selected_course_idx = idx;
        self.selected_line.clear();
        self.study_step_idx = 0;
        self.ensure_line_selected();
        self.rebuild_drill_queue();
        self.rebuild_session();
    }

    fn rebuild_drill_queue(&mut self) {
        let Some(c) = self.current_course() else {
            self.drill_queue_keys.clear();
            return;
        };
        let empty = HashMap::new();
        let srs = self.srs_by_course.get(&c.id).unwrap_or(&empty);
        let due = due_nodes_for_course(c, srs);
        let keys: Vec<String> = if due.is_empty() {
            c.nodes
                .iter()
                .filter(|n| n.is_user_move)
                .map(|n| n.key.clone())
                .collect()
        } else {
            due.into_iter().map(|n| n.key.clone()).collect()
        };
        self.drill_queue_keys = keys;
        self.drill_pos = 0;
        self.awaiting_rating = false;
    }

    fn active_drill_node(&self) -> Option<&OpeningLineNode> {
        let c = self.current_course()?;
        let key = self.drill_queue_keys.get(self.drill_pos)?;
        c.nodes.iter().find(|n| &n.key == key)
    }

    fn rebuild_session(&mut self) {
        self.board.clear_annotations();
        self.awaiting_rating = false;
        let (root_fen, color) = match self.current_course() {
            Some(c) => (c.root_fen.clone(), c.color.clone()),
            None => {
                self.session = None;
                return;
            }
        };
        let orient = color_from_str(&color);
        match self.sub_mode {
            OpeningSubMode::Study => {
                let nodes: Vec<OpeningLineNode> = self.line_nodes().into_iter().cloned().collect();
                let ucis: Vec<String> = nodes.iter().map(|n| n.move_uci.clone()).collect();
                let mut sess = AcademyBoardSession::load_walkthrough(&root_fen, &color, &ucis);
                let target_cursor = self.study_step_idx.min(sess.history.len());
                sess.cursor = target_cursor;
                if target_cursor > 0 {
                    sess.current_fen = sess.history[target_cursor - 1].fen_after.clone();
                    if let Some(node) = nodes.get(target_cursor - 1) {
                        sess.set_annotations(&node.plan_arrows, &node.plan_highlights);
                    }
                }
                self.session = Some(sess);
            }
            OpeningSubMode::Drill => {
                if self.drill_queue_keys.is_empty() {
                    self.rebuild_drill_queue();
                }
                if let Some(node) = self.active_drill_node().cloned() {
                    let prompt = format!(
                        "{}: recall the repertoire move for {}.",
                        node.line_name, color
                    );
                    let sess = AcademyBoardSession::load_exercise(
                        TrainingMode::OpeningDrill,
                        &node.fen,
                        orient,
                        &[node.move_uci.clone()],
                        &[node.move_uci.clone()],
                        Some(&prompt),
                    );
                    self.session = Some(sess);
                } else {
                    self.session = None;
                }
            }
        }
    }

    fn apply_srs_rating(&mut self, store: &Store, rating: u8) -> bool {
        if self.sub_mode != OpeningSubMode::Drill || !self.awaiting_rating {
            return false;
        }
        let Some(course_id) = self.current_course().map(|c| c.id.clone()) else {
            return false;
        };
        let Some(node_key) = self.drill_queue_keys.get(self.drill_pos).cloned() else {
            return false;
        };
        let prev = self
            .srs_by_course
            .get(&course_id)
            .and_then(|m| m.get(&node_key))
            .cloned();
        if let Ok(updated) = schedule_opening_node(store, &course_id, &node_key, prev.as_ref(), rating)
        {
            self.srs_by_course
                .entry(course_id)
                .or_default()
                .insert(node_key, updated);
        }
        self.awaiting_rating = false;
        if self.drill_pos + 1 < self.drill_queue_keys.len() {
            self.drill_pos += 1;
        } else {
            self.rebuild_drill_queue();
        }
        self.rebuild_session();
        true
    }

    pub fn handle_hotkey(&mut self, store: &Store, key: AcademyHotkey) {
        match key {
            AcademyHotkey::Rate(r) => {
                let _ = self.apply_srs_rating(store, r);
            }
            AcademyHotkey::Flip => {
                if let Some(ref mut s) = self.session {
                    s.orientation = !s.orientation;
                }
            }
            AcademyHotkey::Hint => {
                if let Some(ref mut s) = self.session {
                    let _ = s.reveal_hint();
                }
            }
            AcademyHotkey::Left | AcademyHotkey::Right | AcademyHotkey::Home | AcademyHotkey::End => {
                if self.sub_mode == OpeningSubMode::Study {
                    let len = self.line_nodes().len();
                    match key {
                        AcademyHotkey::Left => self.study_step_idx = self.study_step_idx.saturating_sub(1),
                        AcademyHotkey::Right => self.study_step_idx = (self.study_step_idx + 1).min(len),
                        AcademyHotkey::Home => self.study_step_idx = 0,
                        AcademyHotkey::End => self.study_step_idx = len,
                        _ => {}
                    }
                    self.rebuild_session();
                }
            }
        }
    }
}

pub fn render_openings_tab(
    ui: &mut Ui,
    store: &Store,
    pieces: &PieceTextures,
    audio: &AudioPlayer,
    board_theme: BoardTheme,
    st: &mut OpeningsTabState,
) -> bool {
    let mut dirty = false;

    egui::Panel::left("academy_openings_sidebar")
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
            ui.horizontal(|ui| {
                ui.label(
                    egui::RichText::new("OPENING REPERTOIRES")
                        .color(TEXT_MUTED)
                        .size(10.5)
                        .strong(),
                );
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if ui.small_button("+ PGN").clicked() {
                        st.show_import = !st.show_import;
                        st.import_status = None;
                    }
                });
            });

            if st.show_import {
                ui.add_space(6.0);
                egui::Frame::new()
                    .fill(BG_ELEVATED)
                    .stroke(Stroke::new(1.0, BORDER))
                    .corner_radius(CornerRadius::same(6))
                    .inner_margin(egui::Margin::same(8))
                    .show(ui, |ui| {
                        ui.add(
                            egui::TextEdit::singleline(&mut st.import_name)
                                .hint_text("Repertoire name...")
                                .desired_width(f32::INFINITY),
                        );
                        ui.horizontal(|ui| {
                            ui.selectable_value(&mut st.import_color, "white".to_string(), "White");
                            ui.selectable_value(&mut st.import_color, "black".to_string(), "Black");
                            if ui.small_button("Load File").clicked() {
                                if let Some(path) = rfd::FileDialog::new()
                                    .add_filter("PGN", &["pgn"])
                                    .pick_file()
                                {
                                    if let Ok(txt) = std::fs::read_to_string(&path) {
                                        st.import_pgn = txt;
                                        if st.import_name.trim().is_empty() {
                                            st.import_name = path
                                                .file_stem()
                                                .map(|s| s.to_string_lossy().to_string())
                                                .unwrap_or_default();
                                        }
                                    }
                                }
                            }
                        });
                        ui.add(
                            egui::TextEdit::multiline(&mut st.import_pgn)
                                .hint_text("Paste PGN moves...")
                                .desired_rows(4)
                                .desired_width(f32::INFINITY),
                        );
                        if ui.button("Import Repertoire").clicked() {
                            let name = if st.import_name.trim().is_empty() {
                                "Custom Repertoire"
                            } else {
                                st.import_name.trim()
                            };
                            match import_custom_opening_pgn(store, name, &st.import_color, &st.import_pgn)
                            {
                                Ok(_) => {
                                    st.import_status = Some((true, "Repertoire imported.".to_string()));
                                    st.import_name.clear();
                                    st.import_pgn.clear();
                                    st.show_import = false;
                                    st.reload(store);
                                    dirty = true;
                                }
                                Err(e) => {
                                    st.import_status = Some((false, e.to_string()));
                                }
                            }
                        }
                        if let Some((ok, ref msg)) = st.import_status {
                            ui.label(
                                egui::RichText::new(msg)
                                    .color(if ok { GREEN } else { ACCENT_RED })
                                    .size(11.0),
                            );
                        }
                    });
                ui.add_space(6.0);
            }

            ui.separator();
            let mut pick_idx = None;
            egui::ScrollArea::vertical()
                .id_salt("openings_course_list")
                .show(ui, |ui| {
                    for (idx, c) in st.courses.iter().enumerate() {
                        let active = st.selected_course_idx == idx;
                        let empty = HashMap::new();
                        let srs = st.srs_by_course.get(&c.id).unwrap_or(&empty);
                        let mastery = course_mastery_pct(c, srs);
                        let due = due_nodes_for_course(c, srs).len();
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
                                let badge = if c.is_custom { " [Custom]" } else { "" };
                                if ui
                                    .add(
                                        egui::Button::new(
                                            egui::RichText::new(format!("{}{}", c.name, badge))
                                                .color(TEXT_PRIMARY)
                                                .strong()
                                                .size(12.0),
                                        )
                                        .frame(false),
                                    )
                                    .clicked()
                                {
                                    pick_idx = Some(idx);
                                }
                                ui.label(
                                    egui::RichText::new(format!("{}  |  {} due", c.color, due))
                                        .color(TEXT_MUTED)
                                        .size(10.5),
                                );
                                progress_bar_compact(
                                    ui,
                                    (mastery / 100.0) as f32,
                                    &format!("{:.0}% mastered", mastery),
                                );
                            });
                        ui.add_space(5.0);
                    }
                });
            if let Some(idx) = pick_idx {
                st.select_course(idx);
            }
        });

    let Some(course) = st.current_course().cloned() else {
        return dirty;
    };

    egui::Panel::right("academy_openings_panel")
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
            ui.label(
                egui::RichText::new(&course.name)
                    .color(TEXT_PRIMARY)
                    .size(16.0)
                    .strong(),
            );
            ui.label(
                egui::RichText::new(&course.summary)
                    .color(TEXT_SECONDARY)
                    .size(11.5),
            );
            ui.add_space(8.0);

            let prev_mode = st.sub_mode;
            ui.horizontal(|ui| {
                ui.selectable_value(&mut st.sub_mode, OpeningSubMode::Study, "Study Mode");
                ui.selectable_value(&mut st.sub_mode, OpeningSubMode::Drill, "Drill Mode (SRS)");
            });
            if st.sub_mode != prev_mode {
                if st.sub_mode == OpeningSubMode::Drill {
                    st.rebuild_drill_queue();
                }
                st.rebuild_session();
            }
            ui.separator();

            match st.sub_mode {
                OpeningSubMode::Study => {
                    let lines = st.line_names();
                    let mut pick_line = None;
                    ui.horizontal_wrapped(|ui| {
                        for ln in &lines {
                            if ui.selectable_label(&st.selected_line == ln, ln).clicked() {
                                pick_line = Some(ln.clone());
                            }
                        }
                    });
                    if let Some(ln) = pick_line {
                        st.selected_line = ln;
                        st.study_step_idx = 0;
                        st.rebuild_session();
                    }

                    ui.add_space(6.0);
                    let nodes: Vec<OpeningLineNode> = st.line_nodes().into_iter().cloned().collect();
                    let mut pick_step = None;
                    egui::ScrollArea::vertical()
                        .id_salt("opening_study_moves")
                        .show(ui, |ui| {
                            if st.study_step_idx == 0 {
                                egui::Frame::new()
                                    .fill(BG_ELEVATED)
                                    .corner_radius(CornerRadius::same(6))
                                    .inner_margin(egui::Margin::same(8))
                                    .show(ui, |ui| {
                                        ui.label(
                                            egui::RichText::new("Press > or click any move below to step through strategic plans.")
                                                .color(TEXT_SECONDARY)
                                                .size(12.0),
                                        );
                                    });
                            } else if let Some(active_node) = nodes.get(st.study_step_idx - 1) {
                                egui::Frame::new()
                                    .fill(BG_ELEVATED)
                                    .stroke(Stroke::new(1.0, INFO_BLUE))
                                    .corner_radius(CornerRadius::same(6))
                                    .inner_margin(egui::Margin::same(10))
                                    .show(ui, |ui| {
                                        ui.label(
                                            egui::RichText::new(format!(
                                                "Ply {}: {}",
                                                active_node.depth_ply, active_node.move_san
                                            ))
                                            .color(INFO_BLUE)
                                            .size(13.0)
                                            .strong(),
                                        );
                                        ui.label(
                                            egui::RichText::new(&active_node.strategic_idea)
                                                .color(TEXT_PRIMARY)
                                                .size(12.0),
                                        );
                                    });
                            }
                            ui.add_space(8.0);
                            for (i, n) in nodes.iter().enumerate() {
                                let active = st.study_step_idx == i + 1;
                                let tag = if n.is_user_move { "[You]" } else { "[Opp]" };
                                let lbl = format!("{}. {} {}  {}", n.depth_ply, n.move_san, tag, n.strategic_idea);
                                if ui.selectable_label(active, egui::RichText::new(lbl).size(11.5)).clicked() {
                                    pick_step = Some(i + 1);
                                }
                            }
                        });
                    if let Some(p) = pick_step {
                        st.study_step_idx = p;
                        st.rebuild_session();
                    }
                }
                OpeningSubMode::Drill => {
                    let q_len = st.drill_queue_keys.len();
                    ui.label(
                        egui::RichText::new(format!("Card {}/{}", (st.drill_pos + 1).min(q_len), q_len))
                            .color(TEXT_MUTED)
                            .monospace()
                            .size(11.5),
                    );
                    ui.add_space(6.0);
                    if let Some(ref mut sess) = st.session {
                        if let Some(ref fb) = sess.feedback {
                            feedback_banner(ui, fb);
                            ui.add_space(8.0);
                        }
                        if st.awaiting_rating {
                            if let Some(node) = st.active_drill_node() {
                                egui::Frame::new()
                                    .fill(BG_ELEVATED)
                                    .corner_radius(CornerRadius::same(6))
                                    .inner_margin(egui::Margin::same(8))
                                    .show(ui, |ui| {
                                        ui.label(
                                            egui::RichText::new(format!("Idea ({}): {}", node.move_san, node.strategic_idea))
                                                .color(TEXT_PRIMARY)
                                                .size(12.0),
                                        );
                                    });
                            }
                            ui.add_space(8.0);
                            ui.label(egui::RichText::new("Rate recall (keys 1-4):").color(TEXT_SECONDARY).size(11.5));
                            let mut rate_pick = None;
                            ui.horizontal(|ui| {
                                for (r, lbl) in [(1, "1 Again"), (2, "2 Hard"), (3, "3 Good"), (4, "4 Easy")] {
                                    if ui.button(lbl).clicked() {
                                        rate_pick = Some(r);
                                    }
                                }
                            });
                            if let Some(r) = rate_pick {
                                if st.apply_srs_rating(store, r) {
                                    dirty = true;
                                }
                            }
                        } else {
                            ui.horizontal(|ui| {
                                if ui.button("Hint").clicked() {
                                    let _ = sess.reveal_hint();
                                }
                                if ui.button("Reveal Move").clicked() {
                                    let _ = sess.reveal_solution();
                                    st.awaiting_rating = true;
                                }
                            });
                        }
                    }
                }
            }
        });

    egui::CentralPanel::default()
        .frame(egui::Frame::new().fill(BG_BASE).inner_margin(egui::Margin::same(14)))
        .show(ui, |ui| {
            let mut study_hl = if st.sub_mode == OpeningSubMode::Study && st.study_step_idx > 0 {
                st.line_nodes()
                    .get(st.study_step_idx - 1)
                    .map(|n| highlights_from_specs(&n.plan_highlights))
                    .unwrap_or_default()
            } else {
                Vec::new()
            };
            let Some(ref mut sess) = st.session else {
                return;
            };
            for h in &sess.highlights {
                study_hl.push((h.square, crate::ui::board::square_highlight_color(&h.style)));
            }
            let arrows: Vec<BoardArrow> = sess
                .arrows
                .iter()
                .map(|a| BoardArrow {
                    from: a.from,
                    to: a.to,
                    color: arrow_color_for(&a.style),
                })
                .collect();
            let props = BoardProps {
                id_salt: "academy_openings_board",
                fen: &sess.current_fen,
                orientation: sess.orientation,
                theme: board_theme,
                last_move: sess.last_move(),
                highlights: &study_hl,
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
            if act.flip {
                sess.orientation = !sess.orientation;
            }
            if let Some(pm) = act.user_move {
                match sess.submit_move(pm.from, pm.to, pm.promotion) {
                    MoveResolution::StepSolved { .. } => {
                        audio.play(SoundKind::Correct);
                        st.awaiting_rating = true;
                        sess.feedback = Some(SessionFeedback {
                            tone: FeedbackTone::Good,
                            text: "Exact repertoire move! Rate your recall (1-4).".to_string(),
                        });
                    }
                    MoveResolution::WrongMove { .. } => {
                        audio.play(SoundKind::Wrong);
                    }
                    _ => {}
                }
            }
            if st.sub_mode == OpeningSubMode::Study {
                let len = st.line_nodes().len();
                if act.first {
                    st.study_step_idx = 0;
                    st.rebuild_session();
                } else if act.prev && st.study_step_idx > 0 {
                    st.study_step_idx -= 1;
                    st.rebuild_session();
                } else if act.next && st.study_step_idx < len {
                    st.study_step_idx += 1;
                    st.rebuild_session();
                } else if act.last {
                    st.study_step_idx = len;
                    st.rebuild_session();
                }
            }
        });

    dirty
}
