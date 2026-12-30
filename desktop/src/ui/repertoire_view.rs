use std::sync::Arc;
use std::time::{Duration, Instant};

use egui::{Context, CornerRadius, RichText, Stroke, Ui};
use shakmaty::{CastlingMode, Color, Square};

use crate::analysis::openings::{
    entry_moves_history, opening_catalog, opening_families, popular_opening_indices,
};
use crate::analysis::repertoire::{
    add_repertoire_move, compute_repertoire_srs, export_repertoire_pgn, import_opening_entries,
    import_repertoire_pgn,
};
use crate::audio::AudioPlayer;
use crate::chess_util::{
    find_legal_move, normalize_fen_key, parse_fen, pos_to_fen, split_uci, turn_color_str,
    uci_to_move,
};
use crate::config::{BoardTheme, STARTING_FEN};
use crate::db::store::Store;
use crate::models::{RepertoireNode, RepertoireSummary};
use crate::ui::board::{
    green_arrow_color, render_board_stage, square_highlight_color, BoardArrow, BoardInteraction,
    BoardProps, PlayerStrip,
};
use crate::ui::explorer_panel::{ExplorerAction, ExplorerWidgetState};
use crate::ui::pieces::PieceTextures;
use crate::ui::theme::{
    badge_chip, display_text, palette, primary_button, section_kicker, studio_card_elevated,
    subtle_card_frame, ACCENT_RED, BG_BASE, BG_ELEVATED, BG_SURFACE, BORDER, BORDER_SUBTLE, GREEN,
    INFO_BLUE, TEXT_MUTED, TEXT_PRIMARY, TEXT_SECONDARY,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RepMode {
    Library,
    Build,
    Train,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LibrarySection {
    All,
    Favorites,
    Popular,
}

#[derive(Debug, Clone)]
struct HistEntry {
    fen: String,
    last_move: Option<(Square, Square)>,
}

pub struct RepertoireViewState {
    pub reps: Vec<RepertoireSummary>,
    pub selected_id: Option<i64>,
    pub active_rep: Option<RepertoireSummary>,
    pub nodes: Vec<RepertoireNode>,
    pub mode: RepMode,
    pub loaded: bool,

    // new repertoire form
    pub show_new: bool,
    pub new_name: String,
    pub new_color: Color,
    pub new_root_fen: String,

    // PGN import box
    pub show_import: bool,
    pub import_text: String,
    pub banner: Option<(bool, String)>,

    // build navigation
    history: Vec<HistEntry>,
    hist_idx: usize,
    pub comment_draft: String,
    pub board: BoardInteraction,
    pub explorer: ExplorerWidgetState,

    // train SRS state
    pub due_queue: Vec<RepertoireNode>,
    pub train_idx: usize,
    pub train_answered: u8, // 0 idle, 1 correct, 2 wrong
    pub train_practiced: usize,
    pub train_correct: usize,
    pub train_wrong: usize,
    pub train_all_mode: bool,
    pub train_streak: usize,
    pub train_best_streak: usize,
    pub train_show_hint: bool,
    pub train_peek: bool,
    pub train_auto_next: bool,
    train_pending_next_at: Option<Instant>,

    // embedded ECO opening library state
    pub lib_query: String,
    pub lib_volume: Option<char>,
    pub lib_family: String,
    pub lib_section: LibrarySection,
    pub lib_favorites: Vec<String>,
    pub lib_selected_idx: Option<usize>,
    pub lib_import_color: Color,
    lib_history: Vec<HistEntry>,
    lib_hist_idx: usize,
    pub lib_autoplay: bool,
    lib_autoplay_next_at: Option<Instant>,
    pub lib_autoplay_speed: u8, // 0 = 0.5x, 1 = 1x, 2 = 2x
}

impl Default for RepertoireViewState {
    fn default() -> Self {
        Self {
            reps: Vec::new(),
            selected_id: None,
            active_rep: None,
            nodes: Vec::new(),
            mode: RepMode::Library,
            loaded: false,
            show_new: false,
            new_name: String::new(),
            new_color: Color::White,
            new_root_fen: String::new(),
            show_import: false,
            import_text: String::new(),
            banner: None,
            history: vec![HistEntry {
                fen: STARTING_FEN.to_string(),
                last_move: None,
            }],
            hist_idx: 0,
            comment_draft: String::new(),
            board: BoardInteraction::default(),
            explorer: ExplorerWidgetState::default(),
            due_queue: Vec::new(),
            train_idx: 0,
            train_answered: 0,
            train_practiced: 0,
            train_correct: 0,
            train_wrong: 0,
            train_all_mode: false,
            train_streak: 0,
            train_best_streak: 0,
            train_show_hint: false,
            train_peek: false,
            train_auto_next: true,
            train_pending_next_at: None,
            lib_query: String::new(),
            lib_volume: None,
            lib_family: String::new(),
            lib_section: LibrarySection::All,
            lib_favorites: Vec::new(),
            lib_selected_idx: None,
            lib_import_color: Color::White,
            lib_history: vec![HistEntry {
                fen: STARTING_FEN.to_string(),
                last_move: None,
            }],
            lib_hist_idx: 0,
            lib_autoplay: false,
            lib_autoplay_next_at: None,
            lib_autoplay_speed: 1,
        }
    }
}

impl RepertoireViewState {
    pub fn is_favorite(&self, pgn: &str) -> bool {
        self.lib_favorites.iter().any(|k| k == pgn)
    }

    pub fn toggle_favorite(&mut self, store: &Store, pgn: &str) {
        if let Some(pos) = self.lib_favorites.iter().position(|k| k == pgn) {
            self.lib_favorites.remove(pos);
        } else {
            self.lib_favorites.push(pgn.to_string());
        }
        let _ = store.set_opening_favorites(&self.lib_favorites);
    }

    pub fn refresh(&mut self, store: &Store, pick_id: Option<i64>) {
        self.loaded = true;
        if let Ok(favs) = store.get_opening_favorites() {
            self.lib_favorites = favs;
        }
        match store.list_repertoires() {
            Ok(list) => {
                self.reps = list;
                if self.reps.is_empty() && self.mode != RepMode::Library {
                    self.mode = RepMode::Library;
                }
                let target = pick_id
                    .or(self.selected_id)
                    .or_else(|| self.reps.first().map(|r| r.id));
                if let Some(id) = target {
                    if self.reps.iter().any(|r| r.id == id) {
                        self.load_rep(store, id);
                    } else {
                        self.selected_id = None;
                        self.active_rep = None;
                        self.nodes.clear();
                    }
                }
            }
            Err(err) => self.banner = Some((false, err.to_string())),
        }
    }

    pub fn load_rep(&mut self, store: &Store, rep_id: i64) {
        self.selected_id = Some(rep_id);
        match store.get_repertoire(rep_id) {
            Ok(Some(rep)) => {
                let nodes = store.list_repertoire_nodes(rep_id, None).unwrap_or_default();
                let due = store
                    .list_due_repertoire_nodes(rep_id, 100)
                    .unwrap_or_default();
                self.history = vec![HistEntry {
                    fen: rep.root_fen.clone(),
                    last_move: None,
                }];
                self.hist_idx = 0;
                self.active_rep = Some(rep);
                self.nodes = nodes;
                self.due_queue = due;
                self.train_idx = 0;
                self.train_answered = 0;
                self.train_practiced = 0;
                self.train_correct = 0;
                self.train_wrong = 0;
                self.board.clear_annotations();
            }
            Ok(None) => {
                self.active_rep = None;
                self.nodes.clear();
            }
            Err(err) => self.banner = Some((false, err.to_string())),
        }
    }

    pub fn handle_rating_hotkey(&mut self, store: &Store, rating: u8) -> bool {
        if self.mode != RepMode::Train || self.train_answered == 0 {
            return false;
        }
        self.apply_rating(store, rating);
        true
    }

    fn apply_rating(&mut self, store: &Store, rating: u8) {
        let (Some(rep), Some(node)) = (
            self.active_rep.clone(),
            self.due_queue.get(self.train_idx).cloned(),
        ) else {
            return;
        };
        let srs = compute_repertoire_srs(
            node.reps,
            node.interval_days,
            node.ease_factor,
            node.lapses,
            rating,
            None,
        );
        if let Ok(Some(updated_node)) = store.update_repertoire_node_srs(node.id, &srs) {
            if let Some(slot) = self.nodes.iter_mut().find(|n| n.id == updated_node.id) {
                *slot = updated_node;
            }
        }
        if let Ok(Some(updated_rep)) = store.get_repertoire(rep.id) {
            if let Some(slot) = self.reps.iter_mut().find(|r| r.id == updated_rep.id) {
                *slot = updated_rep.clone();
            }
            self.active_rep = Some(updated_rep);
        }
        self.train_answered = 0;
        self.train_show_hint = false;
        self.train_peek = false;
        self.train_pending_next_at = None;
        if self.train_idx + 1 < self.due_queue.len() {
            self.train_idx += 1;
            self.banner = None;
        } else {
            self.due_queue.clear();
            self.train_idx = 0;
            self.banner = Some((true, "Session complete. All moves in this queue practiced.".to_string()));
        }
    }

    /// Returns (mastered, learning, total_user_nodes, gap_count) for the active repertoire.
    pub fn mastery_stats(&self) -> (usize, usize, usize, usize) {
        let Some(ref rep) = self.active_rep else {
            return (0, 0, 0, 0);
        };
        let side = rep.color.as_str();
        let mut mastered = 0usize;
        let mut learning = 0usize;
        let mut total = 0usize;
        for n in &self.nodes {
            if turn_color_str(&n.fen) == side {
                total += 1;
                if n.reps >= 2 {
                    mastered += 1;
                } else if n.reps == 1 {
                    learning += 1;
                }
            }
        }
        let gaps = self.find_gap_fens().len();
        (mastered, learning, total, gaps)
    }

    /// Finds positions in the repertoire where it is the user's turn (after an opponent move)
    /// and no prepared response exists yet.
    pub fn find_gap_fens(&self) -> Vec<(String, Option<(Square, Square)>)> {
        let Some(ref rep) = self.active_rep else {
            return Vec::new();
        };
        let side = rep.color.as_str();
        let covered: std::collections::HashSet<&str> =
            self.nodes.iter().map(|n| n.fen_key.as_str()).collect();
        let mut seen = std::collections::HashSet::new();
        let mut gaps = Vec::new();
        for n in &self.nodes {
            if turn_color_str(&n.next_fen) == side {
                let next_key = normalize_fen_key(&n.next_fen);
                if !covered.contains(next_key.as_str()) && seen.insert(next_key) {
                    gaps.push((n.next_fen.clone(), split_uci(&n.move_uci)));
                }
            }
        }
        gaps
    }

    pub fn jump_to_next_gap(&mut self) -> bool {
        let gaps = self.find_gap_fens();
        if let Some((fen, last_move)) = gaps.into_iter().next() {
            self.mode = RepMode::Build;
            self.history.truncate(self.hist_idx + 1);
            self.history.push(HistEntry { fen, last_move });
            self.hist_idx = self.history.len() - 1;
            self.banner = Some((true, "Jumped to an uncovered reply - play or click a move to plug this gap.".to_string()));
            true
        } else {
            self.banner = Some((true, "No gaps detected - every opponent reply in your tree has a response.".to_string()));
            false
        }
    }

    pub fn start_training(&mut self, store: &Store, practice_all: bool) {
        self.stop_lib_autoplay();
        self.train_all_mode = practice_all;
        self.train_idx = 0;
        self.train_answered = 0;
        self.train_show_hint = false;
        self.train_peek = false;
        self.train_pending_next_at = None;
        self.mode = RepMode::Train;
        if let Some(ref rep) = self.active_rep {
            if practice_all {
                let side = rep.color.as_str();
                self.due_queue = self
                    .nodes
                    .iter()
                    .filter(|n| turn_color_str(&n.fen) == side)
                    .cloned()
                    .collect();
            } else {
                self.due_queue = store
                    .list_due_repertoire_nodes(rep.id, 100)
                    .unwrap_or_default();
            }
        }
    }

    pub fn poll_train_auto_next(&mut self, store: &Store, now: Instant) -> Option<Duration> {
        let at = self.train_pending_next_at?;
        if !self.train_auto_next || self.mode != RepMode::Train || self.train_answered != 1 {
            self.train_pending_next_at = None;
            return None;
        }
        if now >= at {
            self.apply_rating(store, 3);
            None
        } else {
            Some(at.saturating_duration_since(now))
        }
    }

    fn lib_speed_label(&self) -> &'static str {
        match self.lib_autoplay_speed {
            0 => "0.5x",
            2 => "2x",
            _ => "1x",
        }
    }

    fn lib_speed_ms(&self) -> u64 {
        match self.lib_autoplay_speed {
            0 => 1500,
            2 => 400,
            _ => 800,
        }
    }

    fn stop_lib_autoplay(&mut self) {
        self.lib_autoplay = false;
        self.lib_autoplay_next_at = None;
    }

    fn toggle_lib_autoplay(&mut self, ctx: &Context) {
        if self.lib_autoplay {
            self.stop_lib_autoplay();
            return;
        }
        if self.lib_history.len() <= 1 {
            return;
        }
        if self.lib_hist_idx + 1 >= self.lib_history.len() {
            self.lib_hist_idx = 0;
        }
        self.lib_autoplay = true;
        let delay = Duration::from_millis(self.lib_speed_ms());
        self.lib_autoplay_next_at = Some(Instant::now() + delay);
        ctx.request_repaint_after(delay);
    }

    fn tick_lib_autoplay(&mut self, ctx: &Context) {
        if !self.lib_autoplay {
            return;
        }
        if self.mode != RepMode::Library || self.lib_hist_idx + 1 >= self.lib_history.len() {
            self.stop_lib_autoplay();
            return;
        }
        let now = Instant::now();
        let due = self.lib_autoplay_next_at.unwrap_or(now);
        if now >= due {
            self.lib_hist_idx += 1;
            if self.lib_hist_idx + 1 >= self.lib_history.len() {
                self.stop_lib_autoplay();
            } else {
                let delay = Duration::from_millis(self.lib_speed_ms());
                self.lib_autoplay_next_at = Some(now + delay);
                ctx.request_repaint_after(delay);
            }
        } else {
            ctx.request_repaint_after(due.saturating_duration_since(now));
        }
    }

    fn select_library_entry(&mut self, catalog_idx: usize) {
        let Some(entry) = opening_catalog().get(catalog_idx) else {
            return;
        };
        self.stop_lib_autoplay();
        self.lib_selected_idx = Some(catalog_idx);
        let mut hist = vec![HistEntry {
            fen: STARTING_FEN.to_string(),
            last_move: None,
        }];
        for (fen_after, uci, _) in entry_moves_history(&entry.pgn) {
            hist.push(HistEntry {
                fen: fen_after,
                last_move: split_uci(&uci),
            });
        }
        self.lib_hist_idx = hist.len().saturating_sub(1);
        self.lib_history = hist;
        self.board.clear_annotations();
    }
}

fn favorite_star_button(
    ui: &mut Ui,
    id: impl std::hash::Hash + std::fmt::Debug,
    is_fav: bool,
) -> egui::Response {
    ui.push_id(id, |ui| {
        let size = egui::vec2(22.0, 22.0);
        let (rect, resp) = ui.allocate_exact_size(size, egui::Sense::click());
        let center = rect.center();
        let r_out = 7.0_f32;
        let r_in = 3.1_f32;

        let mut outer = [egui::Pos2::ZERO; 5];
        let mut inner = [egui::Pos2::ZERO; 5];
        for i in 0..5 {
            let a_out = -std::f32::consts::FRAC_PI_2 + (i as f32) * std::f32::consts::TAU / 5.0;
            let a_in = a_out + std::f32::consts::PI / 5.0;
            outer[i] = center + egui::vec2(a_out.cos() * r_out, a_out.sin() * r_out);
            inner[i] = center + egui::vec2(a_in.cos() * r_in, a_in.sin() * r_in);
        }

        let painter = ui.painter();
        let gold = egui::Color32::from_rgb(0xF5, 0xB8, 0x2E);
        if resp.hovered() {
            painter.circle_filled(
                center,
                9.5,
                egui::Color32::from_rgba_unmultiplied(0xF5, 0xB8, 0x2E, 32),
            );
        }
        if is_fav {
            for i in 0..5 {
                let prev_in = inner[(i + 4) % 5];
                let quad = vec![center, prev_in, outer[i], inner[i]];
                painter.add(egui::Shape::convex_polygon(quad, gold, Stroke::NONE));
            }
        } else {
            let mut pts = Vec::with_capacity(10);
            for i in 0..5 {
                pts.push(outer[i]);
                pts.push(inner[i]);
            }
            let stroke_col = if resp.hovered() { gold } else { TEXT_MUTED };
            painter.add(egui::Shape::closed_line(pts, Stroke::new(1.3, stroke_col)));
        }

        resp.on_hover_cursor(egui::CursorIcon::PointingHand)
            .on_hover_text(if is_fav {
                "Remove from Favorites"
            } else {
                "Add to Favorites"
            })
    })
    .inner
}

pub fn render_repertoire_view(
    ui: &mut Ui,
    ctx: &Context,
    store: &Arc<Store>,
    pieces: &PieceTextures,
    audio: &AudioPlayer,
    board_theme: BoardTheme,
    st: &mut RepertoireViewState,
) {
    if !st.loaded {
        st.refresh(store, None);
    }
    st.tick_lib_autoplay(ctx);
    if let Some(remaining) = st.poll_train_auto_next(store, Instant::now()) {
        ctx.request_repaint_after(remaining.min(Duration::from_millis(80)));
    }

    let p = palette(ctx);
    let catalog = opening_catalog();
    let families = opening_families();

    // top toolbar (pure obsidian borderless with editorial underline tabs)
    egui::Panel::top("rep_toolbar")
        .frame(
            egui::Frame::new()
                .fill(p.bg_base)
                .stroke(Stroke::NONE)
                .inner_margin(egui::Margin::symmetric(16, 8)),
        )
        .show(ui, |ui| {
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing.x = 16.0;
                let due_cnt = st.active_rep.as_ref().map(|r| r.due_count).unwrap_or(0);
                let tabs = [
                    (RepMode::Library, format!("Openings ({})", catalog.len())),
                    (RepMode::Build, "Builder & Gaps".to_string()),
                    (RepMode::Train, format!("Trainer ({} due)", due_cnt)),
                ];
                for (tab_mode, label) in tabs {
                    let active = st.mode == tab_mode;
                    let resp = ui.add(
                        egui::Button::new(
                            RichText::new(label)
                                .color(if active { p.text_primary } else { p.text_muted })
                                .size(12.5)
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
                            Stroke::new(2.0, p.text_primary),
                        );
                    }
                    if resp.clicked() {
                        match tab_mode {
                            RepMode::Library => st.mode = RepMode::Library,
                            RepMode::Build => {
                                st.stop_lib_autoplay();
                                st.mode = RepMode::Build;
                            }
                            RepMode::Train => {
                                let practice_all = due_cnt == 0;
                                st.start_training(store, practice_all);
                            }
                        }
                    }
                }

                ui.spacing_mut().item_spacing.x = 8.0;
                ui.add_space(10.0);

                let sel_label = st
                    .active_rep
                    .as_ref()
                    .map(|r| format!("{} ({}, {} due)", r.name, r.color, r.due_count))
                    .unwrap_or_else(|| "Select repertoire...".to_string());
                let mut pick_rep: Option<i64> = None;
                egui::ComboBox::from_id_salt("rep_selector")
                    .width(230.0)
                    .selected_text(sel_label)
                    .show_ui(ui, |ui| {
                        for r in &st.reps {
                            let lbl = format!("{} ({}, {} due)", r.name, r.color, r.due_count);
                            if ui.selectable_label(st.selected_id == Some(r.id), lbl).clicked() {
                                pick_rep = Some(r.id);
                            }
                        }
                    });
                if let Some(id) = pick_rep {
                    st.load_rep(store, id);
                }

                if ui.button("+ New").clicked() {
                    st.show_new = !st.show_new;
                }

                if let Some(rep) = st.active_rep.clone() {
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if ui.button("Delete").clicked() {
                            let _ = store.delete_repertoire(rep.id);
                            st.selected_id = None;
                            st.active_rep = None;
                            st.nodes.clear();
                            st.refresh(store, None);
                        }
                        if ui.button("Export PGN").clicked() {
                            if let Some(path) = rfd::FileDialog::new()
                                .add_filter("PGN", &["pgn"])
                                .set_file_name(&format!("{}.pgn", rep.name.replace(' ', "_")))
                                .save_file()
                            {
                                let pgn = export_repertoire_pgn(&rep, &st.nodes);
                                match std::fs::write(&path, pgn) {
                                    Ok(()) => {
                                        st.banner =
                                            Some((true, format!("Exported to {}", path.display())))
                                    }
                                    Err(e) => st.banner = Some((false, e.to_string())),
                                }
                            }
                        }
                        if ui.button("Import PGN").clicked() {
                            st.show_import = !st.show_import;
                        }
                    });
                }
            });

            if st.show_new {
                ui.add_space(6.0);
                subtle_card_frame().show(ui, |ui| {
                    ui.horizontal_wrapped(|ui| {
                        ui.add(
                            egui::TextEdit::singleline(&mut st.new_name)
                                .hint_text("Repertoire name (e.g. Caro-Kann)")
                                .desired_width(210.0),
                        );
                        egui::ComboBox::from_id_salt("rep_new_col")
                            .selected_text(if st.new_color == Color::White {
                                "White"
                            } else {
                                "Black"
                            })
                            .show_ui(ui, |ui| {
                                ui.selectable_value(&mut st.new_color, Color::White, "White");
                                ui.selectable_value(&mut st.new_color, Color::Black, "Black");
                            });
                        ui.add(
                            egui::TextEdit::singleline(&mut st.new_root_fen)
                                .hint_text("Optional start FEN")
                                .desired_width(240.0),
                        );
                        if ui
                            .add_enabled(!st.new_name.trim().is_empty(), primary_button("Create"))
                            .clicked()
                        {
                            let root = if st.new_root_fen.trim().is_empty() {
                                STARTING_FEN.to_string()
                            } else {
                                match parse_fen(st.new_root_fen.trim()) {
                                    Ok(p) => pos_to_fen(&p),
                                    Err(_) => {
                                        st.banner = Some((false, "Invalid start FEN.".to_string()));
                                        return;
                                    }
                                }
                            };
                            let col_str = if st.new_color == Color::White {
                                "white"
                            } else {
                                "black"
                            };
                            match store.create_repertoire(st.new_name.trim(), col_str, &root) {
                                Ok(rep) => {
                                    st.new_name.clear();
                                    st.new_root_fen.clear();
                                    st.show_new = false;
                                    st.mode = RepMode::Build;
                                    st.refresh(store, Some(rep.id));
                                }
                                Err(e) => st.banner = Some((false, e.to_string())),
                            }
                        }
                        if ui.button("Cancel").clicked() {
                            st.show_new = false;
                        }
                    });
                });
            }

            if st.show_import {
                if let Some(rep) = st.active_rep.clone() {
                    ui.add_space(6.0);
                    subtle_card_frame().show(ui, |ui| {
                        ui.label(
                            RichText::new("Paste PGN with variations or load a .pgn file:")
                                .size(11.5),
                        );
                        ui.add(
                            egui::TextEdit::multiline(&mut st.import_text)
                                .desired_rows(4)
                                .desired_width(f32::INFINITY)
                                .font(egui::TextStyle::Monospace),
                        );
                        ui.horizontal(|ui| {
                            if ui.button("Pick file").clicked() {
                                if let Some(p) = rfd::FileDialog::new()
                                    .add_filter("PGN", &["pgn"])
                                    .pick_file()
                                {
                                    if let Ok(txt) = std::fs::read_to_string(p) {
                                        st.import_text = txt;
                                    }
                                }
                            }
                            if ui
                                .add_enabled(
                                    !st.import_text.trim().is_empty(),
                                    primary_button("Import into repertoire"),
                                )
                                .clicked()
                            {
                                match import_repertoire_pgn(store, rep.id, &st.import_text) {
                                    Ok((games, seen, added)) => {
                                        st.import_text.clear();
                                        st.show_import = false;
                                        st.banner = Some((
                                            true,
                                            format!(
                                                "Imported {} game(s): {} move(s) seen, {} new.",
                                                games, seen, added
                                            ),
                                        ));
                                        st.load_rep(store, rep.id);
                                    }
                                    Err(e) => st.banner = Some((false, e.to_string())),
                                }
                            }
                            if ui.button("Cancel").clicked() {
                                st.show_import = false;
                            }
                        });
                    });
                }
            }
        });

    let avail_after_top = ui.available_size();
    let target_board_w = (avail_after_top.y - 104.0).clamp(340.0, 1200.0) + 28.0;
    let right_default = (avail_after_top.x - target_board_w).clamp(400.0, 860.0);

    let build_fen = st
        .history
        .get(st.hist_idx)
        .map(|h| h.fen.clone())
        .or_else(|| st.active_rep.as_ref().map(|r| r.root_fen.clone()))
        .unwrap_or_else(|| STARTING_FEN.to_string());
    let build_last = st.history.get(st.hist_idx).and_then(|h| h.last_move);

    let mut pending_explorer_uci: Option<String> = None;

    egui::Panel::right("rep_panel_v2")
        .resizable(true)
        .default_size(right_default)
        .min_size(360.0)
        .max_size(980.0)
        .frame(
            egui::Frame::new()
                .fill(BG_SURFACE)
                .stroke(Stroke::new(1.0, BORDER))
                .inner_margin(egui::Margin::same(12)),
        )
        .show(ui, |ui| {
            if let Some((ok, ref msg)) = st.banner {
                subtle_card_frame().show(ui, |ui| {
                    ui.label(
                        RichText::new(msg)
                            .color(if ok { GREEN } else { ACCENT_RED })
                            .size(11.5),
                    );
                });
                ui.add_space(6.0);
            }

            match st.mode {
                RepMode::Library => {
                    let q_lower = st.lib_query.trim().to_ascii_lowercase();
                    let has_filter = !q_lower.is_empty()
                        || st.lib_volume.is_some()
                        || !st.lib_family.is_empty();
                    let matches_filter = |e: &crate::analysis::openings::OpeningEntry| -> bool {
                        if let Some(vol) = st.lib_volume {
                            if e.volume != vol {
                                return false;
                            }
                        }
                        if !st.lib_family.is_empty() && e.family != st.lib_family {
                            return false;
                        }
                        if !q_lower.is_empty() {
                            return e.name.to_ascii_lowercase().contains(&q_lower)
                                || e.eco.to_ascii_lowercase().contains(&q_lower)
                                || e.pgn.to_ascii_lowercase().contains(&q_lower);
                        }
                        true
                    };

                    let all_indices: Vec<usize> = catalog
                        .iter()
                        .enumerate()
                        .filter(|(_, e)| matches_filter(e))
                        .map(|(i, _)| i)
                        .collect();
                    let pop_indices: Vec<usize> = popular_opening_indices()
                        .iter()
                        .copied()
                        .filter(|&i| catalog.get(i).map(matches_filter).unwrap_or(false))
                        .collect();
                    let fav_indices: Vec<usize> = all_indices
                        .iter()
                        .copied()
                        .filter(|&i| catalog.get(i).map(|e| st.is_favorite(&e.pgn)).unwrap_or(false))
                        .collect();

                    ui.horizontal(|ui| {
                        ui.label(
                            RichText::new("OPENING LIBRARY")
                                .color(TEXT_MUTED)
                                .size(10.5)
                                .strong(),
                        );
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            ui.label(
                                RichText::new(format!(
                                    "{} / {} lines",
                                    all_indices.len(),
                                    catalog.len()
                                ))
                                .monospace()
                                .color(TEXT_SECONDARY)
                                .size(11.0),
                            );
                        });
                    });

                    ui.horizontal_wrapped(|ui| {
                        if ui
                            .selectable_label(
                                st.lib_section == LibrarySection::Favorites,
                                format!("Favorites ({})", fav_indices.len()),
                            )
                            .clicked()
                        {
                            st.lib_section = LibrarySection::Favorites;
                        }
                        if ui
                            .selectable_label(
                                st.lib_section == LibrarySection::Popular,
                                format!("Most Popular ({})", pop_indices.len()),
                            )
                            .clicked()
                        {
                            st.lib_section = LibrarySection::Popular;
                        }
                        if ui
                            .selectable_label(
                                st.lib_section == LibrarySection::All,
                                format!("All ({})", all_indices.len()),
                            )
                            .clicked()
                        {
                            st.lib_section = LibrarySection::All;
                        }
                        if st.lib_section == LibrarySection::Favorites && !fav_indices.is_empty() {
                            if ui
                                .small_button(format!("Import Favorites ({})", fav_indices.len()))
                                .clicked()
                            {
                                let fav_entries: Vec<_> = fav_indices
                                    .iter()
                                    .filter_map(|&i| catalog.get(i))
                                    .collect();
                                let col_str = if st.lib_import_color == Color::White {
                                    "white"
                                } else {
                                    "black"
                                };
                                match store.create_repertoire(
                                    "Favorite Openings",
                                    col_str,
                                    STARTING_FEN,
                                ) {
                                    Ok(rep) => {
                                        match import_opening_entries(store, rep.id, &fav_entries) {
                                            Ok(added) => {
                                                st.banner = Some((
                                                    true,
                                                    format!(
                                                        "Imported '{}' ({} lines, {} unique moves).",
                                                        rep.name,
                                                        fav_entries.len(),
                                                        added
                                                    ),
                                                ));
                                                st.mode = RepMode::Build;
                                                st.refresh(store, Some(rep.id));
                                            }
                                            Err(e) => {
                                                st.banner = Some((false, e.to_string()));
                                            }
                                        }
                                    }
                                    Err(e) => st.banner = Some((false, e.to_string())),
                                }
                            }
                        }
                    });

                    ui.add(
                        egui::TextEdit::singleline(&mut st.lib_query)
                            .hint_text("Search name, ECO (B12), or moves (1. e4 c6)...")
                            .desired_width(f32::INFINITY),
                    );

                    ui.horizontal_wrapped(|ui| {
                        if ui
                            .selectable_label(st.lib_volume.is_none(), "All")
                            .clicked()
                        {
                            st.lib_volume = None;
                        }
                        for (vol, lbl) in [
                            ('A', "A Flank"),
                            ('B', "B Semi-Open"),
                            ('C', "C Open"),
                            ('D', "D Closed"),
                            ('E', "E Indian"),
                        ] {
                            if ui
                                .selectable_label(st.lib_volume == Some(vol), lbl)
                                .clicked()
                            {
                                st.lib_volume = Some(vol);
                            }
                        }
                    });

                    ui.horizontal(|ui| {
                        ui.label(RichText::new("Family:").color(TEXT_SECONDARY).size(11.5));
                        let fam_lbl = if st.lib_family.is_empty() {
                            "All families".to_string()
                        } else {
                            st.lib_family.clone()
                        };
                        egui::ComboBox::from_id_salt("lib_family_combo")
                            .width((ui.available_width() - 64.0).max(160.0))
                            .selected_text(fam_lbl)
                            .show_ui(ui, |ui| {
                                ui.selectable_value(
                                    &mut st.lib_family,
                                    String::new(),
                                    "All families",
                                );
                                for (fam, cnt) in families {
                                    ui.selectable_value(
                                        &mut st.lib_family,
                                        fam.clone(),
                                        format!("{} ({})", fam, cnt),
                                    );
                                }
                            });
                        if ui.button("Reset").clicked() {
                            st.lib_query.clear();
                            st.lib_volume = None;
                            st.lib_family.clear();
                        }
                    });

                    let mut toggle_fav_pgn: Option<String> = None;

                    // selected opening preview + import actions
                    if let Some(sel_idx) = st.lib_selected_idx {
                        if let Some(entry) = catalog.get(sel_idx) {
                            let is_fav = st.is_favorite(&entry.pgn);
                            ui.add_space(6.0);
                            subtle_card_frame().show(ui, |ui| {
                                ui.set_min_width(ui.available_width());
                                ui.horizontal_wrapped(|ui| {
                                    ui.label(
                                        RichText::new(&entry.eco)
                                            .monospace()
                                            .color(INFO_BLUE)
                                            .strong(),
                                    );
                                    ui.label(
                                        RichText::new(&entry.name)
                                            .color(TEXT_PRIMARY)
                                            .strong()
                                            .size(12.5),
                                    );
                                    let star_resp =
                                        favorite_star_button(ui, ("preview_star", sel_idx), is_fav);
                                    let lbl_resp = ui
                                        .add(
                                            egui::Button::new(
                                                RichText::new(if is_fav {
                                                    "Favorited"
                                                } else {
                                                    "Favorite"
                                                })
                                                .color(if is_fav {
                                                    egui::Color32::from_rgb(0xF5, 0xB8, 0x2E)
                                                } else {
                                                    TEXT_MUTED
                                                })
                                                .size(10.5),
                                            )
                                            .frame(false),
                                        )
                                        .on_hover_cursor(egui::CursorIcon::PointingHand);
                                    if star_resp.clicked() || lbl_resp.clicked() {
                                        toggle_fav_pgn = Some(entry.pgn.clone());
                                    }
                                });
                                ui.label(
                                    RichText::new(&entry.pgn)
                                        .monospace()
                                        .color(TEXT_SECONDARY)
                                        .size(11.0),
                                );
                                ui.horizontal(|ui| {
                                    ui.label(RichText::new("Side:").color(TEXT_MUTED).size(11.0));
                                    ui.selectable_value(
                                        &mut st.lib_import_color,
                                        Color::White,
                                        "White",
                                    );
                                    ui.selectable_value(
                                        &mut st.lib_import_color,
                                        Color::Black,
                                        "Black",
                                    );
                                });
                                let fam_entries: Vec<_> = catalog
                                    .iter()
                                    .filter(|e| e.family == entry.family)
                                    .collect();
                                let col_str = if st.lib_import_color == Color::White {
                                    "white"
                                } else {
                                    "black"
                                };
                                ui.horizontal_wrapped(|ui| {
                                    if let Some(ref rep) = st.active_rep.clone() {
                                        if ui
                                            .button(format!("Add Line to '{}'", rep.name))
                                            .clicked()
                                        {
                                            match import_opening_entries(store, rep.id, &[entry]) {
                                                Ok(added) => {
                                                    st.banner = Some((
                                                        true,
                                                        format!(
                                                            "Added {} ({} new move(s)) to '{}'.",
                                                            entry.name, added, rep.name
                                                        ),
                                                    ));
                                                    st.load_rep(store, rep.id);
                                                }
                                                Err(e) => {
                                                    st.banner = Some((false, e.to_string()));
                                                }
                                            }
                                        }
                                    }
                                    if ui.button("New Repertoire from Line").clicked() {
                                        match store.create_repertoire(
                                            &entry.name,
                                            col_str,
                                            STARTING_FEN,
                                        ) {
                                            Ok(rep) => {
                                                let added =
                                                    import_opening_entries(store, rep.id, &[entry])
                                                        .unwrap_or(0);
                                                st.banner = Some((
                                                    true,
                                                    format!(
                                                        "Created '{}' with {} move(s).",
                                                        rep.name, added
                                                    ),
                                                ));
                                                st.mode = RepMode::Build;
                                                st.refresh(store, Some(rep.id));
                                            }
                                            Err(e) => st.banner = Some((false, e.to_string())),
                                        }
                                    }
                                    if ui
                                        .add(primary_button(&format!(
                                            "Import '{}' Family ({} lines)",
                                            entry.family,
                                            fam_entries.len()
                                        )))
                                        .clicked()
                                    {
                                        match store.create_repertoire(
                                            &entry.family,
                                            col_str,
                                            STARTING_FEN,
                                        ) {
                                            Ok(rep) => {
                                                match import_opening_entries(
                                                    store,
                                                    rep.id,
                                                    &fam_entries,
                                                ) {
                                                    Ok(added) => {
                                                        st.banner = Some((
                                                            true,
                                                            format!(
                                                                "Imported '{}' ({} lines, {} unique moves).",
                                                                rep.name,
                                                                fam_entries.len(),
                                                                added
                                                            ),
                                                        ));
                                                        st.mode = RepMode::Build;
                                                        st.refresh(store, Some(rep.id));
                                                    }
                                                    Err(e) => {
                                                        st.banner = Some((false, e.to_string()));
                                                    }
                                                }
                                            }
                                            Err(e) => st.banner = Some((false, e.to_string())),
                                        }
                                    }
                                });
                            });
                        }
                    }

                    ui.add_space(6.0);
                    ui.separator();

                    enum LibRow {
                        Header(&'static str, usize, egui::Color32),
                        EmptyHint(&'static str),
                        Entry(usize),
                    }

                    let fav_gold = egui::Color32::from_rgb(0xF5, 0xB8, 0x2E);
                    let mut rows: Vec<LibRow> = Vec::with_capacity(
                        fav_indices.len() + pop_indices.len() + all_indices.len() + 6,
                    );
                    match st.lib_section {
                        LibrarySection::Favorites => {
                            rows.push(LibRow::Header("FAVORITES", fav_indices.len(), fav_gold));
                            if fav_indices.is_empty() {
                                rows.push(LibRow::EmptyHint(
                                    "No favorites yet. Click the star on any opening in Most Popular or All.",
                                ));
                            } else {
                                rows.extend(fav_indices.iter().copied().map(LibRow::Entry));
                            }
                        }
                        LibrarySection::Popular => {
                            rows.push(LibRow::Header("MOST POPULAR", pop_indices.len(), INFO_BLUE));
                            if pop_indices.is_empty() {
                                rows.push(LibRow::EmptyHint(
                                    "No popular openings match the current filter.",
                                ));
                            } else {
                                rows.extend(pop_indices.iter().copied().map(LibRow::Entry));
                            }
                        }
                        LibrarySection::All => {
                            rows.push(LibRow::Header("FAVORITES", fav_indices.len(), fav_gold));
                            if fav_indices.is_empty() {
                                rows.push(LibRow::EmptyHint(if has_filter {
                                    "No favorites match current filter."
                                } else {
                                    "Click the star on any opening to pin it to Favorites."
                                }));
                            } else {
                                rows.extend(fav_indices.iter().copied().map(LibRow::Entry));
                            }
                            rows.push(LibRow::Header("MOST POPULAR", pop_indices.len(), INFO_BLUE));
                            if pop_indices.is_empty() {
                                rows.push(LibRow::EmptyHint(
                                    "No popular openings match current filter.",
                                ));
                            } else {
                                rows.extend(pop_indices.iter().copied().map(LibRow::Entry));
                            }
                            rows.push(LibRow::Header(
                                "ALL OPENINGS (A00-E99)",
                                all_indices.len(),
                                TEXT_MUTED,
                            ));
                            if all_indices.is_empty() {
                                rows.push(LibRow::EmptyHint(
                                    "No openings match current filter.",
                                ));
                            } else {
                                rows.extend(all_indices.iter().copied().map(LibRow::Entry));
                            }
                        }
                    }

                    let mut clicked_entry: Option<usize> = None;
                    egui::ScrollArea::vertical()
                        .id_salt("opening_lib_rows")
                        .show_rows(ui, 26.0, rows.len(), |ui, range| {
                            for row_i in range {
                                match rows[row_i] {
                                    LibRow::Header(title, count, accent) => {
                                        egui::Frame::new()
                                            .fill(BG_SURFACE)
                                            .inner_margin(egui::Margin::symmetric(6, 4))
                                            .show(ui, |ui| {
                                                ui.set_min_width(ui.available_width());
                                                ui.horizontal(|ui| {
                                                    ui.label(
                                                        RichText::new(title)
                                                            .color(accent)
                                                            .size(10.5)
                                                            .strong(),
                                                    );
                                                    ui.with_layout(
                                                        egui::Layout::right_to_left(
                                                            egui::Align::Center,
                                                        ),
                                                        |ui| {
                                                            ui.label(
                                                                RichText::new(count.to_string())
                                                                    .monospace()
                                                                    .color(TEXT_MUTED)
                                                                    .size(10.0),
                                                            );
                                                        },
                                                    );
                                                });
                                            });
                                    }
                                    LibRow::EmptyHint(text) => {
                                        ui.horizontal(|ui| {
                                            ui.add_space(8.0);
                                            ui.label(
                                                RichText::new(text)
                                                    .color(TEXT_MUTED)
                                                    .size(11.0),
                                            );
                                        });
                                    }
                                    LibRow::Entry(cat_idx) => {
                                        let entry = &catalog[cat_idx];
                                        let is_fav = st.is_favorite(&entry.pgn);
                                        let selected = st.lib_selected_idx == Some(cat_idx);
                                        let bg = if selected {
                                            BG_ELEVATED
                                        } else {
                                            egui::Color32::TRANSPARENT
                                        };
                                        ui.push_id(("lib_entry_row", row_i, cat_idx), |ui| {
                                            egui::Frame::new()
                                                .fill(bg)
                                                .stroke(Stroke::new(
                                                    if selected { 1.0 } else { 0.0 },
                                                    if selected { ACCENT_RED } else { BORDER_SUBTLE },
                                                ))
                                                .corner_radius(CornerRadius::same(4))
                                                .inner_margin(egui::Margin::symmetric(6, 2))
                                                .show(ui, |ui| {
                                                    ui.set_min_width(ui.available_width());
                                                    ui.horizontal(|ui| {
                                                        if favorite_star_button(
                                                            ui,
                                                            ("row_star", row_i, cat_idx),
                                                            is_fav,
                                                        )
                                                        .clicked()
                                                        {
                                                            toggle_fav_pgn =
                                                                Some(entry.pgn.clone());
                                                        }
                                                        let (row_rect, row_resp) = ui
                                                            .allocate_exact_size(
                                                                egui::vec2(
                                                                    ui.available_width().max(40.0),
                                                                    22.0,
                                                                ),
                                                                egui::Sense::click(),
                                                            );
                                                        let row_resp = row_resp.on_hover_cursor(
                                                            egui::CursorIcon::PointingHand,
                                                        );
                                                        ui.scope_builder(
                                                            egui::UiBuilder::new()
                                                                .max_rect(row_rect),
                                                            |ui| {
                                                                ui.horizontal_centered(|ui| {
                                                                    ui.add(
                                                                        egui::Label::new(
                                                                            RichText::new(
                                                                                &entry.eco,
                                                                            )
                                                                            .monospace()
                                                                            .color(INFO_BLUE)
                                                                            .size(11.0),
                                                                        )
                                                                        .selectable(false),
                                                                    );
                                                                    let ply_reserve = 34.0;
                                                                    let name_w = (ui
                                                                        .available_width()
                                                                        - ply_reserve)
                                                                        .max(40.0);
                                                                    ui.allocate_ui_with_layout(
                                                                        egui::vec2(name_w, 20.0),
                                                                        egui::Layout::left_to_right(
                                                                            egui::Align::Center,
                                                                        ),
                                                                        |ui| {
                                                                            ui.add(
                                                                                egui::Label::new(
                                                                                    RichText::new(
                                                                                        &entry.name,
                                                                                    )
                                                                                    .color(
                                                                                        TEXT_PRIMARY,
                                                                                    )
                                                                                    .size(11.5),
                                                                                )
                                                                                .truncate()
                                                                                .selectable(false),
                                                                            );
                                                                        },
                                                                    );
                                                                    ui.with_layout(
                                                                        egui::Layout::right_to_left(
                                                                            egui::Align::Center,
                                                                        ),
                                                                        |ui| {
                                                                            ui.add(
                                                                                egui::Label::new(
                                                                                    RichText::new(
                                                                                        format!(
                                                                                            "{}p",
                                                                                            entry.ply_count
                                                                                        ),
                                                                                    )
                                                                                    .monospace()
                                                                                    .color(
                                                                                        TEXT_MUTED,
                                                                                    )
                                                                                    .size(10.5),
                                                                                )
                                                                                .selectable(false),
                                                                            );
                                                                        },
                                                                    );
                                                                });
                                                            },
                                                        );
                                                        if row_resp.clicked() {
                                                            clicked_entry = Some(cat_idx);
                                                        }
                                                    });
                                                });
                                        });
                                    }
                                }
                            }
                        });
                    if let Some(pgn) = toggle_fav_pgn {
                        st.toggle_favorite(store, &pgn);
                    }
                    if let Some(cat_idx) = clicked_entry {
                        st.select_library_entry(cat_idx);
                    }
                }
                RepMode::Build => {
                    egui::ScrollArea::vertical()
                        .id_salt("rep_build_scroll")
                        .auto_shrink([false, false])
                        .show(ui, |ui| {
                            if st.active_rep.is_none() {
                                studio_card_elevated(p).show(ui, |ui| {
                                    ui.label(display_text("Opening Repertoires", 18.0).color(p.text_primary).strong());
                                    ui.add_space(4.0);
                                    ui.label(
                                        RichText::new("Create a repertoire, import a PGN, or browse the Openings catalog to build your lines.")
                                            .color(p.text_secondary)
                                            .size(12.5),
                                    );
                                    ui.add_space(8.0);
                                    ui.horizontal(|ui| {
                                        if ui.add(primary_button("Browse Openings")).clicked() {
                                            st.mode = RepMode::Library;
                                        }
                                        if ui.button("Create Repertoire").clicked() {
                                            st.show_new = true;
                                        }
                                    });
                                });
                                return;
                            }

                            // 1. Mastery & Coverage Header Card
                            let (mastered, learning, total_user, gap_count) = st.mastery_stats();
                            let due_cnt = st.active_rep.as_ref().map(|r| r.due_count).unwrap_or(0);
                            let mastery_pct = if total_user > 0 {
                                ((mastered as f64 / total_user as f64) * 100.0).round() as usize
                            } else {
                                0
                            };
                            let rep_title = st
                                .active_rep
                                .as_ref()
                                .map(|r| r.name.clone())
                                .unwrap_or_default();
                            let rep_side = st
                                .active_rep
                                .as_ref()
                                .map(|r| r.color.clone())
                                .unwrap_or_else(|| "white".to_string());

                            studio_card_elevated(p).show(ui, |ui| {
                                ui.horizontal(|ui| {
                                    ui.vertical(|ui| {
                                        section_kicker(ui, p, &format!("{} REPERTOIRE", rep_side));
                                        ui.label(display_text(&rep_title, 16.5).color(p.text_primary).strong());
                                    });
                                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                        ui.label(
                                            display_text(format!("{}%", mastery_pct), 26.0)
                                                .color(if mastery_pct >= 70 { p.green } else { p.text_primary })
                                                .strong(),
                                        );
                                    });
                                });
                                ui.add_space(6.0);
                                // 3-segment mastery bar (Mastered / Learning / Unseen)
                                let bar_w = ui.available_width().max(80.0);
                                let (bar_r, _) = ui.allocate_exact_size(egui::vec2(bar_w, 7.0), egui::Sense::hover());
                                let bp = ui.painter_at(bar_r);
                                bp.rect_filled(bar_r, CornerRadius::same(4), p.bg_surface);
                                if total_user > 0 {
                                    let m_w = bar_r.width() * (mastered as f32 / total_user as f32);
                                    let l_w = bar_r.width() * (learning as f32 / total_user as f32);
                                    if m_w > 0.5 {
                                        bp.rect_filled(
                                            egui::Rect::from_min_size(bar_r.min, egui::vec2(m_w, bar_r.height())),
                                            CornerRadius::same(4),
                                            p.green,
                                        );
                                    }
                                    if l_w > 0.5 {
                                        bp.rect_filled(
                                            egui::Rect::from_min_size(
                                                egui::pos2(bar_r.left() + m_w, bar_r.top()),
                                                egui::vec2(l_w, bar_r.height()),
                                            ),
                                            CornerRadius::same(4),
                                            p.info_blue,
                                        );
                                    }
                                }
                                ui.add_space(6.0);
                                ui.horizontal_wrapped(|ui| {
                                    ui.label(
                                        RichText::new(format!(
                                            "{}/{} mastered  |  {} due  |  {} gaps",
                                            mastered, total_user, due_cnt, gap_count
                                        ))
                                        .monospace()
                                        .color(p.text_secondary)
                                        .size(11.5),
                                    );
                                });
                                ui.add_space(8.0);
                                ui.horizontal_wrapped(|ui| {
                                    let train_lbl = if due_cnt > 0 {
                                        format!("Train {} Due", due_cnt)
                                    } else {
                                        "Practice All Lines".to_string()
                                    };
                                    if ui.add(primary_button(&train_lbl)).clicked() {
                                        st.start_training(store, due_cnt == 0);
                                    }
                                    if gap_count > 0 {
                                        if ui.button(format!("Jump to Next Gap ({})", gap_count)).clicked() {
                                            st.jump_to_next_gap();
                                        }
                                    }
                                });
                            });

                            ui.add_space(8.0);

                            // 2. Position Moves + Gap Indicator
                            let cur_key = normalize_fen_key(&build_fen);
                            let children: Vec<RepertoireNode> = st
                                .nodes
                                .iter()
                                .filter(|n| n.fen_key == cur_key)
                                .cloned()
                                .collect();
                            let incoming_transpositions = st
                                .nodes
                                .iter()
                                .filter(|n| normalize_fen_key(&n.next_fen) == cur_key)
                                .count();
                            let is_user_turn = turn_color_str(&build_fen) == rep_side;

                            studio_card_elevated(p).show(ui, |ui| {
                                ui.horizontal(|ui| {
                                    section_kicker(ui, p, &format!("PREPARED MOVES ({})", children.len()));
                                    if incoming_transpositions >= 2 {
                                        badge_chip(
                                            ui,
                                            &format!("{} transpositions", incoming_transpositions),
                                            p.info_blue,
                                            egui::Color32::from_rgba_unmultiplied(0x58, 0xA6, 0xFF, 28),
                                        );
                                    }
                                });
                                ui.add_space(4.0);
                                if is_user_turn && children.is_empty() && st.hist_idx > 0 {
                                    badge_chip(
                                        ui,
                                        "Gap: no prepared response here yet",
                                        p.amber,
                                        egui::Color32::from_rgba_unmultiplied(0xD2, 0x99, 0x22, 34),
                                    );
                                    ui.add_space(4.0);
                                }
                                ui.add(
                                    egui::TextEdit::singleline(&mut st.comment_draft)
                                        .hint_text("Optional note for next added move...")
                                        .desired_width(f32::INFINITY),
                                );
                                ui.add_space(4.0);
                                if children.is_empty() {
                                    ui.label(
                                        RichText::new("Play a move on the board or click a candidate in Explorer below to add it.")
                                            .color(p.text_muted)
                                            .size(12.0),
                                    );
                                } else {
                                    for node in &children {
                                        ui.horizontal(|ui| {
                                            let dot_col = if node.reps >= 2 {
                                                p.green
                                            } else if node.reps == 1 {
                                                p.info_blue
                                            } else {
                                                p.text_muted
                                            };
                                            let (dr, _) = ui.allocate_exact_size(egui::vec2(10.0, 14.0), egui::Sense::hover());
                                            ui.painter().circle_filled(dr.center(), 3.5, dot_col);

                                            let label = if node.comment.is_empty() {
                                                node.move_san.clone()
                                            } else {
                                                format!("{}  -  {}", node.move_san, node.comment)
                                            };
                                            if ui
                                                .button(RichText::new(label).monospace().size(12.5))
                                                .clicked()
                                            {
                                                st.history.truncate(st.hist_idx + 1);
                                                st.history.push(HistEntry {
                                                    fen: node.next_fen.clone(),
                                                    last_move: split_uci(&node.move_uci),
                                                });
                                                st.hist_idx = st.history.len() - 1;
                                            }
                                            if ui.small_button("x").clicked() {
                                                if let Some(ref rep) = st.active_rep {
                                                    let _ = store.delete_repertoire_node(rep.id, node.id);
                                                    st.nodes.retain(|n| n.id != node.id);
                                                    if let Ok(Some(updated)) = store.get_repertoire(rep.id) {
                                                        st.active_rep = Some(updated);
                                                    }
                                                }
                                            }
                                        });
                                    }
                                }
                            });

                            ui.add_space(8.0);
                            studio_card_elevated(p).show(ui, |ui| {
                                section_kicker(ui, p, "EXPLORER (CLICK ANY MOVE TO ADD)");
                                ui.add_space(4.0);
                                if let ExplorerAction::SelectMove(mv) = st.explorer.render(
                                    ui,
                                    ctx,
                                    store,
                                    &build_fen,
                                    Some("Click to add to repertoire"),
                                    false,
                                ) {
                                    pending_explorer_uci = Some(mv.uci);
                                }
                            });
                        });
                }
                RepMode::Train => {
                    let active_train = st.due_queue.get(st.train_idx).cloned();
                    let acc = if st.train_practiced > 0 {
                        ((st.train_correct as f64 / st.train_practiced as f64) * 100.0).round()
                            as usize
                    } else {
                        0
                    };
                    let due_cnt = st.active_rep.as_ref().map(|r| r.due_count).unwrap_or(0);
                    let (_, _, total_user, _) = st.mastery_stats();

                    egui::ScrollArea::vertical()
                        .id_salt("rep_train_scroll")
                        .auto_shrink([false, false])
                        .show(ui, |ui| {
                            studio_card_elevated(p).show(ui, |ui| {
                                ui.horizontal(|ui| {
                                    section_kicker(ui, p, "REPERTOIRE TRAINER");
                                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                        let mut auto_n = st.train_auto_next;
                                        if ui.checkbox(&mut auto_n, "Auto-next").changed() {
                                            st.train_auto_next = auto_n;
                                            if !auto_n {
                                                st.train_pending_next_at = None;
                                            }
                                        }
                                    });
                                });
                                ui.add_space(6.0);
                                ui.horizontal(|ui| {
                                    if ui
                                        .selectable_label(!st.train_all_mode, format!("Due Only ({})", due_cnt))
                                        .clicked()
                                    {
                                        st.start_training(store, false);
                                    }
                                    if ui
                                        .selectable_label(st.train_all_mode, format!("Practice All ({})", total_user))
                                        .clicked()
                                    {
                                        st.start_training(store, true);
                                    }
                                });
                                ui.add_space(8.0);
                                ui.columns(3, |cols| {
                                    cols[0].vertical(|ui| {
                                        section_kicker(ui, p, "STREAK");
                                        ui.label(
                                            display_text(format!("{}", st.train_streak), 24.0)
                                                .color(if st.train_streak > 0 { p.green } else { p.text_primary })
                                                .strong(),
                                        );
                                    });
                                    cols[1].vertical(|ui| {
                                        section_kicker(ui, p, "ACCURACY");
                                        ui.label(
                                            display_text(format!("{}%", acc), 24.0)
                                                .color(p.text_primary)
                                                .strong(),
                                        );
                                    });
                                    cols[2].vertical(|ui| {
                                        section_kicker(ui, p, "PROGRESS");
                                        let prog_txt = if st.due_queue.is_empty() {
                                            "Done".to_string()
                                        } else {
                                            format!("{}/{}", st.train_idx + 1, st.due_queue.len())
                                        };
                                        ui.label(display_text(prog_txt, 24.0).color(p.text_primary).strong());
                                    });
                                });
                                if !st.due_queue.is_empty() {
                                    ui.add_space(6.0);
                                    let frac = st.train_idx as f32 / st.due_queue.len().max(1) as f32;
                                    ui.add(egui::ProgressBar::new(frac));
                                }
                            });

                            ui.add_space(8.0);
                            studio_card_elevated(p).show(ui, |ui| {
                                if let Some(ref node) = active_train {
                                    let (prompt, prompt_col) = if st.train_answered == 1 {
                                        (
                                            format!("Correct! Prepared move: {}", node.move_san),
                                            p.green,
                                        )
                                    } else if st.train_answered == 2 {
                                        (
                                            format!("Missed. Prepared move is {}", node.move_san),
                                            p.accent,
                                        )
                                    } else {
                                        (
                                            format!(
                                                "Your turn ({}). Play your prepared move.",
                                                turn_color_str(&node.fen)
                                            ),
                                            p.text_primary,
                                        )
                                    };
                                    ui.label(display_text(prompt, 15.0).color(prompt_col).strong());
                                    if st.train_answered != 0 && !node.comment.is_empty() {
                                        ui.add_space(4.0);
                                        ui.label(RichText::new(&node.comment).color(p.text_secondary).size(12.5));
                                    }

                                    ui.add_space(8.0);
                                    if st.train_answered == 0 {
                                        ui.horizontal(|ui| {
                                            if ui.button("Hint (Highlight Piece)").clicked() {
                                                st.train_show_hint = true;
                                            }
                                            if ui.button("Peek Move").clicked() {
                                                st.train_peek = true;
                                            }
                                        });
                                    } else {
                                        ui.label(
                                            RichText::new("Rate recall (or press 1-4):")
                                                .color(p.text_muted)
                                                .size(11.5),
                                        );
                                        ui.add_space(4.0);
                                        ui.horizontal_wrapped(|ui| {
                                            for (r, lbl, col) in [
                                                (1u8, "1 Again", ACCENT_RED),
                                                (2, "2 Hard", egui::Color32::from_rgb(0xFB, 0x92, 0x3C)),
                                                (3, "3 Good", GREEN),
                                                (4, "4 Easy", INFO_BLUE),
                                            ] {
                                                if ui
                                                    .button(RichText::new(lbl).color(col).strong())
                                                    .clicked()
                                                {
                                                    st.apply_rating(store, r);
                                                }
                                            }
                                        });
                                    }
                                } else {
                                    ui.label(
                                        display_text("Session Complete", 17.0)
                                            .color(p.green)
                                            .strong(),
                                    );
                                    ui.add_space(4.0);
                                    ui.label(
                                        RichText::new(format!(
                                            "Practiced {} moves ({}% accuracy, best streak {}).",
                                            st.train_practiced, acc, st.train_best_streak
                                        ))
                                        .color(p.text_secondary)
                                        .size(12.5),
                                    );
                                    ui.add_space(8.0);
                                    ui.horizontal(|ui| {
                                        if total_user > 0
                                            && ui.add(primary_button("Practice All Again")).clicked()
                                        {
                                            st.start_training(store, true);
                                        }
                                        if ui.button("Back to Builder").clicked() {
                                            st.mode = RepMode::Build;
                                        }
                                    });
                                }
                            });
                        });
                }
            }
        });

    egui::CentralPanel::default()
        .frame(egui::Frame::new().fill(BG_BASE).inner_margin(egui::Margin::same(10)))
        .show(ui, |ui| match st.mode {
            RepMode::Library => {
                let entry_ref = st.lib_selected_idx.and_then(|i| catalog.get(i));
                let disp = st
                    .lib_history
                    .get(st.lib_hist_idx)
                    .cloned()
                    .unwrap_or(HistEntry {
                        fen: STARTING_FEN.to_string(),
                        last_move: None,
                    });
                let title = entry_ref
                    .map(|e| format!("{} - {}", e.eco, e.name))
                    .unwrap_or_else(|| "Select an opening".to_string());
                let spd = st.lib_speed_label();
                let props = BoardProps {
                    id_salt: "repertoire_library_board",
                    fen: &disp.fen,
                    orientation: st.lib_import_color,
                    theme: board_theme,
                    last_move: disp.last_move,
                    highlights: &[],
                    arrows: &[],
                    eval_cp: None,
                    eval_mate: None,
                    show_eval_bar: false,
                    grade_badge: None,
                    white_player: PlayerStrip {
                        name: if st.lib_import_color == Color::White {
                            &title
                        } else {
                            "Opponent"
                        },
                        elo: None,
                        clock: None,
                        accuracy: None,
                        color: Color::White,
                    },
                    black_player: PlayerStrip {
                        name: if st.lib_import_color == Color::Black {
                            &title
                        } else {
                            "Opponent"
                        },
                        elo: None,
                        clock: None,
                        accuracy: None,
                        color: Color::Black,
                    },
                    can_move: false,
                    is_exploring: false,
                    can_prev: st.lib_hist_idx > 0,
                    can_next: st.lib_hist_idx + 1 < st.lib_history.len(),
                    show_autoplay: true,
                    is_playing: st.lib_autoplay,
                    autoplay_speed_label: Some(spd),
                    max_board_size: 1200.0,
                };
                let act = render_board_stage(ui, pieces, &props, &mut st.board);
                if act.first {
                    st.stop_lib_autoplay();
                    st.lib_hist_idx = 0;
                } else if act.prev && st.lib_hist_idx > 0 {
                    st.stop_lib_autoplay();
                    st.lib_hist_idx -= 1;
                } else if act.next && st.lib_hist_idx + 1 < st.lib_history.len() {
                    st.stop_lib_autoplay();
                    st.lib_hist_idx += 1;
                } else if act.last {
                    st.stop_lib_autoplay();
                    st.lib_hist_idx = st.lib_history.len().saturating_sub(1);
                }
                if act.toggle_play {
                    st.toggle_lib_autoplay(ctx);
                }
                if act.cycle_speed {
                    st.lib_autoplay_speed = (st.lib_autoplay_speed + 1) % 3;
                }
                if act.flip {
                    st.lib_import_color = !st.lib_import_color;
                }
            }
            RepMode::Build | RepMode::Train => {
                let active_train = if st.mode == RepMode::Train {
                    st.due_queue.get(st.train_idx).cloned()
                } else {
                    None
                };
                let display_fen = active_train
                    .as_ref()
                    .map(|n| n.fen.clone())
                    .unwrap_or_else(|| build_fen.clone());
                let display_last = if st.mode == RepMode::Train {
                    None
                } else {
                    build_last
                };
                let orientation = st
                    .active_rep
                    .as_ref()
                    .map(|r| {
                        if r.color == "black" {
                            Color::Black
                        } else {
                            Color::White
                        }
                    })
                    .unwrap_or(Color::White);
                let mut highlights = Vec::new();
                let mut arrows = Vec::new();
                if st.mode == RepMode::Train {
                    if let Some(ref node) = active_train {
                        if st.train_show_hint && st.train_answered == 0 {
                            if let Some((from, _)) = split_uci(&node.move_uci) {
                                highlights.push((from, square_highlight_color("hint")));
                            }
                        }
                        if st.train_peek || st.train_answered == 2 {
                            if let Some(a) = BoardArrow::from_uci(&node.move_uci, green_arrow_color()) {
                                arrows.push(a);
                            }
                        }
                    }
                }
                let rep_name = st
                    .active_rep
                    .as_ref()
                    .map(|r| r.name.clone())
                    .unwrap_or_else(|| "Repertoire".to_string());
                let props = BoardProps {
                    id_salt: "repertoire_board",
                    fen: &display_fen,
                    orientation,
                    theme: board_theme,
                    last_move: display_last,
                    highlights: &highlights,
                    arrows: &arrows,
                    eval_cp: None,
                    eval_mate: None,
                    show_eval_bar: false,
                    grade_badge: None,
                    white_player: PlayerStrip {
                        name: if orientation == Color::White {
                            &rep_name
                        } else {
                            "Opponent"
                        },
                        elo: None,
                        clock: None,
                        accuracy: None,
                        color: Color::White,
                    },
                    black_player: PlayerStrip {
                        name: if orientation == Color::Black {
                            &rep_name
                        } else {
                            "Opponent"
                        },
                        elo: None,
                        clock: None,
                        accuracy: None,
                        color: Color::Black,
                    },
                    can_move: st.active_rep.is_some()
                        && (st.mode == RepMode::Build
                            || (active_train.is_some() && st.train_answered == 0)),
                    is_exploring: false,
                    can_prev: st.mode == RepMode::Build && st.hist_idx > 0,
                    can_next: st.mode == RepMode::Build && st.hist_idx + 1 < st.history.len(),
                    show_autoplay: false,
                    is_playing: false,
                    autoplay_speed_label: None,
                    max_board_size: 1200.0,
                };
                let b_actions = render_board_stage(ui, pieces, &props, &mut st.board);
                if b_actions.first {
                    st.hist_idx = 0;
                } else if b_actions.prev && st.hist_idx > 0 {
                    st.hist_idx -= 1;
                } else if b_actions.next && st.hist_idx + 1 < st.history.len() {
                    st.hist_idx += 1;
                } else if b_actions.last {
                    st.hist_idx = st.history.len().saturating_sub(1);
                }

                if let Some(pm) = b_actions.user_move {
                    if st.mode == RepMode::Build {
                        if let (Some(rep), Ok(board)) =
                            (st.active_rep.clone(), parse_fen(&build_fen))
                        {
                            if let Some(mv) = find_legal_move(&board, pm.from, pm.to, pm.promotion)
                            {
                                let uci = mv.to_uci(CastlingMode::Standard).to_string();
                                match add_repertoire_move(
                                    store,
                                    rep.id,
                                    &build_fen,
                                    &uci,
                                    &st.comment_draft,
                                ) {
                                    Ok((node, _)) => {
                                        audio.play_san(Some(&node.move_san));
                                        st.comment_draft.clear();
                                        let last_mv = split_uci(&node.move_uci);
                                        let next_fen = node.next_fen.clone();
                                        if let Some(slot) =
                                            st.nodes.iter_mut().find(|n| n.id == node.id)
                                        {
                                            *slot = node;
                                        } else {
                                            st.nodes.push(node);
                                        }
                                        if let Ok(Some(updated_rep)) = store.get_repertoire(rep.id)
                                        {
                                            if let Some(rslot) =
                                                st.reps.iter_mut().find(|r| r.id == updated_rep.id)
                                            {
                                                *rslot = updated_rep.clone();
                                            }
                                            st.active_rep = Some(updated_rep);
                                        }
                                        st.history.truncate(st.hist_idx + 1);
                                        st.history.push(HistEntry {
                                            fen: next_fen,
                                            last_move: last_mv,
                                        });
                                        st.hist_idx = st.history.len() - 1;
                                    }
                                    Err(e) => st.banner = Some((false, e.to_string())),
                                }
                            }
                        }
                    } else if let Some(ref node) = active_train {
                        let Ok(board) = parse_fen(&node.fen) else {
                            return;
                        };
                        if let Some(mv) = find_legal_move(&board, pm.from, pm.to, pm.promotion) {
                            let played_uci = mv.to_uci(CastlingMode::Standard).to_string();
                            st.train_practiced += 1;
                            st.train_show_hint = false;
                            st.train_peek = false;
                            if played_uci == node.move_uci
                                || played_uci[..4]
                                    == node.move_uci[..4.min(node.move_uci.len())]
                            {
                                audio.play(crate::audio::SoundKind::Correct);
                                st.train_answered = 1;
                                st.train_correct += 1;
                                st.train_streak += 1;
                                if st.train_streak > st.train_best_streak {
                                    st.train_best_streak = st.train_streak;
                                }
                                if st.train_auto_next {
                                    st.train_pending_next_at =
                                        Some(Instant::now() + Duration::from_millis(650));
                                    ctx.request_repaint_after(Duration::from_millis(80));
                                }
                                st.banner = Some((
                                    true,
                                    format!("Correct: {}.", node.move_san),
                                ));
                            } else {
                                audio.play(crate::audio::SoundKind::Wrong);
                                st.train_answered = 2;
                                st.train_wrong += 1;
                                st.train_streak = 0;
                                st.train_pending_next_at = None;
                                st.banner = Some((
                                    false,
                                    format!(
                                        "Expected {}. Rate recall (1-4) to schedule it.",
                                        node.move_san
                                    ),
                                ));
                            }
                        }
                    }
                }
            }
        });

    if let Some(uci) = pending_explorer_uci {
        if let (Some(rep), Ok(board)) = (st.active_rep.clone(), parse_fen(&build_fen)) {
            if uci_to_move(&board, &uci).is_some() {
                if let Ok((node, _)) =
                    add_repertoire_move(store, rep.id, &build_fen, &uci, &st.comment_draft)
                {
                    audio.play_san(Some(&node.move_san));
                    st.comment_draft.clear();
                    let next_fen = node.next_fen.clone();
                    let last_mv = split_uci(&node.move_uci);
                    if let Some(slot) = st.nodes.iter_mut().find(|n| n.id == node.id) {
                        *slot = node;
                    } else {
                        st.nodes.push(node);
                    }
                    if let Ok(Some(updated)) = store.get_repertoire(rep.id) {
                        st.active_rep = Some(updated);
                    }
                    st.history.truncate(st.hist_idx + 1);
                    st.history.push(HistEntry {
                        fen: next_fen,
                        last_move: last_mv,
                    });
                    st.hist_idx = st.history.len() - 1;
                }
            }
        }
    }
}
