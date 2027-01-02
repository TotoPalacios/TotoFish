use std::collections::{HashMap, HashSet};
use std::sync::Arc;
use std::time::{Duration, Instant};

use egui::{Context, CornerRadius, RichText, Stroke, Ui};
use shakmaty::{CastlingMode, Color, Position, Role, Square};

use crate::academy::models::{OpeningCourse, OpeningLineNode, OpeningSrsState};
use crate::academy::openings::{
    builtin_opening_courses, course_from_custom_rep, course_mastery_pct, schedule_opening_node,
};
use crate::analysis::openings::{
    entry_moves_history, opening_catalog, opening_families, popular_opening_indices, OpeningEntry,
};
use crate::analysis::repertoire::{
    add_repertoire_move, export_repertoire_pgn, import_opening_entries, import_repertoire_pgn,
};
use crate::audio::{AudioPlayer, SoundKind};
use crate::chess_util::{
    find_legal_move, move_to_san, normalize_fen_key, parse_fen, pos_to_fen, split_uci,
    turn_color_str, uci_to_move,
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
    studio_underline_tabs,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RepMode {
    Learn,
    Library,
    Build,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LearnMode {
    Guided,
    Drill,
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

#[derive(Debug, Clone)]
struct WrongMoveState {
    fen_after: String,
    from: Square,
    to: Square,
    #[allow(dead_code)]
    played_san: String,
    #[allow(dead_code)]
    expected_san: String,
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

    // interactive Learn opening trainer state
    pub courses: Vec<OpeningCourse>,
    ad_hoc_course: Option<OpeningCourse>,
    learn_srs: HashMap<String, HashMap<String, OpeningSrsState>>,
    pub learn_course_idx: usize,
    pub learn_line_idx: usize,
    pub learn_step_idx: usize,
    pub learn_mode: LearnMode,
    learn_wrong: Option<WrongMoveState>,
    pub learn_show_hint: bool,
    pub learn_show_move: bool,
    learn_had_mistake: bool,
    pub learn_line_complete: bool,
    pub learn_coach_msg: String,
    pub learn_streak: usize,
    pub learn_best_streak: usize,
    learn_opp_reply_at: Option<Instant>,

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
            mode: RepMode::Learn,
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
            courses: Vec::new(),
            ad_hoc_course: None,
            learn_srs: HashMap::new(),
            learn_course_idx: 0,
            learn_line_idx: 0,
            learn_step_idx: 0,
            learn_mode: LearnMode::Guided,
            learn_wrong: None,
            learn_show_hint: false,
            learn_show_move: false,
            learn_had_mistake: false,
            learn_line_complete: false,
            learn_coach_msg: String::new(),
            learn_streak: 0,
            learn_best_streak: 0,
            learn_opp_reply_at: None,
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

pub fn course_from_catalog_entry(entry: &OpeningEntry, color: Color) -> Option<OpeningCourse> {
    let moves = entry_moves_history(&entry.pgn);
    if moves.is_empty() {
        return None;
    }
    let mut prev_fen = STARTING_FEN.to_string();
    let mut nodes = Vec::with_capacity(moves.len());
    for (idx, (fen_after, uci, san)) in moves.into_iter().enumerate() {
        let is_user_move = (color == Color::White) == (turn_color_str(&prev_fen) == "white");
        nodes.push(OpeningLineNode {
            key: format!("cat:{}:{}:{}", entry.eco, entry.pgn.len(), idx + 1),
            line_name: entry.name.clone(),
            fen: prev_fen,
            move_uci: uci,
            move_san: san,
            next_fen: fen_after.clone(),
            strategic_idea: format!("Book move in {} ({}).", entry.name, entry.eco),
            plan_arrows: Vec::new(),
            plan_highlights: Vec::new(),
            depth_ply: idx + 1,
            is_user_move,
        });
        prev_fen = fen_after;
    }
    let col_str = if color == Color::Black {
        "black"
    } else {
        "white"
    };
    Some(OpeningCourse {
        id: format!("cat_{}_{}", entry.eco.to_ascii_lowercase(), entry.pgn.len()),
        name: entry.name.clone(),
        color: col_str.to_string(),
        summary: format!("{} ({})", entry.name, entry.eco),
        root_fen: STARTING_FEN.to_string(),
        is_custom: true,
        custom_rep_id: None,
        nodes,
    })
}

fn course_from_custom_repertoire_lines(store: &Store, rep_id: i64) -> Option<OpeningCourse> {
    let rep = store.get_repertoire(rep_id).ok().flatten()?;
    let db_nodes = store.list_repertoire_nodes(rep_id, None).ok()?;
    if db_nodes.is_empty() {
        return None;
    }
    let mut by_fen: HashMap<String, Vec<&RepertoireNode>> = HashMap::new();
    for n in &db_nodes {
        by_fen.entry(n.fen_key.clone()).or_default().push(n);
    }

    let root_key = normalize_fen_key(&rep.root_fen);
    let mut paths: Vec<Vec<&RepertoireNode>> = Vec::new();
    let mut cur_path: Vec<&RepertoireNode> = Vec::new();
    let mut visited: HashSet<String> = HashSet::new();
    visited.insert(root_key.clone());

    fn dfs<'a>(
        fen_key: &str,
        by_fen: &HashMap<String, Vec<&'a RepertoireNode>>,
        visited: &mut HashSet<String>,
        cur: &mut Vec<&'a RepertoireNode>,
        out: &mut Vec<Vec<&'a RepertoireNode>>,
    ) {
        if out.len() >= 16 {
            return;
        }
        let Some(children) = by_fen.get(fen_key) else {
            if !cur.is_empty() {
                out.push(cur.clone());
            }
            return;
        };
        let mut extended = false;
        for &child in children {
            let next_key = normalize_fen_key(&child.next_fen);
            if !visited.insert(next_key.clone()) {
                continue;
            }
            extended = true;
            cur.push(child);
            dfs(&next_key, by_fen, visited, cur, out);
            cur.pop();
            visited.remove(&next_key);
            if out.len() >= 16 {
                return;
            }
        }
        if !extended && !cur.is_empty() {
            out.push(cur.clone());
        }
    }

    dfs(&root_key, &by_fen, &mut visited, &mut cur_path, &mut paths);
    if paths.is_empty() {
        return course_from_custom_rep(store, rep_id);
    }

    let mut nodes = Vec::new();
    for (p_idx, path) in paths.into_iter().enumerate() {
        let line_name = format!("Variation {}", p_idx + 1);
        for (i, n) in path.into_iter().enumerate() {
            let is_white_turn = n.fen.split_whitespace().nth(1) != Some("b");
            let is_user_move = (rep.color == "white" && is_white_turn)
                || (rep.color == "black" && !is_white_turn);
            let idea = if n.comment.trim().is_empty() {
                "Your prepared repertoire move.".to_string()
            } else {
                n.comment.clone()
            };
            nodes.push(OpeningLineNode {
                key: format!("rep:{}:{}", rep.id, n.id),
                line_name: line_name.clone(),
                fen: n.fen.clone(),
                move_uci: n.move_uci.clone(),
                move_san: n.move_san.clone(),
                next_fen: n.next_fen.clone(),
                strategic_idea: idea,
                plan_arrows: Vec::new(),
                plan_highlights: Vec::new(),
                depth_ply: i + 1,
                is_user_move,
            });
        }
    }

    Some(OpeningCourse {
        id: format!("custom_{}", rep.id),
        name: rep.name,
        color: rep.color,
        summary: "Custom repertoire variations.".to_string(),
        root_fen: rep.root_fen,
        is_custom: true,
        custom_rep_id: Some(rep.id),
        nodes,
    })
}

fn format_move_strip(nodes: &[OpeningLineNode], step_idx: usize) -> String {
    let upto = step_idx.min(nodes.len());
    if upto == 0 {
        return String::new();
    }
    let mut parts = Vec::new();
    for (i, n) in nodes[..upto].iter().enumerate() {
        if i % 2 == 0 {
            parts.push(format!("{}. {}", i / 2 + 1, n.move_san));
        } else {
            parts.push(n.move_san.clone());
        }
    }
    parts.join(" ")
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

    pub fn reload_courses(&mut self, store: &Store) {
        let mut all: Vec<OpeningCourse> = builtin_opening_courses().to_vec();
        for r in &self.reps {
            if let Some(c) = course_from_custom_repertoire_lines(store, r.id) {
                all.push(c);
            }
        }
        if let Some(ref extra) = self.ad_hoc_course {
            all.push(extra.clone());
        }
        self.courses = all;
        self.learn_srs.clear();
        for c in &self.courses {
            let map = store.list_opening_srs(&c.id).unwrap_or_default();
            self.learn_srs.insert(c.id.clone(), map);
        }
        if self.learn_course_idx >= self.courses.len() {
            self.learn_course_idx = 0;
        }
        let line_count = self.current_line_names().len();
        if line_count > 0 && self.learn_line_idx >= line_count {
            self.learn_line_idx = 0;
        }
        if self.learn_coach_msg.is_empty() && !self.courses.is_empty() {
            self.start_learn_line(None);
        }
    }

    pub fn refresh(&mut self, store: &Store, pick_id: Option<i64>) {
        self.loaded = true;
        if let Ok(favs) = store.get_opening_favorites() {
            self.lib_favorites = favs;
        }
        match store.list_repertoires() {
            Ok(list) => {
                self.reps = list;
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
        self.reload_courses(store);
    }

    pub fn load_rep(&mut self, store: &Store, rep_id: i64) {
        self.selected_id = Some(rep_id);
        match store.get_repertoire(rep_id) {
            Ok(Some(rep)) => {
                let nodes = store.list_repertoire_nodes(rep_id, None).unwrap_or_default();
                self.history = vec![HistEntry {
                    fen: rep.root_fen.clone(),
                    last_move: None,
                }];
                self.hist_idx = 0;
                self.active_rep = Some(rep);
                self.nodes = nodes;
                self.board.clear_annotations();
            }
            Ok(None) => {
                self.active_rep = None;
                self.nodes.clear();
            }
            Err(err) => self.banner = Some((false, err.to_string())),
        }
    }

    pub fn current_course(&self) -> Option<&OpeningCourse> {
        self.courses.get(self.learn_course_idx)
    }

    pub fn current_line_names(&self) -> Vec<String> {
        let Some(course) = self.current_course() else {
            return Vec::new();
        };
        let mut names = Vec::new();
        for n in &course.nodes {
            if !names.contains(&n.line_name) {
                names.push(n.line_name.clone());
            }
        }
        names
    }

    pub fn current_line_nodes(&self) -> Vec<OpeningLineNode> {
        let Some(course) = self.current_course() else {
            return Vec::new();
        };
        let names = self.current_line_names();
        let Some(target) = names.get(self.learn_line_idx) else {
            return Vec::new();
        };
        course
            .nodes
            .iter()
            .filter(|n| &n.line_name == target)
            .cloned()
            .collect()
    }

    fn current_learn_fen_and_last(&self) -> (String, Option<(Square, Square)>) {
        if let Some(ref w) = self.learn_wrong {
            return (w.fen_after.clone(), Some((w.from, w.to)));
        }
        let line = self.current_line_nodes();
        if self.learn_step_idx > 0 {
            if let Some(prev) = line.get(self.learn_step_idx - 1) {
                return (prev.next_fen.clone(), split_uci(&prev.move_uci));
            }
        }
        let root = self
            .current_course()
            .map(|c| c.root_fen.clone())
            .unwrap_or_else(|| STARTING_FEN.to_string());
        (root, None)
    }

    fn prompt_for_user_step(&self, opp_note: Option<&str>) -> String {
        match self.learn_mode {
            LearnMode::Guided => {
                if let Some(note) = opp_note {
                    let trimmed = note.trim();
                    if !trimmed.is_empty() {
                        return format!("{} Now find your reply.", trimmed);
                    }
                }
                "Your turn. Play the opening move on the board.".to_string()
            }
            LearnMode::Drill => "Your turn. Play the prepared move from memory.".to_string(),
        }
    }

    pub fn start_learn_line(&mut self, now: Option<Instant>) {
        self.learn_step_idx = 0;
        self.learn_wrong = None;
        self.learn_show_hint = false;
        self.learn_show_move = false;
        self.learn_had_mistake = false;
        self.learn_line_complete = false;
        self.learn_opp_reply_at = None;
        self.board.clear_annotations();
        let line = self.current_line_nodes();
        let Some(first) = line.first() else {
            self.learn_line_complete = true;
            self.learn_coach_msg = "No moves in this variation.".to_string();
            return;
        };
        if !first.is_user_move {
            let base = now.unwrap_or_else(Instant::now);
            self.learn_opp_reply_at = Some(base + Duration::from_millis(360));
            self.learn_coach_msg = format!("Opponent opens with {}...", first.move_san);
        } else {
            self.learn_coach_msg = self.prompt_for_user_step(None);
        }
    }

    pub fn poll_learn_opponent(&mut self, now: Instant) -> (Option<String>, Option<Duration>) {
        if self.mode != RepMode::Learn
            || self.learn_wrong.is_some()
            || self.learn_line_complete
        {
            return (None, None);
        }
        let Some(at) = self.learn_opp_reply_at else {
            return (None, None);
        };
        if now < at {
            let wait = at
                .saturating_duration_since(now)
                .min(Duration::from_millis(60));
            return (None, Some(wait));
        }
        self.learn_opp_reply_at = None;
        let line = self.current_line_nodes();
        let Some(node) = line.get(self.learn_step_idx) else {
            self.learn_line_complete = true;
            self.learn_coach_msg = "Variation complete! Great work.".to_string();
            return (None, None);
        };
        if node.is_user_move {
            return (None, None);
        }
        let san = node.move_san.clone();
        let opp_idea = node.strategic_idea.clone();
        self.learn_step_idx += 1;
        match line.get(self.learn_step_idx) {
            None => {
                self.learn_line_complete = true;
                self.learn_coach_msg = "Variation complete! Great work.".to_string();
                (Some(san), None)
            }
            Some(next) if !next.is_user_move => {
                self.learn_opp_reply_at = Some(now + Duration::from_millis(360));
                (Some(san), Some(Duration::from_millis(60)))
            }
            Some(_) => {
                self.learn_coach_msg = self.prompt_for_user_step(Some(&opp_idea));
                (Some(san), None)
            }
        }
    }

    pub fn submit_learn_move(
        &mut self,
        store: &Store,
        from: Square,
        to: Square,
        promotion: Option<Role>,
        now: Instant,
    ) -> Option<bool> {
        if self.mode != RepMode::Learn
            || self.learn_wrong.is_some()
            || self.learn_line_complete
            || self.learn_opp_reply_at.is_some()
        {
            return None;
        }
        let course_id = self.current_course()?.id.clone();
        let line = self.current_line_nodes();
        let node = line.get(self.learn_step_idx)?.clone();
        if !node.is_user_move {
            return None;
        }
        let board = parse_fen(&node.fen).ok()?;
        let mv = find_legal_move(&board, from, to, promotion)?;
        let played_uci = mv.to_uci(CastlingMode::Standard).to_string();
        let played_san = move_to_san(&board, mv);

        if played_uci == node.move_uci {
            self.learn_show_hint = false;
            self.learn_show_move = false;
            self.learn_streak += 1;
            self.learn_best_streak = self.learn_best_streak.max(self.learn_streak);
            let rating = if self.learn_had_mistake { 2 } else { 3 };
            let prev = self
                .learn_srs
                .get(&course_id)
                .and_then(|m| m.get(&node.key));
            if let Ok(updated) =
                schedule_opening_node(store, &course_id, &node.key, prev, rating)
            {
                self.learn_srs
                    .entry(course_id)
                    .or_default()
                    .insert(node.key.clone(), updated);
            }
            self.learn_had_mistake = false;
            self.learn_step_idx += 1;
            match line.get(self.learn_step_idx) {
                None => {
                    self.learn_line_complete = true;
                    self.learn_coach_msg =
                        format!("Variation complete! {} - {}", node.move_san, node.strategic_idea);
                }
                Some(next) if !next.is_user_move => {
                    self.learn_opp_reply_at = Some(now + Duration::from_millis(360));
                    self.learn_coach_msg = if self.learn_mode == LearnMode::Guided {
                        node.strategic_idea.clone()
                    } else {
                        format!("Correct: {}!", node.move_san)
                    };
                }
                Some(_) => {
                    self.learn_coach_msg = if self.learn_mode == LearnMode::Guided {
                        format!("{} Keep going!", node.strategic_idea)
                    } else {
                        format!("Correct: {}! Your move again.", node.move_san)
                    };
                }
            }
            Some(true)
        } else {
            let mut after = board.clone();
            after.play_unchecked(mv);
            let fen_after = pos_to_fen(&after);
            let first_mistake = !self.learn_had_mistake;
            self.learn_streak = 0;
            self.learn_had_mistake = true;
            if first_mistake {
                let prev = self
                    .learn_srs
                    .get(&course_id)
                    .and_then(|m| m.get(&node.key));
                if let Ok(updated) =
                    schedule_opening_node(store, &course_id, &node.key, prev, 1)
                {
                    self.learn_srs
                        .entry(course_id)
                        .or_default()
                        .insert(node.key.clone(), updated);
                }
            }
            self.learn_coach_msg = match self.learn_mode {
                LearnMode::Guided => format!(
                    "While fine, this line recommends {}. {}",
                    node.move_san, node.strategic_idea
                ),
                LearnMode::Drill => format!(
                    "Not {}. This line expects a different reply.",
                    played_san
                ),
            };
            self.learn_wrong = Some(WrongMoveState {
                fen_after,
                from,
                to,
                played_san,
                expected_san: node.move_san.clone(),
            });
            Some(false)
        }
    }

    pub fn retry_learn_move(&mut self) {
        self.learn_wrong = None;
        self.learn_show_hint = false;
        self.board.clear_annotations();
        self.learn_coach_msg = "Try again - find the recommended move.".to_string();
    }

    pub fn undo_learn_step(&mut self) {
        if self.learn_wrong.is_some() {
            self.retry_learn_move();
            return;
        }
        self.learn_opp_reply_at = None;
        self.learn_line_complete = false;
        self.learn_show_hint = false;
        self.learn_show_move = false;
        self.learn_had_mistake = false;
        self.board.clear_annotations();
        let line = self.current_line_nodes();
        if line.is_empty() {
            self.learn_step_idx = 0;
            return;
        }
        let mut target = 0usize;
        for i in (0..self.learn_step_idx.min(line.len())).rev() {
            if line[i].is_user_move {
                target = i;
                break;
            }
        }
        self.learn_step_idx = target;
        self.learn_coach_msg = self.prompt_for_user_step(None);
    }

    pub fn step_learn_prev(&mut self) {
        if self.learn_wrong.is_some() {
            self.retry_learn_move();
            return;
        }
        self.learn_opp_reply_at = None;
        self.learn_show_hint = false;
        self.learn_show_move = false;
        self.learn_line_complete = false;
        self.board.clear_annotations();
        if self.learn_step_idx > 0 {
            self.learn_step_idx -= 1;
        }
        let line = self.current_line_nodes();
        if let Some(node) = line.get(self.learn_step_idx) {
            if node.is_user_move {
                self.learn_coach_msg = self.prompt_for_user_step(None);
            } else {
                self.learn_coach_msg = format!("Opponent move: {} - step forward or play along.", node.move_san);
            }
        }
    }

    pub fn step_learn_next(&mut self) {
        self.learn_wrong = None;
        self.learn_opp_reply_at = None;
        self.learn_show_hint = false;
        self.learn_show_move = false;
        self.board.clear_annotations();
        let line = self.current_line_nodes();
        if self.learn_step_idx < line.len() {
            let played = &line[self.learn_step_idx];
            self.learn_step_idx += 1;
            if self.learn_step_idx >= line.len() {
                self.learn_line_complete = true;
                self.learn_coach_msg = format!("Variation complete! {} - {}", played.move_san, played.strategic_idea);
            } else {
                self.learn_coach_msg = played.strategic_idea.clone();
            }
        }
    }

    pub fn next_learn_variation(&mut self, now: Option<Instant>) {
        let count = self.current_line_names().len().max(1);
        self.learn_line_idx = (self.learn_line_idx + 1) % count;
        self.start_learn_line(now);
    }

    pub fn launch_catalog_entry_learn(
        &mut self,
        store: &Store,
        entry: &OpeningEntry,
        color: Color,
        now: Option<Instant>,
    ) -> bool {
        let Some(course) = course_from_catalog_entry(entry, color) else {
            return false;
        };
        self.stop_lib_autoplay();
        self.ad_hoc_course = Some(course);
        self.reload_courses(store);
        self.learn_course_idx = self.courses.len().saturating_sub(1);
        self.learn_line_idx = 0;
        self.learn_mode = LearnMode::Guided;
        self.mode = RepMode::Learn;
        self.start_learn_line(now);
        true
    }

    pub fn launch_custom_rep_learn(
        &mut self,
        store: &Store,
        rep_id: i64,
        drill: bool,
        now: Option<Instant>,
    ) -> bool {
        self.stop_lib_autoplay();
        self.reload_courses(store);
        let Some(idx) = self
            .courses
            .iter()
            .position(|c| c.custom_rep_id == Some(rep_id))
        else {
            return false;
        };
        self.learn_course_idx = idx;
        self.learn_line_idx = 0;
        self.learn_mode = if drill {
            LearnMode::Drill
        } else {
            LearnMode::Guided
        };
        self.mode = RepMode::Learn;
        self.start_learn_line(now);
        true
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
        let covered: HashSet<&str> = self.nodes.iter().map(|n| n.fen_key.as_str()).collect();
        let mut seen = HashSet::new();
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
            self.banner = Some((
                true,
                "Jumped to an uncovered reply - play or click a move to plug this gap.".to_string(),
            ));
            true
        } else {
            self.banner = Some((
                true,
                "No gaps detected - every opponent reply in your tree has a response.".to_string(),
            ));
            false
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
            let stroke_col = if resp.hovered() {
                gold
            } else {
                palette(ui.ctx()).text_muted
            };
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
    let (opp_san, opp_wait) = st.poll_learn_opponent(Instant::now());
    if let Some(san) = opp_san {
        audio.play_san(Some(&san));
        if st.learn_line_complete {
            audio.play(SoundKind::Correct);
        }
    }
    if let Some(dur) = opp_wait {
        ctx.request_repaint_after(dur);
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
                let tabs = [
                    (RepMode::Learn, "Learn".to_string()),
                    (RepMode::Library, format!("Openings ({})", catalog.len())),
                    (RepMode::Build, "Builder & Gaps".to_string()),
                ];
                if let Some(tab_mode) =
                    studio_underline_tabs(ui, "rep_toolbar_tabs", &tabs, st.mode, p)
                {
                    match tab_mode {
                        RepMode::Learn => {
                            st.stop_lib_autoplay();
                            st.mode = RepMode::Learn;
                            if st.courses.is_empty() {
                                st.reload_courses(store);
                            }
                            if st.learn_opp_reply_at.is_some() {
                                ctx.request_repaint_after(Duration::from_millis(60));
                            }
                        }
                        RepMode::Library => st.mode = RepMode::Library,
                        RepMode::Build => {
                            st.stop_lib_autoplay();
                            st.mode = RepMode::Build;
                        }
                    }
                }

                ui.spacing_mut().item_spacing.x = 8.0;

                if st.mode == RepMode::Learn {
                    if let Some(course) = st.current_course() {
                        let pct = st
                            .learn_srs
                            .get(&course.id)
                            .map(|m| course_mastery_pct(course, m))
                            .unwrap_or(0.0);
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            ui.label(
                                RichText::new(format!("Mastery {:.0}%", pct))
                                    .monospace()
                                    .color(p.text_muted)
                                    .size(11.5),
                            );
                        });
                    }
                } else if st.mode == RepMode::Build {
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
                                if ui.selectable_label(st.selected_id == Some(r.id), lbl).clicked()
                                {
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
                                            st.banner = Some((
                                                true,
                                                format!("Exported to {}", path.display()),
                                            ))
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
                }
            });

            if st.mode == RepMode::Build && st.show_new {
                ui.add_space(6.0);
                studio_card_elevated(p).show(ui, |ui| {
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
                                    Ok(pos) => pos_to_fen(&pos),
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

            if st.mode == RepMode::Build && st.show_import {
                if let Some(rep) = st.active_rep.clone() {
                    ui.add_space(6.0);
                    studio_card_elevated(p).show(ui, |ui| {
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
                                        st.reload_courses(store);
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

    if st.mode == RepMode::Learn {
        let line_nodes = st.current_line_nodes();
        let total_user = line_nodes.iter().filter(|n| n.is_user_move).count();
        let done_user = line_nodes
            .iter()
            .take(st.learn_step_idx.min(line_nodes.len()))
            .filter(|n| n.is_user_move)
            .count();
        let frac = if total_user > 0 {
            (done_user as f32 / total_user as f32).clamp(0.0, 1.0)
        } else {
            0.0
        };
        egui::Panel::top("rep_learn_progress")
            .frame(
                egui::Frame::new()
                    .fill(p.bg_base)
                    .stroke(Stroke::NONE)
                    .inner_margin(egui::Margin::symmetric(16, 4)),
            )
            .show(ui, |ui| {
                ui.horizontal(|ui| {
                    let bar_w = (ui.available_width() - 78.0).max(120.0);
                    let (bar_r, _) =
                        ui.allocate_exact_size(egui::vec2(bar_w, 8.0), egui::Sense::hover());
                    let bp = ui.painter_at(bar_r);
                    bp.rect_filled(bar_r, CornerRadius::same(4), p.bg_elevated);
                    if frac > 0.0 {
                        let fill_col = if st.learn_line_complete {
                            p.green
                        } else {
                            p.accent
                        };
                        bp.rect_filled(
                            egui::Rect::from_min_size(
                                bar_r.min,
                                egui::vec2((bar_r.width() * frac).max(8.0), bar_r.height()),
                            ),
                            CornerRadius::same(4),
                            fill_col,
                        );
                    }
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        let gold = egui::Color32::from_rgb(0xF5, 0xB8, 0x2E);
                        let streak_col = if st.learn_streak > 0 {
                            gold
                        } else {
                            p.text_muted
                        };
                        egui::Frame::new()
                            .fill(p.bg_surface)
                            .corner_radius(CornerRadius::same(10))
                            .inner_margin(egui::Margin::symmetric(9, 2))
                            .show(ui, |ui| {
                                ui.horizontal(|ui| {
                                    ui.spacing_mut().item_spacing.x = 5.0;
                                    let (dr, _) = ui.allocate_exact_size(
                                        egui::vec2(8.0, 12.0),
                                        egui::Sense::hover(),
                                    );
                                    ui.painter().circle_filled(dr.center(), 3.2, streak_col);
                                    ui.label(
                                        RichText::new(format!("{}", st.learn_streak))
                                            .monospace()
                                            .color(if st.learn_streak > 0 {
                                                p.text_primary
                                            } else {
                                                p.text_muted
                                            })
                                            .size(11.5)
                                            .strong(),
                                    );
                                });
                            });
                    });
                });
            });
    }

    let avail_after_top = ui.available_size();
    let target_board_w = (avail_after_top.y - 104.0).clamp(340.0, 1200.0) + 28.0;
    let right_default = if st.mode == RepMode::Learn {
        400.0
    } else {
        (avail_after_top.x - target_board_w).clamp(400.0, 720.0)
    };
    let right_max = if st.mode == RepMode::Learn {
        (avail_after_top.x * 0.44).clamp(380.0, 620.0)
    } else {
        760.0
    };

    let build_fen = st
        .history
        .get(st.hist_idx)
        .map(|h| h.fen.clone())
        .or_else(|| st.active_rep.as_ref().map(|r| r.root_fen.clone()))
        .unwrap_or_else(|| STARTING_FEN.to_string());
    let build_last = st.history.get(st.hist_idx).and_then(|h| h.last_move);

    let mut pending_explorer_uci: Option<String> = None;

    let panel_id = if st.mode == RepMode::Learn {
        "rep_learn_panel_v1"
    } else {
        "rep_panel_v3"
    };
    let right_panel = if st.mode == RepMode::Learn {
        let fixed_w = (avail_after_top.x * 0.34).clamp(360.0, 440.0);
        egui::Panel::right(panel_id)
            .resizable(false)
            .exact_size(fixed_w)
    } else {
        egui::Panel::right(panel_id)
            .resizable(true)
            .default_size(right_default)
            .min_size(340.0)
            .max_size(right_max)
    };

    right_panel
        .frame(
            egui::Frame::new()
                .fill(p.bg_base)
                .stroke(Stroke::NONE)
                .inner_margin(egui::Margin::same(12)),
        )
        .show(ui, |ui| {
            if let Some((ok, ref msg)) = st.banner {
                studio_card_elevated(p).show(ui, |ui| {
                    ui.label(
                        RichText::new(msg)
                            .color(if ok { p.green } else { p.accent })
                            .size(11.5),
                    );
                });
                ui.add_space(6.0);
            }

            match st.mode {
                RepMode::Learn => {
                    let line_names = st.current_line_names();
                    let line_nodes = st.current_line_nodes();
                    let active_step = line_nodes.get(st.learn_step_idx).cloned();
                    let awaiting_user = st.learn_wrong.is_none()
                        && !st.learn_line_complete
                        && st.learn_opp_reply_at.is_none()
                        && active_step.as_ref().map(|n| n.is_user_move).unwrap_or(false);
                    let cur_course_name = st
                        .current_course()
                        .map(|c| c.name.clone())
                        .unwrap_or_else(|| "Select course".to_string());
                    let cur_course_side = st
                        .current_course()
                        .map(|c| {
                            if c.color == "black" {
                                "Playing as Black"
                            } else {
                                "Playing as White"
                            }
                        })
                        .unwrap_or("Playing as White");
                    let cur_var_name = line_names
                        .get(st.learn_line_idx)
                        .cloned()
                        .unwrap_or_else(|| "Line".to_string());
                    let cur_var_short = format!("#{}", st.learn_line_idx + 1);

                    let card_h = ui.available_height().max(320.0);
                    egui::Frame::new()
                        .fill(p.bg_surface)
                        .stroke(Stroke::NONE)
                        .corner_radius(CornerRadius::same(16))
                        .inner_margin(egui::Margin::same(18))
                        .show(ui, |ui| {
                            let inner_w = ui.available_width().max(260.0);
                            ui.set_min_height((card_h - 36.0).max(260.0));
                            ui.set_max_width(inner_w);

                            // Header row: mode label + course selector + variation # selector
                            let mut picked_course: Option<usize> = None;
                            let mut picked_var: Option<usize> = None;
                            ui.horizontal(|ui| {
                                ui.spacing_mut().item_spacing.x = 8.0;
                                let mode_lbl = match st.learn_mode {
                                    LearnMode::Guided => "Learn",
                                    LearnMode::Drill => "Drill",
                                };
                                ui.label(
                                    RichText::new(mode_lbl)
                                        .color(p.text_muted)
                                        .size(12.0)
                                        .strong(),
                                );
                                egui::ComboBox::from_id_salt("learn_course_combo")
                                    .width((inner_w - 118.0).clamp(110.0, 240.0))
                                    .selected_text(
                                        RichText::new(&cur_course_name)
                                            .color(p.text_primary)
                                            .strong(),
                                    )
                                    .show_ui(ui, |ui| {
                                        for (i, c) in st.courses.iter().enumerate() {
                                            let tag = if c.color == "black" { "B" } else { "W" };
                                            let lbl = format!("[{}] {}", tag, c.name);
                                            if ui
                                                .selectable_label(st.learn_course_idx == i, lbl)
                                                .clicked()
                                            {
                                                picked_course = Some(i);
                                            }
                                        }
                                    });
                                egui::ComboBox::from_id_salt("learn_var_combo")
                                    .width(56.0)
                                    .selected_text(cur_var_short)
                                    .show_ui(ui, |ui| {
                                        for (i, vname) in line_names.iter().enumerate() {
                                            let lbl = format!("#{} {}", i + 1, vname);
                                            if ui
                                                .selectable_label(st.learn_line_idx == i, lbl)
                                                .clicked()
                                            {
                                                picked_var = Some(i);
                                            }
                                        }
                                    });
                            });
                            if let Some(ci) = picked_course {
                                st.learn_course_idx = ci;
                                st.learn_line_idx = 0;
                                st.start_learn_line(Some(Instant::now()));
                                if st.learn_opp_reply_at.is_some() {
                                    ctx.request_repaint_after(Duration::from_millis(60));
                                }
                            } else if let Some(vi) = picked_var {
                                st.learn_line_idx = vi;
                                st.start_learn_line(Some(Instant::now()));
                                if st.learn_opp_reply_at.is_some() {
                                    ctx.request_repaint_after(Duration::from_millis(60));
                                }
                            }

                            ui.add_space(20.0);

                            // High-contrast Coach Speech Bubble with piece avatar (strictly bounded width)
                            let (bubble_bg, bubble_fg, bubble_muted) = if p.is_light {
                                (
                                    egui::Color32::from_rgb(0x18, 0x1C, 0x24),
                                    egui::Color32::from_rgb(0xF3, 0xF4, 0xF6),
                                    egui::Color32::from_rgb(0xA1, 0xA8, 0xB8),
                                )
                            } else {
                                (
                                    egui::Color32::from_rgb(0xF3, 0xF4, 0xF6),
                                    egui::Color32::from_rgb(0x14, 0x17, 0x1F),
                                    egui::Color32::from_rgb(0x4B, 0x55, 0x63),
                                )
                            };

                            let bubble_w = (inner_w - 34.0 - 12.0).max(160.0);
                            ui.horizontal_top(|ui| {
                                ui.spacing_mut().item_spacing.x = 12.0;
                                let (av_rect, _) = ui.allocate_exact_size(
                                    egui::vec2(34.0, 34.0),
                                    egui::Sense::hover(),
                                );
                                ui.painter().circle_filled(av_rect.center(), 17.0, p.bg_elevated);
                                let tex = pieces.get(Color::White, Role::Knight);
                                let icon_r = av_rect.shrink(4.0);
                                ui.painter().image(
                                    tex.id(),
                                    icon_r,
                                    egui::Rect::from_min_max(
                                        egui::pos2(0.0, 0.0),
                                        egui::pos2(1.0, 1.0),
                                    ),
                                    egui::Color32::WHITE,
                                );

                                ui.allocate_ui_with_layout(
                                    egui::vec2(bubble_w, 0.0),
                                    egui::Layout::top_down(egui::Align::Min),
                                    |ui| {
                                        ui.set_max_width(bubble_w);
                                        egui::Frame::new()
                                            .fill(bubble_bg)
                                            .stroke(Stroke::NONE)
                                            .corner_radius(CornerRadius::same(14))
                                            .inner_margin(egui::Margin::same(16))
                                            .show(ui, |ui| {
                                                let text_w = (bubble_w - 32.0).max(120.0);
                                                ui.set_min_width(text_w);
                                                ui.set_max_width(text_w);
                                                ui.add(
                                                    egui::Label::new(
                                                        RichText::new(&st.learn_coach_msg)
                                                            .color(bubble_fg)
                                                            .size(14.0),
                                                    )
                                                    .wrap(),
                                                );

                                                if st.learn_show_hint && awaiting_user {
                                                    if let Some(ref node) = active_step {
                                                        if let Some((from_sq, _)) =
                                                            split_uci(&node.move_uci)
                                                        {
                                                            ui.add_space(6.0);
                                                            ui.add(
                                                                egui::Label::new(
                                                                    RichText::new(format!(
                                                                        "Hint: move the piece highlighted on {}.",
                                                                        from_sq
                                                                    ))
                                                                    .color(bubble_muted)
                                                                    .size(12.0),
                                                                )
                                                                .wrap(),
                                                            );
                                                        }
                                                    }
                                                }

                                                if st.learn_show_move && awaiting_user {
                                                    if let Some(ref node) = active_step {
                                                        ui.add_space(6.0);
                                                        ui.add(
                                                            egui::Label::new(
                                                                RichText::new(format!(
                                                                    "Recommended move: {}.",
                                                                    node.move_san
                                                                ))
                                                                .color(bubble_muted)
                                                                .size(12.0)
                                                                .strong(),
                                                            )
                                                            .wrap(),
                                                        );
                                                    }
                                                }

                                                if st.learn_wrong.is_some() {
                                                    ui.add_space(12.0);
                                                    ui.horizontal(|ui| {
                                                        let try_btn = egui::Button::new(
                                                            RichText::new("Try again")
                                                                .color(egui::Color32::WHITE)
                                                                .size(12.5)
                                                                .strong(),
                                                        )
                                                        .fill(egui::Color32::from_rgb(0x23, 0x27, 0x33))
                                                        .corner_radius(CornerRadius::same(8))
                                                        .stroke(Stroke::NONE)
                                                        .min_size(egui::vec2(88.0, 30.0));
                                                        if ui
                                                            .add(try_btn)
                                                            .on_hover_cursor(
                                                                egui::CursorIcon::PointingHand,
                                                            )
                                                            .clicked()
                                                        {
                                                            st.retry_learn_move();
                                                        }
                                                        let show_btn = egui::Button::new(
                                                            RichText::new("Show move")
                                                                .color(bubble_muted)
                                                                .size(12.0),
                                                        )
                                                        .frame(false);
                                                        if ui
                                                            .add(show_btn)
                                                            .on_hover_cursor(
                                                                egui::CursorIcon::PointingHand,
                                                            )
                                                            .clicked()
                                                        {
                                                            st.retry_learn_move();
                                                            st.learn_show_move = true;
                                                        }
                                                    });
                                                } else if st.learn_line_complete {
                                                    ui.add_space(12.0);
                                                    ui.horizontal(|ui| {
                                                        if ui
                                                            .add(primary_button("Next variation"))
                                                            .clicked()
                                                        {
                                                            st.next_learn_variation(Some(
                                                                Instant::now(),
                                                            ));
                                                            if st.learn_opp_reply_at.is_some() {
                                                                ctx.request_repaint_after(
                                                                    Duration::from_millis(60),
                                                                );
                                                            }
                                                        }
                                                        let replay_btn = egui::Button::new(
                                                            RichText::new("Replay")
                                                                .color(egui::Color32::WHITE)
                                                                .size(12.5),
                                                        )
                                                        .fill(egui::Color32::from_rgb(0x23, 0x27, 0x33))
                                                        .corner_radius(CornerRadius::same(8))
                                                        .stroke(Stroke::NONE)
                                                        .min_size(egui::vec2(72.0, 30.0));
                                                        if ui
                                                            .add(replay_btn)
                                                            .on_hover_cursor(
                                                                egui::CursorIcon::PointingHand,
                                                            )
                                                            .clicked()
                                                        {
                                                            st.start_learn_line(Some(
                                                                Instant::now(),
                                                            ));
                                                            if st.learn_opp_reply_at.is_some() {
                                                                ctx.request_repaint_after(
                                                                    Duration::from_millis(60),
                                                                );
                                                            }
                                                        }
                                                    });
                                                }
                                            });
                                    },
                                );
                            });

                            ui.add_space(18.0);

                            // Subtle context line + moves played so far (wrapped so panel never widens)
                            ui.add(
                                egui::Label::new(
                                    RichText::new(format!(
                                        "{}  |  {}",
                                        cur_var_name, cur_course_side
                                    ))
                                    .color(p.text_muted)
                                    .size(11.5),
                                )
                                .wrap(),
                            );
                            let strip = format_move_strip(&line_nodes, st.learn_step_idx);
                            if !strip.is_empty() {
                                ui.add_space(6.0);
                                ui.add(
                                    egui::Label::new(
                                        RichText::new(strip)
                                            .monospace()
                                            .color(p.text_secondary)
                                            .size(12.0),
                                    )
                                    .wrap(),
                                );
                            }

                            // Bottom control dock
                            ui.with_layout(egui::Layout::bottom_up(egui::Align::Min), |ui| {
                                ui.horizontal(|ui| {
                                    ui.spacing_mut().item_spacing.x = 6.0;
                                    let mode_btn_lbl = match st.learn_mode {
                                        LearnMode::Guided => "Mode: Learn",
                                        LearnMode::Drill => "Mode: Drill",
                                    };
                                    if ui
                                        .button(RichText::new(mode_btn_lbl).size(12.0))
                                        .on_hover_text("Switch between guided Learn and memory Drill")
                                        .clicked()
                                    {
                                        st.learn_mode = match st.learn_mode {
                                            LearnMode::Guided => LearnMode::Drill,
                                            LearnMode::Drill => LearnMode::Guided,
                                        };
                                        if awaiting_user {
                                            st.learn_coach_msg = st.prompt_for_user_step(None);
                                        }
                                    }
                                    if ui
                                        .add_enabled(
                                            awaiting_user,
                                            egui::Button::new(RichText::new("Hint").size(12.0)),
                                        )
                                        .on_hover_text("Highlight the square of the piece to move")
                                        .clicked()
                                    {
                                        st.learn_show_hint = true;
                                    }
                                    if ui
                                        .add_enabled(
                                            st.learn_step_idx > 0 || st.learn_wrong.is_some(),
                                            egui::Button::new(RichText::new("Undo").size(12.0)),
                                        )
                                        .clicked()
                                    {
                                        st.undo_learn_step();
                                    }
                                    ui.with_layout(
                                        egui::Layout::right_to_left(egui::Align::Center),
                                        |ui| {
                                            if ui
                                                .add_enabled(
                                                    st.learn_wrong.is_none()
                                                        && st.learn_step_idx < line_nodes.len(),
                                                    egui::Button::new(">"),
                                                )
                                                .on_hover_text("Next move")
                                                .clicked()
                                            {
                                                st.step_learn_next();
                                            }
                                            if ui
                                                .add_enabled(
                                                    st.learn_step_idx > 0
                                                        || st.learn_wrong.is_some(),
                                                    egui::Button::new("<"),
                                                )
                                                .on_hover_text("Previous move")
                                                .clicked()
                                            {
                                                st.step_learn_prev();
                                            }
                                        },
                                    );
                                });
                                ui.add_space(10.0);
                            });
                        });
                }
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
                                .color(p.text_muted)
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
                                .color(p.text_secondary)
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
                        ui.label(RichText::new("Family:").color(p.text_secondary).size(11.5));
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
                            studio_card_elevated(p).show(ui, |ui| {
                                ui.set_min_width(ui.available_width());
                                ui.horizontal_wrapped(|ui| {
                                    ui.label(
                                        RichText::new(&entry.eco)
                                            .monospace()
                                            .color(p.info_blue)
                                            .strong(),
                                    );
                                    ui.label(
                                        RichText::new(&entry.name)
                                            .color(p.text_primary)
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
                                                    p.text_muted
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
                                        .color(p.text_secondary)
                                        .size(11.0),
                                );
                                ui.horizontal(|ui| {
                                    ui.label(RichText::new("Side:").color(p.text_muted).size(11.0));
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
                                    if ui.add(primary_button("Play / Learn Line")).clicked() {
                                        if st.launch_catalog_entry_learn(
                                            store,
                                            entry,
                                            st.lib_import_color,
                                            Some(Instant::now()),
                                        ) && st.learn_opp_reply_at.is_some()
                                        {
                                            ctx.request_repaint_after(Duration::from_millis(60));
                                        }
                                    }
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
                            rows.push(LibRow::Header("MOST POPULAR", pop_indices.len(), p.info_blue));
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
                            rows.push(LibRow::Header("MOST POPULAR", pop_indices.len(), p.info_blue));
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
                                p.text_muted,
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
                                            .fill(p.bg_surface)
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
                                                                    .color(p.text_muted)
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
                                                    .color(p.text_muted)
                                                    .size(11.0),
                                            );
                                        });
                                    }
                                    LibRow::Entry(cat_idx) => {
                                        let entry = &catalog[cat_idx];
                                        let is_fav = st.is_favorite(&entry.pgn);
                                        let selected = st.lib_selected_idx == Some(cat_idx);
                                        let bg = if selected {
                                            p.bg_nested
                                        } else {
                                            egui::Color32::TRANSPARENT
                                        };
                                        ui.push_id(("lib_entry_row", row_i, cat_idx), |ui| {
                                            egui::Frame::new()
                                                .fill(bg)
                                                .stroke(Stroke::NONE)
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
                                                                            .color(p.info_blue)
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
                                                                                        if selected {
                                                                                            p.accent
                                                                                        } else {
                                                                                            p.text_primary
                                                                                        },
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
                                                                                        p.text_muted,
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
                                bp.rect_filled(bar_r, CornerRadius::same(4), p.track);
                                let m_target = if total_user > 0 {
                                    (mastered as f32 / total_user as f32).clamp(0.0, 1.0)
                                } else {
                                    0.0
                                };
                                let l_target = if total_user > 0 {
                                    (learning as f32 / total_user as f32).clamp(0.0, 1.0)
                                } else {
                                    0.0
                                };
                                let m_frac = ui
                                    .ctx()
                                    .animate_value_with_time(
                                        egui::Id::unique(("rep_mastery_m", st.selected_id)),
                                        m_target,
                                        0.24,
                                    )
                                    .clamp(0.0, 1.0);
                                let l_frac = ui
                                    .ctx()
                                    .animate_value_with_time(
                                        egui::Id::unique(("rep_mastery_l", st.selected_id)),
                                        l_target,
                                        0.24,
                                    )
                                    .clamp(0.0, (1.0 - m_frac).max(0.0));
                                let m_w = bar_r.width() * m_frac;
                                let l_w = bar_r.width() * l_frac;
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
                                        if let Some(rep_id) = st.active_rep.as_ref().map(|r| r.id) {
                                            if st.launch_custom_rep_learn(
                                                store,
                                                rep_id,
                                                true,
                                                Some(Instant::now()),
                                            ) && st.learn_opp_reply_at.is_some()
                                            {
                                                ctx.request_repaint_after(Duration::from_millis(60));
                                            }
                                        }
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
            }
        });

    egui::CentralPanel::default()
        .frame(
            egui::Frame::new()
                .fill(p.bg_base)
                .inner_margin(egui::Margin::same(10)),
        )
        .show(ui, |ui| match st.mode {
            RepMode::Learn => {
                let line_nodes = st.current_line_nodes();
                let active_step = line_nodes.get(st.learn_step_idx).cloned();
                let (display_fen, display_last) = st.current_learn_fen_and_last();
                let orientation = st
                    .current_course()
                    .map(|c| {
                        if c.color == "black" {
                            Color::Black
                        } else {
                            Color::White
                        }
                    })
                    .unwrap_or(Color::White);
                let course_name = st
                    .current_course()
                    .map(|c| c.name.clone())
                    .unwrap_or_else(|| "Opening Trainer".to_string());
                let grade_badge = st.learn_wrong.as_ref().map(|w| (w.to, "wrong"));
                let mut highlights = Vec::new();
                let mut arrows = Vec::new();
                if st.learn_wrong.is_none() && !st.learn_line_complete {
                    if let Some(ref node) = active_step {
                        if node.is_user_move {
                            if st.learn_show_hint {
                                if let Some((from_sq, _)) = split_uci(&node.move_uci) {
                                    highlights.push((from_sq, square_highlight_color("hint")));
                                }
                            }
                            if st.learn_show_move {
                                if let Some(a) =
                                    BoardArrow::from_uci(&node.move_uci, green_arrow_color())
                                {
                                    arrows.push(a);
                                }
                            }
                        }
                    }
                }
                let can_move = st.learn_wrong.is_none()
                    && !st.learn_line_complete
                    && st.learn_opp_reply_at.is_none()
                    && active_step.as_ref().map(|n| n.is_user_move).unwrap_or(false);
                let props = BoardProps {
                    id_salt: "repertoire_learn_board",
                    fen: &display_fen,
                    orientation,
                    theme: board_theme,
                    last_move: display_last,
                    highlights: &highlights,
                    arrows: &arrows,
                    eval_cp: None,
                    eval_mate: None,
                    show_eval_bar: false,
                    grade_badge,
                    white_player: PlayerStrip {
                        name: if orientation == Color::White {
                            &course_name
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
                            &course_name
                        } else {
                            "Opponent"
                        },
                        elo: None,
                        clock: None,
                        accuracy: None,
                        color: Color::Black,
                    },
                    can_move,
                    is_exploring: false,
                    can_prev: st.learn_step_idx > 0 || st.learn_wrong.is_some(),
                    can_next: st.learn_wrong.is_none() && st.learn_step_idx < line_nodes.len(),
                    show_autoplay: false,
                    is_playing: false,
                    autoplay_speed_label: None,
                    max_board_size: 1200.0,
                };
                let act = render_board_stage(ui, pieces, &props, &mut st.board);
                if act.first {
                    st.start_learn_line(Some(Instant::now()));
                    if st.learn_opp_reply_at.is_some() {
                        ctx.request_repaint_after(Duration::from_millis(60));
                    }
                } else if act.prev {
                    st.step_learn_prev();
                } else if act.next {
                    st.step_learn_next();
                }
                if let Some(pm) = act.user_move {
                    let expected_san = active_step.as_ref().map(|n| n.move_san.clone());
                    match st.submit_learn_move(
                        store,
                        pm.from,
                        pm.to,
                        pm.promotion,
                        Instant::now(),
                    ) {
                        Some(true) => {
                            audio.play_san(expected_san.as_deref());
                            if st.learn_line_complete {
                                audio.play(SoundKind::Correct);
                            }
                            if st.learn_opp_reply_at.is_some() {
                                ctx.request_repaint_after(Duration::from_millis(60));
                            }
                        }
                        Some(false) => {
                            audio.play(SoundKind::Wrong);
                        }
                        None => {}
                    }
                }
            }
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
            RepMode::Build => {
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
                let rep_name = st
                    .active_rep
                    .as_ref()
                    .map(|r| r.name.clone())
                    .unwrap_or_else(|| "Repertoire".to_string());
                let props = BoardProps {
                    id_salt: "repertoire_board",
                    fen: &build_fen,
                    orientation,
                    theme: board_theme,
                    last_move: build_last,
                    highlights: &[],
                    arrows: &[],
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
                    can_move: st.active_rep.is_some(),
                    is_exploring: false,
                    can_prev: st.hist_idx > 0,
                    can_next: st.hist_idx + 1 < st.history.len(),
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
                    if let (Some(rep), Ok(board)) = (st.active_rep.clone(), parse_fen(&build_fen)) {
                        if let Some(mv) = find_legal_move(&board, pm.from, pm.to, pm.promotion) {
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
                                    if let Ok(Some(updated_rep)) = store.get_repertoire(rep.id) {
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn learn_caro_kann_opponent_auto_reply_and_move_flow() {
        let store = Store::open_in_memory().expect("in-memory store");
        let mut st = RepertoireViewState::default();
        assert_eq!(st.mode, RepMode::Learn);

        st.refresh(&store, None);
        assert!(!st.courses.is_empty());
        assert_eq!(st.courses[0].id, "caro_kann");
        assert!(st.learn_opp_reply_at.is_some());

        let t0 = Instant::now();
        st.learn_opp_reply_at = Some(t0 + Duration::from_millis(360));
        let (early_san, early_wait) = st.poll_learn_opponent(t0 + Duration::from_millis(100));
        assert!(early_san.is_none());
        assert!(early_wait.is_some());

        let (played_san, _) = st.poll_learn_opponent(t0 + Duration::from_millis(400));
        assert_eq!(played_san.as_deref(), Some("e4"));
        assert_eq!(st.learn_step_idx, 1);
        assert!(st.learn_opp_reply_at.is_none());

        // Wrong legal move (...e5 instead of ...c6)
        let wrong = st.submit_learn_move(&store, Square::E7, Square::E5, None, t0);
        assert_eq!(wrong, Some(false));
        assert_eq!(st.learn_streak, 0);
        let wm = st.learn_wrong.as_ref().expect("wrong state set");
        assert_eq!(wm.to, Square::E5);
        assert_eq!(wm.expected_san, "c6");

        // Retry snaps back cleanly
        st.retry_learn_move();
        assert!(st.learn_wrong.is_none());
        assert_eq!(st.learn_step_idx, 1);

        // Correct move (...c6) increments streak, updates SRS, and arms opponent 2. d4
        let ok = st.submit_learn_move(
            &store,
            Square::C7,
            Square::C6,
            None,
            t0 + Duration::from_millis(500),
        );
        assert_eq!(ok, Some(true));
        assert_eq!(st.learn_streak, 1);
        assert_eq!(st.learn_step_idx, 2);
        assert!(st.learn_opp_reply_at.is_some());

        let srs = store.list_opening_srs("caro_kann").expect("srs map");
        assert!(!srs.is_empty());
    }

    #[test]
    fn learn_undo_and_line_completion() {
        let store = Store::open_in_memory().expect("in-memory store");
        let mut st = RepertoireViewState::default();
        st.refresh(&store, None);

        let mut now = Instant::now();
        let line = st.current_line_nodes();
        assert!(!line.is_empty());

        for node in &line {
            if !node.is_user_move {
                if st.learn_opp_reply_at.is_some() {
                    now += Duration::from_millis(500);
                    let _ = st.poll_learn_opponent(now);
                }
            } else {
                let (from, to) = split_uci(&node.move_uci).expect("valid uci");
                let res = st.submit_learn_move(&store, from, to, None, now);
                assert_eq!(res, Some(true));
            }
        }
        assert!(st.learn_line_complete);

        st.undo_learn_step();
        assert!(!st.learn_line_complete);
        assert!(st.learn_step_idx < line.len());

        let prev_line_idx = st.learn_line_idx;
        st.next_learn_variation(Some(now));
        assert_ne!(st.learn_line_idx, prev_line_idx);
        assert_eq!(st.learn_step_idx, 0);
        assert!(!st.learn_line_complete);
    }

    #[test]
    fn catalog_entry_launches_playable_course() {
        let store = Store::open_in_memory().expect("in-memory store");
        let mut st = RepertoireViewState::default();
        st.refresh(&store, None);

        let entry = opening_catalog()
            .iter()
            .find(|e| e.pgn.starts_with("1. e4"))
            .expect("catalog opening");
        let now = Instant::now();
        assert!(st.launch_catalog_entry_learn(&store, entry, Color::White, Some(now)));
        assert_eq!(st.mode, RepMode::Learn);
        let course = st.current_course().expect("active course");
        assert_eq!(course.name, entry.name);
        assert!(!course.nodes.is_empty());
        assert_eq!(course.nodes[0].move_san, "e4");
        assert!(course.nodes[0].is_user_move);

        let (from, to) = split_uci(&course.nodes[0].move_uci).expect("uci");
        assert_eq!(st.submit_learn_move(&store, from, to, None, now), Some(true));
    }
}
