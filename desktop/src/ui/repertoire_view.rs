use std::sync::Arc;

use egui::{Context, RichText, Ui};
use shakmaty::{CastlingMode, Color, Square};

use crate::analysis::repertoire::{
    add_repertoire_move, compute_repertoire_srs, export_repertoire_pgn, import_repertoire_pgn,
};
use crate::chess_util::{
    find_legal_move, normalize_fen_key, parse_fen, pos_to_fen, split_uci, turn_color_str,
    uci_to_move,
};
use crate::config::{BoardTheme, STARTING_FEN};
use crate::db::store::Store;
use crate::models::{RepertoireNode, RepertoireSummary};
use crate::audio::AudioPlayer;
use crate::ui::board::{
    green_arrow_color, render_board_stage, BoardArrow, BoardInteraction, BoardProps, PlayerStrip,
};
use crate::ui::explorer_panel::{ExplorerAction, ExplorerWidgetState};
use crate::ui::pieces::PieceTextures;
use crate::ui::theme::{primary_button, subtle_card_frame, ACCENT_RED, GREEN, INFO_BLUE, TEXT_MUTED, TEXT_PRIMARY, TEXT_SECONDARY};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RepMode {
    Build,
    Train,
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
}

impl Default for RepertoireViewState {
    fn default() -> Self {
        Self {
            reps: Vec::new(),
            selected_id: None,
            active_rep: None,
            nodes: Vec::new(),
            mode: RepMode::Build,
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
        }
    }
}

impl RepertoireViewState {
    pub fn refresh(&mut self, store: &Store, pick_id: Option<i64>) {
        self.loaded = true;
        match store.list_repertoires() {
            Ok(list) => {
                self.reps = list;
                let target = pick_id.or(self.selected_id).or_else(|| self.reps.first().map(|r| r.id));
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
                let due = store.list_due_repertoire_nodes(rep_id, 100).unwrap_or_default();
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
        if self.train_idx + 1 < self.due_queue.len() {
            self.train_idx += 1;
            self.banner = None;
        } else {
            self.due_queue.clear();
            self.train_idx = 0;
            self.banner = Some((true, "All due repertoire lines reviewed for now.".to_string()));
        }
    }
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

    // top toolbar
    ui.horizontal_wrapped(|ui| {
        let sel_label = st
            .active_rep
            .as_ref()
            .map(|r| format!("{} ({}, {} due)", r.name, r.color, r.due_count))
            .unwrap_or_else(|| "Select repertoire...".to_string());
        let mut pick_rep: Option<i64> = None;
        egui::ComboBox::from_id_salt("rep_selector")
            .width(240.0)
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
            if ui.selectable_label(st.mode == RepMode::Build, "Build").clicked() {
                st.mode = RepMode::Build;
            }
            if ui
                .selectable_label(
                    st.mode == RepMode::Train,
                    format!("Train ({} due)", rep.due_count),
                )
                .clicked()
            {
                st.mode = RepMode::Train;
                st.due_queue = store.list_due_repertoire_nodes(rep.id, 100).unwrap_or_default();
                st.train_idx = 0;
                st.train_answered = 0;
            }

            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if ui.button("Delete").clicked() {
                    let _ = store.delete_repertoire(rep.id);
                    st.selected_id = None;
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
                            Ok(()) => st.banner = Some((true, format!("Exported to {}", path.display()))),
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
        subtle_card_frame().show(ui, |ui| {
            ui.horizontal_wrapped(|ui| {
                ui.add(
                    egui::TextEdit::singleline(&mut st.new_name)
                        .hint_text("Repertoire name (e.g. Caro-Kann)")
                        .desired_width(210.0),
                );
                egui::ComboBox::from_id_salt("rep_new_col")
                    .selected_text(if st.new_color == Color::White { "White" } else { "Black" })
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
                        Ok(created) => {
                            st.new_name.clear();
                            st.new_root_fen.clear();
                            st.show_new = false;
                            st.banner = Some((true, format!("Created {}.", created.name)));
                            st.refresh(store, Some(created.id));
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
            subtle_card_frame().show(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.label("Paste PGN with mainlines and variations");
                    if ui.button("Load .pgn file...").clicked() {
                        if let Some(p) = rfd::FileDialog::new()
                            .add_filter("PGN", &["pgn", "txt"])
                            .pick_file()
                        {
                            if let Ok(content) = std::fs::read_to_string(p) {
                                st.import_text = content;
                            }
                        }
                    }
                });
                ui.add(
                    egui::TextEdit::multiline(&mut st.import_text)
                        .font(egui::TextStyle::Monospace)
                        .desired_rows(4)
                        .desired_width(f32::INFINITY),
                );
                ui.horizontal(|ui| {
                    if ui
                        .add_enabled(!st.import_text.trim().is_empty(), primary_button("Import Lines"))
                        .clicked()
                    {
                        match import_repertoire_pgn(store, rep.id, &st.import_text) {
                            Ok((games, _seen, added)) => {
                                st.import_text.clear();
                                st.show_import = false;
                                st.banner = Some((
                                    true,
                                    format!("Imported {} new position move(s) from {} game(s).", added, games),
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

    ui.add_space(6.0);
    let build_fen = st
        .history
        .get(st.hist_idx)
        .map(|h| h.fen.clone())
        .or_else(|| st.active_rep.as_ref().map(|r| r.root_fen.clone()))
        .unwrap_or_else(|| STARTING_FEN.to_string());
    let build_last = st.history.get(st.hist_idx).and_then(|h| h.last_move);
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
    let mut arrows = Vec::new();
    if st.mode == RepMode::Train && st.train_answered == 2 {
        if let Some(ref node) = active_train {
            if let Some(a) = BoardArrow::from_uci(&node.move_uci, green_arrow_color()) {
                arrows.push(a);
            }
        }
    }

    let rep_name = st
        .active_rep
        .as_ref()
        .map(|r| r.name.clone())
        .unwrap_or_else(|| "Repertoire".to_string());

    let mut pending_explorer_uci: Option<String> = None;

    ui.columns(2, |cols| {
        let props = BoardProps {
            id_salt: "repertoire_board",
            fen: &display_fen,
            orientation,
            theme: board_theme,
            last_move: display_last,
            highlights: &[],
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
                && (st.mode == RepMode::Build || (active_train.is_some() && st.train_answered == 0)),
            is_exploring: false,
            can_prev: st.mode == RepMode::Build && st.hist_idx > 0,
            can_next: st.mode == RepMode::Build && st.hist_idx + 1 < st.history.len(),
            show_autoplay: false,
            is_playing: false,
            max_board_size: 1200.0,
        };
        let b_actions = render_board_stage(&mut cols[0], pieces, &props, &mut st.board);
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
                if let (Some(rep), Ok(board)) = (st.active_rep.clone(), parse_fen(&build_fen)) {
                    if let Some(mv) = find_legal_move(&board, pm.from, pm.to, pm.promotion) {
                        let uci = mv.to_uci(CastlingMode::Standard).to_string();
                        match add_repertoire_move(store, rep.id, &build_fen, &uci, &st.comment_draft) {
                            Ok((node, _)) => {
                                audio.play_san(Some(&node.move_san));
                                st.comment_draft.clear();
                                let last_mv = split_uci(&node.move_uci);
                                let next_fen = node.next_fen.clone();
                                if let Some(slot) = st.nodes.iter_mut().find(|n| n.id == node.id) {
                                    *slot = node;
                                } else {
                                    st.nodes.push(node);
                                }
                                if let Ok(Some(updated_rep)) = store.get_repertoire(rep.id) {
                                    if let Some(rslot) = st.reps.iter_mut().find(|r| r.id == updated_rep.id) {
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
                let Ok(board) = parse_fen(&node.fen) else { return };
                if let Some(mv) = find_legal_move(&board, pm.from, pm.to, pm.promotion) {
                    let played_uci = mv.to_uci(CastlingMode::Standard).to_string();
                    st.train_practiced += 1;
                    if played_uci == node.move_uci || played_uci[..4] == node.move_uci[..4.min(node.move_uci.len())] {
                        audio.play(crate::audio::SoundKind::Correct);
                        st.train_answered = 1;
                        st.train_correct += 1;
                        st.banner = Some((
                            true,
                            format!("Correct: {}. Rate recall (1-4).", node.move_san),
                        ));
                    } else {
                        audio.play(crate::audio::SoundKind::Wrong);
                        st.train_answered = 2;
                        st.train_wrong += 1;
                        st.banner = Some((
                            false,
                            format!("Expected {}. Rate recall (1-4) to schedule it.", node.move_san),
                        ));
                    }
                }
            }
        }

        // right panel
        let panel_ui = &mut cols[1];
        if st.active_rep.is_none() {
            subtle_card_frame().show(panel_ui, |ui| {
                ui.heading("Opening Repertoires");
                ui.label(
                    RichText::new("Create a White or Black repertoire, import PGN variations or add moves from the explorer, and drill due lines with spaced repetition.")
                        .color(TEXT_SECONDARY),
                );
                if ui.add(primary_button("Create Repertoire")).clicked() {
                    st.show_new = true;
                }
            });
            return;
        }

        if let Some((ok, ref msg)) = st.banner {
            subtle_card_frame().show(panel_ui, |ui| {
                ui.label(RichText::new(msg).color(if ok { GREEN } else { ACCENT_RED }).size(11.5));
            });
            panel_ui.add_space(4.0);
        }

        if st.mode == RepMode::Build {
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

            subtle_card_frame().show(panel_ui, |ui| {
                ui.horizontal(|ui| {
                    ui.label(
                        RichText::new(format!("Prepared moves here ({})", children.len()))
                            .strong(),
                    );
                    if incoming_transpositions >= 2 {
                        ui.label(
                            RichText::new(format!("{} paths transpose here", incoming_transpositions))
                                .color(INFO_BLUE)
                                .size(11.0),
                        );
                    }
                });
                ui.add(
                    egui::TextEdit::singleline(&mut st.comment_draft)
                        .hint_text("Optional note for next added move...")
                        .desired_width(f32::INFINITY),
                );
                if children.is_empty() {
                    ui.label(
                        RichText::new("Play a move on the board or click a candidate below to add it.")
                            .color(TEXT_MUTED)
                            .size(11.5),
                    );
                } else {
                    for node in &children {
                        ui.horizontal(|ui| {
                            let label = if node.comment.is_empty() {
                                node.move_san.clone()
                            } else {
                                format!("{}  -  {}", node.move_san, node.comment)
                            };
                            if ui.button(RichText::new(label).monospace()).clicked() {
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

            panel_ui.add_space(6.0);
            subtle_card_frame().show(panel_ui, |ui| {
                ui.label(RichText::new("Explorer (click move to add)").strong());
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
        } else {
            let acc = if st.train_practiced > 0 {
                ((st.train_correct as f64 / st.train_practiced as f64) * 100.0).round() as usize
            } else {
                0
            };
            subtle_card_frame().show(panel_ui, |ui| {
                ui.label(RichText::new("Spaced repetition session").strong());
                ui.label(
                    RichText::new(format!(
                        "Practiced: {}  |  {} ok / {} miss ({}%)",
                        st.train_practiced, st.train_correct, st.train_wrong, acc
                    ))
                    .monospace()
                    .color(TEXT_SECONDARY)
                    .size(11.5),
                );
                if !st.due_queue.is_empty() {
                    let frac = st.train_idx as f32 / st.due_queue.len().max(1) as f32;
                    ui.add(egui::ProgressBar::new(frac));
                }
                if let Some(ref node) = active_train {
                    let prompt = if st.train_answered == 0 {
                        format!("Play the prepared move for {}.", turn_color_str(&node.fen))
                    } else if !node.comment.is_empty() {
                        node.comment.clone()
                    } else {
                        format!("Prepared move: {}", node.move_san)
                    };
                    ui.label(RichText::new(prompt).color(TEXT_PRIMARY));
                    if st.train_answered != 0 {
                        ui.horizontal(|ui| {
                            for (r, lbl, col) in [
                                (1u8, "1 Again", ACCENT_RED),
                                (2, "2 Hard", egui::Color32::from_rgb(0xFB, 0x92, 0x3C)),
                                (3, "3 Good", GREEN),
                                (4, "4 Easy", INFO_BLUE),
                            ] {
                                if ui.button(RichText::new(lbl).color(col).strong()).clicked() {
                                    st.apply_rating(store, r);
                                }
                            }
                        });
                    }
                } else {
                    ui.label(
                        RichText::new("Queue clear. All moves in this repertoire are scheduled ahead.")
                            .color(GREEN),
                    );
                }
            });
        }
    });

    if let Some(uci) = pending_explorer_uci {
        if let (Some(rep), Ok(board)) = (st.active_rep.clone(), parse_fen(&build_fen)) {
            if uci_to_move(&board, &uci).is_some() {
                if let Ok((node, _)) = add_repertoire_move(store, rep.id, &build_fen, &uci, &st.comment_draft) {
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
