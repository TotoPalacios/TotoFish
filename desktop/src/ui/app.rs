use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};

use crossbeam_channel::{unbounded, Receiver, Sender};
use eframe::egui;
use serde::{Deserialize, Serialize};
use shakmaty::{CastlingMode, Color, Position, Square};

use crate::academy::guess_move::{curated_master_games, score_candidate_move};
use crate::academy::models::CandidateScore;
use crate::analysis::diagnostics::compute_diagnostics;
use crate::analysis::llm::{narrate_move, test_llm_connection};
use crate::analysis::reviewer::{deep_review_key_moments, review_game};
use crate::audio::AudioPlayer;
use crate::chess_util::{
    find_legal_move, move_to_san, parse_fen, pos_to_fen, split_uci, uci_to_move, uci_to_san,
};
use crate::config::{AppPaths, EngineSettings, ReviewMode, STARTING_FEN};
use crate::db::store::Store;
use crate::engine::installer::{detect_stockfish, install_stockfish, verify_stockfish};
use crate::engine::uci::StockfishService;
use crate::importers::chesscom::fetch_chesscom_games;
use crate::importers::lichess::fetch_lichess_games;
use crate::importers::pgn::parse_pgn_games;
use crate::models::{
    BaseMove, BatchReviewStatus, DeepDiveSnapshot, EngineStatus, GameRecord, GameReview,
    ReviewProgress, SparringMoveResult,
};
use crate::ui::academy::{render_academy_view, AcademyHotkey, AcademyViewState};
use crate::ui::board::{
    blue_arrow_color, green_arrow_color, render_board_stage, BoardArrow, BoardInteraction,
    BoardProps, PlayerStrip,
};
use crate::ui::diagnostics_view::{render_diagnostics_view, DiagnosticsViewState};
use crate::ui::drills_view::{render_drills_view, DrillsSubTab, DrillsViewState, SparringSeed};
use crate::ui::home_view::{render_home_view, HomeViewProps, HomeViewState};
use crate::ui::modals::{
    render_import_modal, render_settings_modal, ImportAction, ImportModalState, SettingsAction,
    SettingsModalState,
};
use crate::ui::pieces::PieceTextures;
use crate::ui::repertoire_view::{render_repertoire_view, RepertoireViewState};
use crate::ui::review_panel::{
    render_review_panel, AnalysisTab, ReviewPanelProps, ReviewPanelState,
};
use crate::ui::theme::{
    apply_theme, display_text, install_fonts, palette, UiTheme, ACCENT_RED, BG_BASE, BG_ELEVATED,
    BG_SURFACE, BORDER_SUBTLE, TEXT_MUTED, TEXT_PRIMARY,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
enum AppView {
    #[default]
    Home,
    Analyze,
    Academy,
    Repertoire,
    Diagnostics,
    Drills,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct PersistedUiState {
    #[serde(default)]
    active_view: AppView,
    #[serde(default)]
    sidebar_collapsed: bool,
    #[serde(default)]
    orientation_black: bool,
    #[serde(default = "default_true")]
    deep_auto_follow: bool,
    #[serde(default)]
    ui_theme: UiTheme,
    #[serde(default)]
    pro_details: bool,
}

fn default_true() -> bool {
    true
}

impl Default for PersistedUiState {
    fn default() -> Self {
        Self {
            active_view: AppView::Home,
            sidebar_collapsed: false,
            orientation_black: false,
            deep_auto_follow: true,
            ui_theme: UiTheme::Dark,
            pro_details: false,
        }
    }
}

enum AppEvent {
    EngineStatus(EngineStatus),
    InstallProgress(String),
    InstallFinished(Result<EngineStatus, String>),
    LlmTestFinished(Result<String, String>),
    ImportFinished {
        imported: usize,
        skipped: usize,
        first_game_id: Option<i64>,
        error: Option<String>,
    },
    ReviewProgress(i64, ReviewProgress),
    ReviewFinished {
        game_id: i64,
        result: Result<(GameReview, usize), String>,
    },
    DeepReviewProgress(i64, ReviewProgress),
    DeepReviewFinished {
        game_id: i64,
        result: Result<GameReview, String>,
    },
    DeepDiveUpdate {
        run_id: u64,
        snap: DeepDiveSnapshot,
    },
    DeepDiveFinished {
        run_id: u64,
        error: Option<String>,
    },
    NarrationFinished {
        game_id: i64,
        ply: usize,
        result: Result<(String, String), String>,
    },
    BatchStatus(BatchReviewStatus),
    SparringReply(Result<SparringMoveResult, String>),
    AcademyGuessScored {
        game_id: String,
        score: CandidateScore,
    },
    AcademyEndgameReply {
        drill_id: String,
        result: Result<SparringMoveResult, String>,
    },
    AcademyHintReady {
        context_key: String,
        result: Result<(String, String), String>,
    },
}

#[derive(Debug, Clone)]
struct VariationState {
    base_fen: String,
    moves: Vec<(String, String, (Square, Square))>,
}

const LOGO_TOPBAR_DARK_PNG: &[u8] = include_bytes!("../../assets/icons/logo_topbar_dark.png");
const LOGO_TOPBAR_LIGHT_PNG: &[u8] = include_bytes!("../../assets/icons/logo_topbar_light.png");
const LOGO_HERO_DARK_PNG: &[u8] = include_bytes!("../../assets/icons/logo_dark_mode.png");
const LOGO_HERO_LIGHT_PNG: &[u8] = include_bytes!("../../assets/icons/logo_light_mode.png");

fn load_png_texture(ctx: &egui::Context, name: &str, bytes: &[u8]) -> egui::TextureHandle {
    let img = match eframe::icon_data::from_png_bytes(bytes) {
        Ok(icon) => egui::ColorImage::from_rgba_unmultiplied(
            [icon.width as usize, icon.height as usize],
            &icon.rgba,
        ),
        Err(_) => egui::ColorImage::filled([1, 1], egui::Color32::TRANSPARENT),
    };
    ctx.load_texture(name, img, egui::TextureOptions::LINEAR)
}

pub struct TotoFishApp {
    paths: AppPaths,
    store: Arc<Store>,
    engine: StockfishService,
    audio: AudioPlayer,
    settings: EngineSettings,
    engine_status: EngineStatus,
    pieces: PieceTextures,
    logo_dark: egui::TextureHandle,
    logo_light: egui::TextureHandle,
    logo_hero_dark: egui::TextureHandle,
    logo_hero_light: egui::TextureHandle,
    ui_theme: UiTheme,
    pro_details: bool,

    tx: Sender<AppEvent>,
    rx: Receiver<AppEvent>,

    active_view: AppView,
    sidebar_collapsed: bool,
    games: Vec<GameRecord>,
    source_filter: String,
    search_query: String,

    selected_game: Option<GameRecord>,
    base_moves: Vec<BaseMove>,
    active_review: Option<GameReview>,
    current_ply: usize,
    orientation: Color,
    variation: Option<VariationState>,
    standalone_fen: Option<String>,
    analyze_board: BoardInteraction,
    autoplay: bool,
    autoplay_next_at: Option<Instant>,
    autoplay_speed_idx: u8, // 0 = 0.5x, 1 = 1x, 2 = 2x

    review_mode: ReviewMode,
    review_depth: u32,
    is_reviewing: bool,
    review_progress: Option<ReviewProgress>,
    review_error: Option<String>,
    review_cancel: Option<Arc<AtomicBool>>,

    is_deep_reviewing: bool,
    deep_review_progress: Option<ReviewProgress>,

    deep_target_depth: u32,
    deep_multipv: usize,
    deep_auto_follow: bool,
    deep_running: bool,
    deep_run_id: u64,
    deep_stop: Option<Arc<AtomicBool>>,
    deep_snapshot: Option<DeepDiveSnapshot>,
    deep_error: Option<String>,
    deep_last_fen: String,
    deep_debounce_due: Option<Instant>,

    narrating_ply: Option<usize>,
    batch_status: BatchReviewStatus,
    batch_cancel: Option<Arc<AtomicBool>>,

    home_state: HomeViewState,
    review_panel: ReviewPanelState,
    academy_state: AcademyViewState,
    repertoire_state: RepertoireViewState,
    diagnostics_state: DiagnosticsViewState,
    drills_state: DrillsViewState,
    import_modal: ImportModalState,
    settings_modal: SettingsModalState,
}

impl TotoFishApp {
    pub fn new(cc: &eframe::CreationContext<'_>) -> Self {
        install_fonts(&cc.egui_ctx);
        let persisted: PersistedUiState = cc
            .storage
            .and_then(|s| eframe::get_value(s, eframe::APP_KEY))
            .unwrap_or_default();
        apply_theme(&cc.egui_ctx, persisted.ui_theme);

        let paths = AppPaths::default_paths();
        let _ = paths.ensure_dirs();
        let store = Arc::new(Store::open(&paths.db_path).expect("failed to open sqlite store"));
        let settings_map = store.get_settings().unwrap_or_default();
        let settings = EngineSettings::from_settings_map(&settings_map);
        let audio = AudioPlayer::new(settings.sound_muted);
        let engine = StockfishService::new(settings.clone(), paths.bin_dir.clone());
        let pieces = PieceTextures::load(&cc.egui_ctx);
        let logo_dark = load_png_texture(&cc.egui_ctx, "totofish_logo_dark", LOGO_TOPBAR_DARK_PNG);
        let logo_light = load_png_texture(&cc.egui_ctx, "totofish_logo_light", LOGO_TOPBAR_LIGHT_PNG);
        let logo_hero_dark = load_png_texture(&cc.egui_ctx, "totofish_hero_dark", LOGO_HERO_DARK_PNG);
        let logo_hero_light = load_png_texture(&cc.egui_ctx, "totofish_hero_light", LOGO_HERO_LIGHT_PNG);

        let (tx, rx) = unbounded();
        let games = store.list_games(None, None, 300).unwrap_or_default();

        let mut home_state = HomeViewState::default();
        home_state.refresh(&store);

        let mut app = Self {
            review_mode: settings.review_mode,
            review_depth: settings.review_depth,
            deep_target_depth: settings.deep_depth,
            deep_multipv: settings.deep_multipv,
            import_modal: ImportModalState::new(&settings),
            settings_modal: SettingsModalState::from_settings(&settings),
            drills_state: DrillsViewState::new(&settings),
            paths,
            store,
            engine,
            audio,
            settings,
            engine_status: EngineStatus::default(),
            pieces,
            logo_dark,
            logo_light,
            logo_hero_dark,
            logo_hero_light,
            ui_theme: persisted.ui_theme,
            pro_details: persisted.pro_details,
            tx,
            rx,
            active_view: persisted.active_view,
            sidebar_collapsed: persisted.sidebar_collapsed,
            games,
            source_filter: "all".to_string(),
            search_query: String::new(),
            selected_game: None,
            base_moves: Vec::new(),
            active_review: None,
            current_ply: 0,
            orientation: if persisted.orientation_black {
                Color::Black
            } else {
                Color::White
            },
            variation: None,
            standalone_fen: None,
            analyze_board: BoardInteraction::default(),
            autoplay: false,
            autoplay_next_at: None,
            autoplay_speed_idx: 1,
            is_reviewing: false,
            review_progress: None,
            review_error: None,
            review_cancel: None,
            is_deep_reviewing: false,
            deep_review_progress: None,
            deep_auto_follow: persisted.deep_auto_follow,
            deep_running: false,
            deep_run_id: 0,
            deep_stop: None,
            deep_snapshot: None,
            deep_error: None,
            deep_last_fen: String::new(),
            deep_debounce_due: None,
            narrating_ply: None,
            batch_status: BatchReviewStatus::default(),
            batch_cancel: None,
            home_state,
            review_panel: ReviewPanelState::default(),
            academy_state: AcademyViewState::default(),
            repertoire_state: RepertoireViewState::default(),
            diagnostics_state: DiagnosticsViewState::default(),
        };

        app.refresh_engine_status_async(&cc.egui_ctx);
        app.refresh_diagnostics();
        let start_view = app.active_view;
        if let Some(first_id) = app.games.first().map(|g| g.id) {
            app.open_game(first_id, 0);
        }
        app.active_view = start_view;
        app
    }

    fn refresh_engine_status_async(&self, ctx: &egui::Context) {
        let tx = self.tx.clone();
        let configured = self.settings.stockfish_path.clone();
        let bin_dir = self.paths.bin_dir.clone();
        let engine = self.engine.clone();
        let ctx_c = ctx.clone();
        std::thread::spawn(move || {
            let status = match detect_stockfish(configured.as_deref(), Some(&bin_dir)) {
                Some(path) => match verify_stockfish(&path) {
                    Ok(info) => {
                        engine.warm_pool_async();
                        EngineStatus {
                            available: true,
                            path: Some(info.path),
                            name: Some(info.name),
                            author: Some(info.author),
                            error: None,
                        }
                    }
                    Err(e) => EngineStatus {
                        available: false,
                        path: Some(path.to_string_lossy().to_string()),
                        name: None,
                        author: None,
                        error: Some(e.to_string()),
                    },
                },
                None => EngineStatus {
                    available: false,
                    path: None,
                    name: None,
                    author: None,
                    error: Some("Stockfish not found.".to_string()),
                },
            };
            let _ = tx.send(AppEvent::EngineStatus(status));
            ctx_c.request_repaint();
        });
    }

    fn refresh_games(&mut self) {
        let src = if self.source_filter == "all" {
            None
        } else {
            Some(self.source_filter.as_str())
        };
        let q = if self.search_query.trim().is_empty() {
            None
        } else {
            Some(self.search_query.trim())
        };
        if let Ok(list) = self.store.list_games(src, q, 300) {
            self.games = list;
        }
    }

    fn main_account_players(
        &self,
        all_players: &[crate::models::PlayerOption],
    ) -> Vec<crate::models::PlayerOption> {
        let mut configured: Vec<String> = Vec::new();
        for raw in [
            self.settings.default_chesscom_user.trim(),
            self.settings.default_lichess_user.trim(),
        ] {
            if !raw.is_empty()
                && !configured.iter().any(|u| u.eq_ignore_ascii_case(raw))
            {
                configured.push(raw.to_string());
            }
        }
        let matched: Vec<crate::models::PlayerOption> = all_players
            .iter()
            .filter(|p| configured.iter().any(|u| u.eq_ignore_ascii_case(&p.name)))
            .cloned()
            .collect();
        if !matched.is_empty() {
            matched
        } else {
            all_players.first().cloned().into_iter().collect()
        }
    }

    fn refresh_diagnostics(&mut self) {
        let all_players = self.store.list_players(50).unwrap_or_default();
        let players = self.main_account_players(&all_players);
        if self.diagnostics_state.player_filter.is_empty()
            || !players
                .iter()
                .any(|p| p.name.eq_ignore_ascii_case(&self.diagnostics_state.player_filter))
        {
            self.diagnostics_state.player_filter = players
                .first()
                .map(|p| p.name.clone())
                .unwrap_or_default();
        }
        let player = if self.diagnostics_state.player_filter.is_empty() {
            None
        } else {
            Some(self.diagnostics_state.player_filter.as_str())
        };
        let color = if self.diagnostics_state.color_filter == "all" {
            None
        } else {
            Some(self.diagnostics_state.color_filter.as_str())
        };
        let tc = if self.diagnostics_state.time_class_filter == "all" {
            None
        } else {
            Some(self.diagnostics_state.time_class_filter.as_str())
        };
        let total = self.store.list_games(None, None, 10_000).map(|v| v.len()).unwrap_or(0);
        let bundles = self
            .store
            .get_reviewed_games_and_moves(player, color, tc)
            .map(|(_, b)| b)
            .unwrap_or_default();
        let activity = self.store.get_activity_summary().unwrap_or_default();
        self.diagnostics_state.data = Some(compute_diagnostics(
            total, &bundles, player, color, tc, players, activity,
        ));
        self.diagnostics_state.dirty = false;
    }

    fn open_game(&mut self, game_id: i64, ply: usize) {
        if let Ok(Some(game)) = self.store.get_game(game_id) {
            self.base_moves = parse_pgn_games(&game.pgn, &game.source)
                .into_iter()
                .next()
                .map(|p| p.moves)
                .unwrap_or_default();
            self.active_review = self.store.get_latest_review(game_id).ok().flatten();
            let max_ply = self.total_plies();
            self.current_ply = ply.min(max_ply);
            self.selected_game = Some(game);
            self.variation = None;
            self.standalone_fen = None;
            self.stop_autoplay();
            self.review_error = None;
            self.analyze_board.clear_annotations();
            self.review_panel.explorer.invalidate();
            self.review_panel.export_status = None;
            self.active_view = AppView::Analyze;
        }
    }

    fn total_plies(&self) -> usize {
        if let Some(ref r) = self.active_review {
            r.moves.len()
        } else {
            self.base_moves.len()
        }
    }

    fn active_fen(&self) -> String {
        if let Some(ref var) = self.variation {
            if let Some((fen, _, _)) = var.moves.last() {
                return fen.clone();
            }
            return var.base_fen.clone();
        }
        if let Some(ref fen) = self.standalone_fen {
            return fen.clone();
        }
        if self.current_ply == 0 {
            if let Some(ref r) = self.active_review {
                if let Some(first) = r.moves.first() {
                    return first.fen_before.clone();
                }
            }
            if let Some(first) = self.base_moves.first() {
                return first.fen_before.clone();
            }
            return STARTING_FEN.to_string();
        }
        if let Some(ref r) = self.active_review {
            if let Some(m) = r.moves.get(self.current_ply - 1) {
                return m.fen_after.clone();
            }
        }
        if let Some(m) = self.base_moves.get(self.current_ply - 1) {
            return m.fen_after.clone();
        }
        STARTING_FEN.to_string()
    }

    fn active_last_move(&self) -> Option<(Square, Square)> {
        if let Some(ref var) = self.variation {
            return var.moves.last().map(|(_, _, lm)| *lm);
        }
        if self.standalone_fen.is_some() || self.current_ply == 0 {
            return None;
        }
        let uci = self
            .active_review
            .as_ref()
            .and_then(|r| r.moves.get(self.current_ply - 1).map(|m| m.uci.as_str()))
            .or_else(|| self.base_moves.get(self.current_ply - 1).map(|m| m.uci.as_str()))?;
        split_uci(uci)
    }

    fn active_eval(&self) -> (Option<i32>, Option<i32>) {
        if self.variation.is_some() {
            if let Some(ref snap) = self.deep_snapshot {
                if snap.fen == self.active_fen() {
                    if let Some(top) = snap.lines.first() {
                        return (top.cp, top.mate);
                    }
                }
            }
        }
        if let Some(ref r) = self.active_review {
            if self.current_ply == 0 {
                if let Some(first) = r.moves.first() {
                    return (first.eval_before_cp, first.mate_before);
                }
            } else if let Some(m) = r.moves.get(self.current_ply - 1) {
                return (m.eval_after_cp, m.mate_after);
            }
        }
        if let Some(ref snap) = self.deep_snapshot {
            if snap.fen == self.active_fen() {
                if let Some(top) = snap.lines.first() {
                    return (top.cp, top.mate);
                }
            }
        }
        (None, None)
    }

    fn step_ply(&mut self, next_ply: usize, play_sound: bool) {
        let clamped = next_ply.min(self.total_plies());
        if clamped != self.current_ply || self.variation.is_some() {
            let forward = clamped > self.current_ply;
            self.variation = None;
            self.current_ply = clamped;
            if play_sound && forward && clamped > 0 {
                let san = self
                    .active_review
                    .as_ref()
                    .and_then(|r| r.moves.get(clamped - 1).map(|m| m.san.as_str()))
                    .or_else(|| self.base_moves.get(clamped - 1).map(|m| m.san.as_str()));
                self.audio.play_san(san);
            }
        }
    }

    fn play_variation_uci(&mut self, uci: &str) {
        let fen = self.active_fen();
        let Ok(mut board) = parse_fen(&fen) else { return };
        let Some(mv) = uci_to_move(&board, uci) else { return };
        let san = move_to_san(&board, mv);
        let canon = mv.to_uci(CastlingMode::Standard).to_string();
        board.play_unchecked(mv);
        let next_fen = pos_to_fen(&board);
        let Some(lm) = split_uci(&canon) else { return };
        self.audio.play_san(Some(&san));
        if let Some(ref mut var) = self.variation {
            var.moves.push((next_fen, canon, lm));
        } else {
            self.variation = Some(VariationState {
                base_fen: fen,
                moves: vec![(next_fen, canon, lm)],
            });
        }
    }

    fn explore_pv_line(&mut self, base_fen: &str, pv: &[String]) {
        let Ok(mut board) = parse_fen(base_fen) else { return };
        let mut built = Vec::new();
        let mut last_san = None;
        for uci in pv {
            let Some(mv) = uci_to_move(&board, uci) else { break };
            last_san = Some(move_to_san(&board, mv));
            let canon = mv.to_uci(CastlingMode::Standard).to_string();
            board.play_unchecked(mv);
            if let Some(lm) = split_uci(&canon) {
                built.push((pos_to_fen(&board), canon, lm));
            }
        }
        if !built.is_empty() {
            self.audio.play_san(last_san.as_deref());
            self.variation = Some(VariationState {
                base_fen: base_fen.to_string(),
                moves: built,
            });
        }
    }

    fn stop_deep_dive(&mut self) {
        if let Some(flag) = self.deep_stop.take() {
            flag.store(true, Ordering::Relaxed);
        }
        self.deep_running = false;
        self.deep_debounce_due = None;
    }

    fn start_deep_dive(&mut self, ctx: &egui::Context, fen: &str) {
        if !self.engine_status.available {
            return;
        }
        self.stop_deep_dive();
        self.deep_run_id += 1;
        let run_id = self.deep_run_id;
        let stop = Arc::new(AtomicBool::new(false));
        self.deep_stop = Some(Arc::clone(&stop));
        self.deep_running = true;
        self.deep_error = None;
        self.deep_last_fen = fen.to_string();

        // check persistent cache first for instant display
        if let Ok(Some(cached)) = self.store.get_deep_eval(fen, self.deep_target_depth, self.deep_multipv) {
            self.deep_snapshot = Some(DeepDiveSnapshot {
                fen: fen.to_string(),
                engine_name: cached.engine_name,
                depth: cached.depth,
                nodes: cached.nodes,
                nps: cached.lines.first().map(|l| l.nps).unwrap_or(0),
                time_ms: 0,
                lines: cached.lines,
                cached: true,
            });
            self.deep_running = false;
            return;
        }

        let engine = self.engine.clone();
        let store = Arc::clone(&self.store);
        let fen_owned = fen.to_string();
        let depth = self.deep_target_depth;
        let multipv = self.deep_multipv;
        let tx = self.tx.clone();
        let ctx_c = ctx.clone();

        std::thread::spawn(move || {
            let res = engine.stream_deep_dive(&fen_owned, Some(depth), multipv, &stop, |snap| {
                let _ = tx.send(AppEvent::DeepDiveUpdate { run_id, snap });
                ctx_c.request_repaint();
            });
            match res {
                Ok(final_snap) => {
                    if !stop.load(Ordering::Relaxed) && !final_snap.lines.is_empty() {
                        let _ = store.save_deep_eval(
                            &fen_owned,
                            &final_snap.engine_name,
                            final_snap.depth,
                            multipv as u32,
                            &final_snap.lines,
                        );
                    }
                    let _ = tx.send(AppEvent::DeepDiveFinished { run_id, error: None });
                }
                Err(e) => {
                    let _ = tx.send(AppEvent::DeepDiveFinished {
                        run_id,
                        error: Some(e.to_string()),
                    });
                }
            }
            ctx_c.request_repaint();
        });
    }

    fn start_review(&mut self, ctx: &egui::Context) {
        let Some(game) = self.selected_game.clone() else { return };
        if self.is_reviewing || !self.engine_status.available {
            return;
        }
        let cancel = Arc::new(AtomicBool::new(false));
        self.review_cancel = Some(Arc::clone(&cancel));
        self.is_reviewing = true;
        self.review_error = None;
        self.review_progress = Some(ReviewProgress {
            done: 0,
            total: game.ply_count.max(1),
            percent: 0.0,
            label: Some("Starting...".to_string()),
        });

        let store = Arc::clone(&self.store);
        let engine = self.engine.clone();
        let settings = self.settings.clone();
        let mode = self.review_mode;
        let depth_override = if mode == ReviewMode::Exact {
            Some(self.review_depth)
        } else {
            None
        };
        let tx = self.tx.clone();
        let ctx_c = ctx.clone();
        let gid = game.id;

        std::thread::spawn(move || {
            let res = review_game(
                &store,
                &engine,
                &settings,
                &game,
                mode,
                depth_override,
                Some(&cancel),
                |p| {
                    let _ = tx.send(AppEvent::ReviewProgress(gid, p));
                    ctx_c.request_repaint();
                },
            )
            .map_err(|e| e.to_string());
            let _ = tx.send(AppEvent::ReviewFinished {
                game_id: gid,
                result: res,
            });
            ctx_c.request_repaint();
        });
    }

    fn start_deep_review(&mut self, ctx: &egui::Context) {
        let (Some(game), Some(review)) = (self.selected_game.clone(), self.active_review.clone()) else {
            return;
        };
        if self.is_deep_reviewing || !self.engine_status.available {
            return;
        }
        let cancel = Arc::new(AtomicBool::new(false));
        self.review_cancel = Some(Arc::clone(&cancel));
        self.is_deep_reviewing = true;
        self.deep_review_progress = Some(ReviewProgress {
            done: 0,
            total: 1,
            percent: 0.0,
            label: Some("Smart Deep Review".to_string()),
        });

        let store = Arc::clone(&self.store);
        let engine = self.engine.clone();
        let depth = self.deep_target_depth;
        let multipv = self.deep_multipv;
        let tx = self.tx.clone();
        let ctx_c = ctx.clone();
        let gid = game.id;

        std::thread::spawn(move || {
            let res = deep_review_key_moments(
                &store,
                &engine,
                &game,
                &review,
                depth,
                multipv,
                10,
                Some(&cancel),
                |p| {
                    let _ = tx.send(AppEvent::DeepReviewProgress(gid, p));
                    ctx_c.request_repaint();
                },
            )
            .map_err(|e| e.to_string());
            let _ = tx.send(AppEvent::DeepReviewFinished {
                game_id: gid,
                result: res,
            });
            ctx_c.request_repaint();
        });
    }

    fn start_batch_review(&mut self, ctx: &egui::Context, mode: ReviewMode, limit: usize) {
        if self.batch_status.running || !self.engine_status.available {
            return;
        }
        let targets = self
            .store
            .list_unreviewed_games(limit, None, None)
            .unwrap_or_default();
        if targets.is_empty() {
            self.batch_status = BatchReviewStatus {
                running: false,
                done: 0,
                total: 0,
                current_label: Some("No unreviewed games.".to_string()),
                ..Default::default()
            };
            return;
        }
        let cancel = Arc::new(AtomicBool::new(false));
        self.batch_cancel = Some(Arc::clone(&cancel));
        let total = targets.len();
        let tx = self.tx.clone();
        let ctx_c = ctx.clone();
        let store = Arc::clone(&self.store);
        let engine = self.engine.clone();
        let settings = self.settings.clone();

        self.batch_status = BatchReviewStatus {
            running: true,
            done: 0,
            total,
            mode: mode.label().to_string(),
            depth: mode.preset().depth,
            ..Default::default()
        };

        std::thread::spawn(move || {
            let mut status = BatchReviewStatus {
                running: true,
                done: 0,
                total,
                mode: mode.label().to_string(),
                depth: mode.preset().depth,
                ..Default::default()
            };
            for (idx, game) in targets.into_iter().enumerate() {
                if cancel.load(Ordering::Relaxed) {
                    status.cancelled = true;
                    break;
                }
                status.current_game_id = Some(game.id);
                status.current_label = Some(format!("{} vs {}", game.white_player, game.black_player));
                status.current_ply_pct = 0.0;
                let _ = tx.send(AppEvent::BatchStatus(status.clone()));
                ctx_c.request_repaint();

                let tx_p = tx.clone();
                let ctx_p = ctx_c.clone();
                let mut snap = status.clone();
                let res = review_game(
                    &store,
                    &engine,
                    &settings,
                    &game,
                    mode,
                    None,
                    Some(&cancel),
                    |p| {
                        snap.current_ply_pct = p.percent;
                        let _ = tx_p.send(AppEvent::BatchStatus(snap.clone()));
                        ctx_p.request_repaint();
                    },
                );
                match res {
                    Ok((_, created)) => {
                        status.drills_created += created;
                    }
                    Err(e) => {
                        if cancel.load(Ordering::Relaxed) {
                            status.cancelled = true;
                            break;
                        }
                        status.errors.push(e.to_string());
                    }
                }
                status.done = idx + 1;
            }
            status.running = false;
            status.current_game_id = None;
            status.current_ply_pct = 0.0;
            let _ = tx.send(AppEvent::BatchStatus(status));
            ctx_c.request_repaint();
        });
    }

    fn drain_events(&mut self, ctx: &egui::Context) {
        while let Ok(ev) = self.rx.try_recv() {
            match ev {
                AppEvent::EngineStatus(s) => {
                    self.engine_status = s;
                }
                AppEvent::InstallProgress(msg) => {
                    self.settings_modal.install_progress = msg;
                }
                AppEvent::InstallFinished(res) => {
                    self.settings_modal.installing = false;
                    match res {
                        Ok(st) => {
                            self.engine_status = st.clone();
                            self.settings.stockfish_path = st.path.clone();
                            self.settings_modal.stockfish_path_text =
                                st.path.clone().unwrap_or_default();
                            let _ = self.store.update_settings(&self.settings.to_settings_map());
                            self.engine.reconfigure(self.settings.clone());
                            self.engine.warm_pool_async();
                            self.settings_modal.status =
                                Some(format!("Installed {}", st.name.unwrap_or_else(|| "Stockfish".into())));
                            self.settings_modal.error = None;
                        }
                        Err(err) => {
                            self.settings_modal.error = Some(err);
                        }
                    }
                }
                AppEvent::LlmTestFinished(res) => {
                    self.settings_modal.testing_llm = false;
                    match res {
                        Ok(reply) => {
                            self.settings_modal.status = Some(format!("LLM connected: {}", reply));
                            self.settings_modal.error = None;
                        }
                        Err(e) => {
                            self.settings_modal.error = Some(e);
                        }
                    }
                }
                AppEvent::ImportFinished {
                    imported,
                    skipped,
                    first_game_id,
                    error,
                } => {
                    self.import_modal.busy = false;
                    if let Some(err) = error {
                        self.import_modal.error = Some(err);
                    } else {
                        self.import_modal.status = Some(format!(
                            "Imported {} new game{} ({} already saved).",
                            imported,
                            if imported == 1 { "" } else { "s" },
                            skipped
                        ));
                        self.refresh_games();
                        self.refresh_diagnostics();
                        if let Some(id) = first_game_id {
                            self.open_game(id, 0);
                            self.import_modal.open = false;
                        }
                    }
                }
                AppEvent::ReviewProgress(gid, p) => {
                    if self.selected_game.as_ref().map(|g| g.id) == Some(gid) {
                        self.review_progress = Some(p);
                    }
                }
                AppEvent::ReviewFinished { game_id, result } => {
                    self.is_reviewing = false;
                    self.review_progress = None;
                    self.review_cancel = None;
                    match result {
                        Ok((review, _drills)) => {
                            if self.selected_game.as_ref().map(|g| g.id) == Some(game_id) {
                                self.active_review = Some(review);
                            }
                            self.refresh_games();
                            self.refresh_diagnostics();
                            self.drills_state.reload_drills(&self.store);
                        }
                        Err(err) => {
                            self.review_error = Some(err);
                        }
                    }
                }
                AppEvent::DeepReviewProgress(gid, p) => {
                    if self.selected_game.as_ref().map(|g| g.id) == Some(gid) {
                        self.deep_review_progress = Some(p);
                    }
                }
                AppEvent::DeepReviewFinished { game_id, result } => {
                    self.is_deep_reviewing = false;
                    self.deep_review_progress = None;
                    match result {
                        Ok(review) => {
                            if self.selected_game.as_ref().map(|g| g.id) == Some(game_id) {
                                self.active_review = Some(review);
                            }
                            self.refresh_games();
                            self.refresh_diagnostics();
                        }
                        Err(err) => {
                            self.review_error = Some(err);
                        }
                    }
                }
                AppEvent::DeepDiveUpdate { run_id, snap } => {
                    if run_id == self.deep_run_id {
                        self.deep_snapshot = Some(snap);
                    }
                }
                AppEvent::DeepDiveFinished { run_id, error } => {
                    if run_id == self.deep_run_id {
                        self.deep_running = false;
                        if let Some(err) = error {
                            self.deep_error = Some(err);
                        }
                    }
                }
                AppEvent::NarrationFinished {
                    game_id,
                    ply,
                    result,
                } => {
                    self.narrating_ply = None;
                    if let Ok((hl, exp)) = result {
                        if let Some(ref mut r) = self.active_review {
                            if r.game_id == game_id {
                                let _ = self.store.update_move_explanation(r.id, ply, &hl, &exp);
                                if let Some(m) = r.moves.iter_mut().find(|m| m.ply == ply) {
                                    m.headline = hl;
                                    m.explanation = exp;
                                }
                            }
                        }
                    }
                }
                AppEvent::BatchStatus(s) => {
                    let finished = self.batch_status.running && !s.running;
                    self.batch_status = s;
                    if finished {
                        self.batch_cancel = None;
                        self.refresh_games();
                        self.refresh_diagnostics();
                        self.drills_state.reload_drills(&self.store);
                    }
                }
                AppEvent::SparringReply(res) => {
                    self.drills_state.apply_sparring_reply(res, &self.audio);
                    let _ = ctx;
                }
                AppEvent::AcademyGuessScored { game_id, score } => {
                    self.academy_state
                        .apply_guess_score(&self.store, &game_id, score);
                }
                AppEvent::AcademyEndgameReply { drill_id, result } => {
                    self.academy_state
                        .apply_endgame_reply(&self.store, &self.audio, &drill_id, result);
                }
                AppEvent::AcademyHintReady {
                    context_key,
                    result,
                } => {
                    self.academy_state.apply_hint_ready(&context_key, result);
                }
            }
        }
    }

    fn handle_shortcuts(&mut self, ctx: &egui::Context) {
        if ctx.egui_wants_keyboard_input() {
            return;
        }
        let mut press_left = false;
        let mut press_right = false;
        let mut press_home = false;
        let mut press_end = false;
        let mut press_f = false;
        let mut press_h = false;
        let mut press_space = false;
        let mut press_esc = false;
        let mut rating: Option<u8> = None;

        ctx.input(|i| {
            press_left = i.key_pressed(egui::Key::ArrowLeft);
            press_right = i.key_pressed(egui::Key::ArrowRight);
            press_home = i.key_pressed(egui::Key::Home);
            press_end = i.key_pressed(egui::Key::End);
            press_f = i.key_pressed(egui::Key::F);
            press_h = i.key_pressed(egui::Key::H);
            press_space = i.key_pressed(egui::Key::Space);
            press_esc = i.key_pressed(egui::Key::Escape);
            if i.key_pressed(egui::Key::Num1) {
                rating = Some(1);
            } else if i.key_pressed(egui::Key::Num2) {
                rating = Some(2);
            } else if i.key_pressed(egui::Key::Num3) {
                rating = Some(3);
            } else if i.key_pressed(egui::Key::Num4) {
                rating = Some(4);
            }
        });

        if press_esc {
            if self.import_modal.open {
                self.import_modal.open = false;
                return;
            }
            if self.settings_modal.open {
                self.settings_modal.open = false;
                return;
            }
            if self.variation.is_some() {
                self.variation = None;
                return;
            }
            if self.autoplay {
                self.stop_autoplay();
                return;
            }
        }

        if let Some(r) = rating {
            if self.active_view == AppView::Repertoire {
                self.repertoire_state.handle_rating_hotkey(&self.store, r);
            } else if self.active_view == AppView::Academy {
                self.academy_state
                    .handle_hotkey(&self.store, AcademyHotkey::Rate(r));
            }
        }

        if self.active_view == AppView::Academy {
            if press_left {
                self.academy_state
                    .handle_hotkey(&self.store, AcademyHotkey::Left);
            } else if press_right {
                self.academy_state
                    .handle_hotkey(&self.store, AcademyHotkey::Right);
            } else if press_home {
                self.academy_state
                    .handle_hotkey(&self.store, AcademyHotkey::Home);
            } else if press_end {
                self.academy_state
                    .handle_hotkey(&self.store, AcademyHotkey::End);
            } else if press_f {
                self.academy_state
                    .handle_hotkey(&self.store, AcademyHotkey::Flip);
            } else if press_h {
                self.academy_state
                    .handle_hotkey(&self.store, AcademyHotkey::Hint);
            }
        }

        if self.active_view == AppView::Analyze {
            if press_space {
                self.toggle_autoplay(ctx);
            } else if press_left && self.current_ply > 0 {
                self.stop_autoplay();
                self.step_ply(self.current_ply - 1, true);
            } else if press_right && self.current_ply < self.total_plies() {
                self.stop_autoplay();
                self.step_ply(self.current_ply + 1, true);
            } else if press_home {
                self.stop_autoplay();
                self.step_ply(0, false);
            } else if press_end {
                self.stop_autoplay();
                self.step_ply(self.total_plies(), false);
            } else if press_f {
                self.orientation = !self.orientation;
            }
        }
    }

    fn autoplay_speed_label(&self) -> &'static str {
        match self.autoplay_speed_idx {
            0 => "0.5x",
            2 => "2x",
            _ => "1x",
        }
    }

    fn autoplay_interval_ms(&self) -> u64 {
        match self.autoplay_speed_idx {
            0 => 1500,
            2 => 400,
            _ => 800,
        }
    }

    fn stop_autoplay(&mut self) {
        self.autoplay = false;
        self.autoplay_next_at = None;
    }

    fn toggle_autoplay(&mut self, ctx: &egui::Context) {
        if self.autoplay {
            self.stop_autoplay();
            return;
        }
        let total = self.total_plies();
        if total == 0 {
            return;
        }
        self.variation = None;
        if self.current_ply >= total {
            self.step_ply(0, false);
        }
        self.autoplay = true;
        let first_wait = Duration::from_millis(self.autoplay_interval_ms().min(650));
        self.autoplay_next_at = Some(Instant::now() + first_wait);
        ctx.request_repaint_after(first_wait);
    }

    fn tick_autoplay(&mut self, ctx: &egui::Context) {
        if !self.autoplay {
            return;
        }
        if self.active_view != AppView::Analyze || self.variation.is_some() {
            self.stop_autoplay();
            return;
        }
        let total = self.total_plies();
        if self.current_ply >= total {
            self.stop_autoplay();
            return;
        }
        let now = Instant::now();
        let due = self.autoplay_next_at.unwrap_or(now);
        if now >= due {
            self.step_ply(self.current_ply + 1, true);
            if self.current_ply >= total {
                self.stop_autoplay();
            } else {
                let interval = Duration::from_millis(self.autoplay_interval_ms());
                self.autoplay_next_at = Some(now + interval);
                ctx.request_repaint_after(interval);
            }
        } else {
            ctx.request_repaint_after(due.saturating_duration_since(now));
        }
    }

    fn tick_deep_auto_follow(&mut self, ctx: &egui::Context) {
        let should_follow = self.active_view == AppView::Analyze
            && self.review_panel.active_tab == AnalysisTab::Deep
            && self.deep_auto_follow
            && self.engine_status.available;
        if !should_follow {
            self.deep_debounce_due = None;
            return;
        }
        let fen = self.active_fen();
        if fen != self.deep_last_fen {
            self.deep_last_fen = fen;
            self.deep_debounce_due = Some(Instant::now() + Duration::from_millis(60));
        }
        if let Some(due) = self.deep_debounce_due {
            if Instant::now() >= due {
                self.deep_debounce_due = None;
                let target = self.deep_last_fen.clone();
                self.start_deep_dive(ctx, &target);
            } else {
                ctx.request_repaint_after(Duration::from_millis(20));
            }
        }
    }

    fn render_topbar(&mut self, ui: &mut egui::Ui, ctx: &egui::Context) {
        let p = palette(ctx);
        egui::Panel::top("topbar")
            .exact_size(52.0)
            .frame(
                egui::Frame::new()
                    .fill(p.bg_surface)
                    .stroke(egui::Stroke::new(1.0, p.border_subtle))
                    .inner_margin(egui::Margin::symmetric(16, 8)),
            )
            .show(ui, |ui| {
                ui.horizontal_centered(|ui| {
                    let logo = if p.is_light {
                        &self.logo_light
                    } else {
                        &self.logo_dark
                    };
                    let brand_resp = ui
                        .horizontal(|ui| {
                            ui.add(egui::Image::new((logo.id(), egui::vec2(28.0, 28.0))));
                            ui.add_space(6.0);
                            ui.label(display_text("TOTO", 15.5).color(p.accent).strong());
                            ui.spacing_mut().item_spacing.x = 0.0;
                            ui.label(display_text("FISH", 15.5).color(p.text_primary).strong());
                        })
                        .response
                        .interact(egui::Sense::click());
                    if brand_resp.hovered() {
                        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
                    }
                    if brand_resp.clicked() {
                        self.active_view = AppView::Home;
                        self.home_state.refresh(&self.store);
                    }

                    ui.spacing_mut().item_spacing.x = 6.0;
                    ui.add_space(16.0);

                    for (view, label) in [
                        (AppView::Home, "Home"),
                        (AppView::Analyze, "Analyze"),
                        (AppView::Academy, "Academy"),
                        (AppView::Repertoire, "Repertoire"),
                        (AppView::Diagnostics, "Insights"),
                        (AppView::Drills, "Drills"),
                    ] {
                        let active = self.active_view == view;
                        let nav_label = if view == AppView::Diagnostics && self.pro_details {
                            "Diagnostics"
                        } else {
                            label
                        };
                        let btn = egui::Button::new(
                            egui::RichText::new(nav_label)
                                .color(if active { p.text_primary } else { p.text_secondary })
                                .strong()
                                .size(12.5),
                        )
                        .fill(if active {
                            p.accent_soft
                        } else {
                            egui::Color32::TRANSPARENT
                        })
                        .stroke(if active {
                            egui::Stroke::new(1.0, p.accent)
                        } else {
                            egui::Stroke::NONE
                        })
                        .corner_radius(egui::CornerRadius::same(8));

                        let resp = ui.add(btn);
                        if resp.hovered() {
                            ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
                        }
                        if resp.clicked() {
                            self.active_view = view;
                            if view == AppView::Home {
                                self.home_state.refresh(&self.store);
                            }
                            if view == AppView::Academy {
                                self.academy_state.refresh_all(&self.store);
                            }
                            if view == AppView::Diagnostics && self.diagnostics_state.dirty {
                                self.refresh_diagnostics();
                            }
                            if view == AppView::Repertoire {
                                self.repertoire_state.refresh(&self.store, None);
                            }
                            if view == AppView::Drills {
                                self.drills_state.load_all(&self.store);
                            }
                        }
                    }

                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if ui.button("Settings").clicked() {
                            self.settings_modal.sync_from(&self.settings);
                            self.settings_modal.open = true;
                        }

                        // Dark / Light theme switch using both logos
                        let theme_lbl = if self.ui_theme == UiTheme::Dark {
                            "Light"
                        } else {
                            "Dark"
                        };
                        if ui
                            .button(theme_lbl)
                            .on_hover_text("Switch between Obsidian Dark and Daylight Ivory themes")
                            .clicked()
                        {
                            self.ui_theme = match self.ui_theme {
                                UiTheme::Dark => UiTheme::Light,
                                UiTheme::Light => UiTheme::Dark,
                            };
                            apply_theme(ctx, self.ui_theme);
                        }

                        // Pro Details toggle (Plain-English by default)
                        let pro_btn = egui::Button::new(
                            egui::RichText::new(if self.pro_details {
                                "Pro: On"
                            } else {
                                "Pro: Off"
                            })
                            .color(if self.pro_details {
                                p.accent
                            } else {
                                p.text_secondary
                            })
                            .size(11.5)
                            .strong(),
                        )
                        .fill(if self.pro_details {
                            p.accent_soft
                        } else {
                            p.bg_elevated
                        })
                        .stroke(egui::Stroke::new(
                            1.0,
                            if self.pro_details {
                                p.accent
                            } else {
                                p.border_subtle
                            },
                        ))
                        .corner_radius(egui::CornerRadius::same(8));
                        if ui
                            .add(pro_btn)
                            .on_hover_text(
                                "Plain-English mode by default. Turn on Pro Details to show ACPL, MultiPV, depth, and raw engine telemetry.",
                            )
                            .clicked()
                        {
                            self.pro_details = !self.pro_details;
                        }

                        let mute_lbl = if self.audio.is_muted() {
                            "Sound: Off"
                        } else {
                            "Sound: On"
                        };
                        if ui.button(mute_lbl).clicked() {
                            let next = !self.audio.is_muted();
                            self.audio.set_muted(next);
                            self.settings.sound_muted = next;
                            let _ = self.store.update_settings(&self.settings.to_settings_map());
                        }
                        if ui.button("Import").clicked() {
                            self.import_modal.status = None;
                            self.import_modal.error = None;
                            self.import_modal.open = true;
                        }
                        let (sf_lbl, sf_col) = if self.engine_status.available {
                            (
                                if self.pro_details {
                                    self.engine_status
                                        .name
                                        .as_deref()
                                        .unwrap_or("Stockfish ready")
                                } else {
                                    "Coach ready"
                                },
                                p.green,
                            )
                        } else {
                            ("Engine missing", p.accent)
                        };
                        let pill = egui::RichText::new(format!("* {}", sf_lbl))
                            .color(sf_col)
                            .size(11.5);
                        if ui.add(egui::Button::new(pill).frame(false)).clicked() {
                            self.settings_modal.sync_from(&self.settings);
                            self.settings_modal.open = true;
                        }
                    });
                });
            });
    }

    fn render_analyze_view(&mut self, ui: &mut egui::Ui, ctx: &egui::Context) {
        let p = palette(ctx);
        let sub_bg = if p.is_light {
            p.bg_base
        } else {
            egui::Color32::from_rgb(0x06, 0x07, 0x0A)
        };
        egui::Panel::top("analyze_subheader")
            .exact_size(36.0)
            .frame(
                egui::Frame::new()
                    .fill(sub_bg)
                    .stroke(egui::Stroke::new(1.0, p.border_subtle))
                    .inner_margin(egui::Margin::symmetric(16, 6)),
            )
            .show(ui, |ui| {
                ui.horizontal_centered(|ui| {
                    let games_lbl = if self.sidebar_collapsed {
                        "Show Games"
                    } else {
                        "Hide Games"
                    };
                    if ui.small_button(games_lbl).clicked() {
                        self.sidebar_collapsed = !self.sidebar_collapsed;
                    }
                    ui.add_space(10.0);
                    ui.label(egui::RichText::new("Game Review").color(p.text_muted).size(12.0));
                    ui.label(egui::RichText::new("/").color(p.text_muted).size(12.0));
                    ui.label(
                        egui::RichText::new("Match Analysis")
                            .color(p.text_primary)
                            .strong()
                            .size(12.0),
                    );
                });
            });

        if !self.sidebar_collapsed {
            egui::Panel::left("library_sidebar")
                .resizable(true)
                .default_size(255.0)
                .min_size(190.0)
                .max_size(360.0)
                .frame(
                    egui::Frame::new()
                        .fill(p.bg_surface)
                        .stroke(egui::Stroke::new(1.0, p.border_subtle))
                        .inner_margin(egui::Margin::same(10)),
                )
                .show(ui, |ui| {
                    ui.horizontal(|ui| {
                        ui.label(egui::RichText::new("GAMES").color(p.text_muted).size(10.5).strong());
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            if ui.small_button("<").on_hover_text("Collapse sidebar").clicked() {
                                self.sidebar_collapsed = true;
                            }
                        });
                    });

                    let prev_q = self.search_query.clone();
                    ui.add(
                        egui::TextEdit::singleline(&mut self.search_query)
                            .hint_text("Search player or opening...")
                            .desired_width(f32::INFINITY),
                    );
                    if prev_q != self.search_query {
                        self.refresh_games();
                    }

                    ui.horizontal_wrapped(|ui| {
                        for (src, lbl) in [
                            ("all", "All"),
                            ("chesscom", "Chess.com"),
                            ("lichess", "Lichess"),
                            ("pgn", "PGN"),
                        ] {
                            if ui.selectable_label(self.source_filter == src, lbl).clicked() {
                                self.source_filter = src.to_string();
                                self.refresh_games();
                            }
                        }
                    });
                    ui.separator();

                    let mut open_id: Option<i64> = None;
                    let mut delete_id: Option<i64> = None;
                    egui::ScrollArea::vertical().id_salt("games_list").show(ui, |ui| {
                        if self.games.is_empty() {
                            ui.label(
                                egui::RichText::new("No games yet. Click Import to sync or load a PGN.")
                                    .color(TEXT_MUTED)
                                    .size(11.5),
                            );
                        }
                        let selected_id = self.selected_game.as_ref().map(|g| g.id);
                        for g in &self.games {
                            let active = selected_id == Some(g.id);
                            egui::Frame::new()
                                .fill(if active {
                                    BG_ELEVATED
                                } else {
                                    egui::Color32::TRANSPARENT
                                })
                                .stroke(egui::Stroke::new(
                                    1.0,
                                    if active { ACCENT_RED } else { BORDER_SUBTLE },
                                ))
                                .corner_radius(egui::CornerRadius::same(6))
                                .inner_margin(egui::Margin::symmetric(8, 6))
                                .show(ui, |ui| {
                                    ui.horizontal(|ui| {
                                        let title = format!("{} vs {}", g.white_player, g.black_player);
                                        if ui
                                            .add(
                                                egui::Button::new(
                                                    egui::RichText::new(title)
                                                        .color(TEXT_PRIMARY)
                                                        .strong()
                                                        .size(11.5),
                                                )
                                                .frame(false),
                                            )
                                            .clicked()
                                        {
                                            open_id = Some(g.id);
                                        }
                                        ui.with_layout(
                                            egui::Layout::right_to_left(egui::Align::Center),
                                            |ui| {
                                                if ui.small_button("x").clicked() {
                                                    delete_id = Some(g.id);
                                                }
                                            },
                                        );
                                    });
                                    let acc_txt = match (g.white_accuracy, g.black_accuracy) {
                                        (Some(w), Some(b)) => format!("W {:.0}% / B {:.0}%", w, b),
                                        _ => "unreviewed".to_string(),
                                    };
                                    ui.label(
                                        egui::RichText::new(format!("{}  |  {}  |  {}", g.result, g.source, acc_txt))
                                            .monospace()
                                            .color(TEXT_MUTED)
                                            .size(10.5),
                                    );
                                });
                            ui.add_space(4.0);
                        }
                    });

                    if let Some(id) = delete_id {
                        let _ = self.store.delete_game(id);
                        if self.selected_game.as_ref().map(|g| g.id) == Some(id) {
                            self.selected_game = None;
                            self.active_review = None;
                            self.base_moves.clear();
                        }
                        self.refresh_games();
                        self.refresh_diagnostics();
                    } else if let Some(id) = open_id {
                        self.open_game(id, 0);
                    }
                });
        } else {
            egui::Panel::left("library_collapsed")
                .exact_size(32.0)
                .frame(
                    egui::Frame::new()
                        .fill(BG_SURFACE)
                        .stroke(egui::Stroke::new(1.0, BORDER_SUBTLE))
                        .inner_margin(egui::Margin::same(4)),
                )
                .show(ui, |ui| {
                    if ui.small_button(">").on_hover_text("Show games").clicked() {
                        self.sidebar_collapsed = false;
                    }
                });
        }

        let active_fen = self.active_fen();
        let active_last = self.active_last_move();
        let (eval_cp, eval_mate) = self.active_eval();
        let is_exploring = self.variation.is_some();

        let mut arrows = Vec::new();
        if let Some(ref hover_uci) = self.review_panel.hovered_arrow_uci {
            if let Some(a) = BoardArrow::from_uci(hover_uci, blue_arrow_color()) {
                arrows.push(a);
            }
        } else if !is_exploring && self.current_ply > 0 {
            if let Some(mv) = self.active_review.as_ref().and_then(|r| r.moves.get(self.current_ply - 1)) {
                if let Some(ref best) = mv.best_uci {
                    if best != &mv.uci {
                        if let Some(a) = BoardArrow::from_uci(best, green_arrow_color()) {
                            arrows.push(a);
                        }
                    }
                }
            }
        }

        let grade_badge = if !is_exploring && self.current_ply > 0 {
            self.active_review
                .as_ref()
                .and_then(|r| r.moves.get(self.current_ply - 1))
                .and_then(|m| split_uci(&m.uci).map(|(_, to)| (to, m.classification.clone())))
        } else {
            None
        };

        let (w_clk, b_clk) = self.current_clocks();
        let white_name = self
            .selected_game
            .as_ref()
            .map(|g| g.white_player.clone())
            .unwrap_or_else(|| "White".to_string());
        let black_name = self
            .selected_game
            .as_ref()
            .map(|g| g.black_player.clone())
            .unwrap_or_else(|| "Black".to_string());

        let avail_after_left = ui.available_size();
        let target_board_w = (avail_after_left.y - 124.0).clamp(360.0, 1200.0) + 64.0;
        let right_default = (avail_after_left.x - target_board_w).clamp(380.0, 860.0);

        egui::Panel::right("analysis_panel_v2")
            .resizable(true)
            .default_size(right_default)
            .min_size(340.0)
            .max_size(960.0)
            .frame(
                egui::Frame::new()
                    .fill(p.bg_surface)
                    .stroke(egui::Stroke::new(1.0, p.border_subtle))
                    .inner_margin(egui::Margin::same(14)),
            )
            .show(ui, |ui| {
                let props = ReviewPanelProps {
                    game: self.selected_game.as_ref(),
                    base_moves: &self.base_moves,
                    review: self.active_review.as_ref(),
                    current_ply: self.current_ply,
                    active_fen: &active_fen,
                    engine_available: self.engine_status.available,
                    review_mode: self.review_mode,
                    review_depth: self.review_depth,
                    is_reviewing: self.is_reviewing,
                    review_progress: self.review_progress.as_ref(),
                    review_error: self.review_error.as_deref(),
                    is_deep_reviewing: self.is_deep_reviewing,
                    deep_review_progress: self.deep_review_progress.as_ref(),
                    deep_target_depth: self.deep_target_depth,
                    deep_multipv: self.deep_multipv,
                    deep_running: self.deep_running,
                    deep_auto_follow: self.deep_auto_follow,
                    deep_snapshot: self.deep_snapshot.as_ref(),
                    deep_error: self.deep_error.as_deref(),
                    llm_enabled: self.settings.llm_enabled,
                    narrating_ply: self.narrating_ply,
                    pro_details: self.pro_details,
                };
                let act = render_review_panel(ui, ctx, &self.store, &mut self.review_panel, &props);
                if let Some(m) = act.set_review_mode {
                    self.review_mode = m;
                    self.settings.review_mode = m;
                    let _ = self.store.update_settings(&self.settings.to_settings_map());
                }
                if let Some(d) = act.set_review_depth {
                    self.review_depth = d;
                    self.settings.review_depth = d;
                }
                if act.run_review {
                    self.start_review(ctx);
                }
                if act.cancel_review {
                    if let Some(flag) = self.review_cancel.take() {
                        flag.store(true, Ordering::Relaxed);
                    }
                }
                if act.run_deep_review {
                    self.start_deep_review(ctx);
                }
                if let Some(p) = act.select_ply {
                    self.stop_autoplay();
                    self.step_ply(p, true);
                }
                if let Some((base_fen, pv)) = act.explore_line {
                    self.stop_autoplay();
                    self.explore_pv_line(&base_fen, &pv);
                }
                if let Some((gid, ply)) = act.open_game_move {
                    self.stop_autoplay();
                    self.open_game(gid, ply);
                }
                if let Some(uci) = act.play_explorer_uci {
                    self.stop_autoplay();
                    self.play_variation_uci(&uci);
                }
                if let Some(d) = act.set_deep_depth {
                    self.deep_target_depth = d;
                    self.deep_last_fen.clear();
                }
                if let Some(m) = act.set_deep_multipv {
                    self.deep_multipv = m;
                    self.deep_last_fen.clear();
                }
                if let Some(v) = act.set_deep_auto_follow {
                    self.deep_auto_follow = v;
                    if !v {
                        self.stop_deep_dive();
                    }
                }
                if let Some(start) = act.toggle_deep_dive {
                    if start {
                        self.start_deep_dive(ctx, &active_fen);
                    } else {
                        self.stop_deep_dive();
                    }
                }
                if let Some(ply) = act.narrate_ply {
                    self.start_narration(ctx, ply);
                }
                if let Some((fen, label, color)) = act.spar_here {
                    self.stop_autoplay();
                    self.drills_state.apply_sparring_seed(SparringSeed { fen, label, color });
                    self.active_view = AppView::Drills;
                }
            });

        egui::CentralPanel::default()
            .frame(egui::Frame::new().fill(BG_BASE).inner_margin(egui::Margin::same(10)))
            .show(ui, |ui| {
                let badge_ref = grade_badge.as_ref().map(|(sq, cls)| (*sq, cls.as_str()));
                let can_next = self.current_ply < self.total_plies();
                let props = BoardProps {
                    id_salt: "analyze_board",
                    fen: &active_fen,
                    orientation: self.orientation,
                    theme: self.settings.board_theme,
                    last_move: active_last,
                    highlights: &[],
                    arrows: &arrows,
                    eval_cp,
                    eval_mate,
                    show_eval_bar: true,
                    grade_badge: badge_ref,
                    white_player: PlayerStrip {
                        name: &white_name,
                        elo: self.selected_game.as_ref().and_then(|g| g.white_elo),
                        clock: w_clk,
                        accuracy: self.active_review.as_ref().map(|r| r.white_accuracy),
                        color: Color::White,
                    },
                    black_player: PlayerStrip {
                        name: &black_name,
                        elo: self.selected_game.as_ref().and_then(|g| g.black_elo),
                        clock: b_clk,
                        accuracy: self.active_review.as_ref().map(|r| r.black_accuracy),
                        color: Color::Black,
                    },
                    can_move: true,
                    is_exploring,
                    can_prev: self.current_ply > 0,
                    can_next,
                    show_autoplay: true,
                    is_playing: self.autoplay,
                    autoplay_speed_label: Some(self.autoplay_speed_label()),
                    max_board_size: 1200.0,
                };
                let b_act = render_board_stage(ui, &self.pieces, &props, &mut self.analyze_board);
                if b_act.toggle_play {
                    self.toggle_autoplay(ctx);
                }
                if b_act.cycle_speed {
                    self.autoplay_speed_idx = (self.autoplay_speed_idx + 1) % 3;
                }
                if b_act.first {
                    self.stop_autoplay();
                    self.step_ply(0, false);
                } else if b_act.prev && self.current_ply > 0 {
                    self.stop_autoplay();
                    self.step_ply(self.current_ply - 1, true);
                } else if b_act.next {
                    self.stop_autoplay();
                    self.step_ply(self.current_ply + 1, true);
                } else if b_act.last {
                    self.stop_autoplay();
                    self.step_ply(self.total_plies(), false);
                }
                if b_act.flip {
                    self.orientation = !self.orientation;
                }
                if b_act.exit_variation {
                    self.variation = None;
                }
                if let Some(pm) = b_act.user_move {
                    self.stop_autoplay();
                    if let Ok(board) = parse_fen(&active_fen) {
                        if let Some(mv) = find_legal_move(&board, pm.from, pm.to, pm.promotion) {
                            let uci = mv.to_uci(CastlingMode::Standard).to_string();
                            self.play_variation_uci(&uci);
                        }
                    }
                }
            });
    }

    fn current_clocks(&self) -> (Option<f64>, Option<f64>) {
        if self.current_ply == 0 {
            return (None, None);
        }
        let mut w = None;
        let mut b = None;
        if let Some(ref r) = self.active_review {
            for m in r.moves.iter().take(self.current_ply) {
                if m.clock_seconds.is_some() {
                    if m.color == "white" {
                        w = m.clock_seconds;
                    } else {
                        b = m.clock_seconds;
                    }
                }
            }
        } else {
            for m in self.base_moves.iter().take(self.current_ply) {
                if m.clock_seconds.is_some() {
                    if m.color == "white" {
                        w = m.clock_seconds;
                    } else {
                        b = m.clock_seconds;
                    }
                }
            }
        }
        (w, b)
    }

    fn start_narration(&mut self, ctx: &egui::Context, ply: usize) {
        let Some(ref r) = self.active_review else { return };
        let Some(mv) = r.moves.iter().find(|m| m.ply == ply).cloned() else { return };
        self.narrating_ply = Some(ply);
        let settings = self.settings.clone();
        let op = r.opening_name.clone();
        let gid = r.game_id;
        let tx = self.tx.clone();
        let ctx_c = ctx.clone();
        std::thread::spawn(move || {
            let res = narrate_move(&settings, &mv, op.as_deref(), true).map_err(|e| e.to_string());
            let _ = tx.send(AppEvent::NarrationFinished {
                game_id: gid,
                ply,
                result: res,
            });
            ctx_c.request_repaint();
        });
    }

    fn handle_import_action(&mut self, ctx: &egui::Context, action: ImportAction) {
        match action {
            ImportAction::None => {}
            ImportAction::OpenFenDeep { fen } => {
                self.selected_game = None;
                self.active_review = None;
                self.base_moves.clear();
                self.current_ply = 0;
                self.variation = None;
                self.standalone_fen = Some(fen.clone());
                self.review_panel.active_tab = AnalysisTab::Deep;
                self.active_view = AppView::Analyze;
                self.start_deep_dive(ctx, &fen);
            }
            ImportAction::OpenFenSpar { fen } => {
                let col = parse_fen(&fen)
                    .map(|p| p.turn())
                    .unwrap_or(Color::White);
                self.drills_state.apply_sparring_seed(SparringSeed {
                    fen,
                    label: "Launched FEN".to_string(),
                    color: col,
                });
                self.active_view = AppView::Drills;
            }
            ImportAction::SyncChessCom { username, limit } => {
                let trimmed = username.trim().to_string();
                if !trimmed.is_empty()
                    && !trimmed.eq_ignore_ascii_case(&self.settings.default_chesscom_user)
                {
                    self.settings.default_chesscom_user = trimmed;
                    let _ = self.store.update_settings(&self.settings.to_settings_map());
                }
                self.import_modal.busy = true;
                self.import_modal.error = None;
                let store = Arc::clone(&self.store);
                let tx = self.tx.clone();
                let ctx_c = ctx.clone();
                std::thread::spawn(move || {
                    match fetch_chesscom_games(&username, limit) {
                        Ok(games) => {
                            let (imp, skip, first) = persist_imported(&store, games);
                            let _ = tx.send(AppEvent::ImportFinished {
                                imported: imp,
                                skipped: skip,
                                first_game_id: first,
                                error: None,
                            });
                        }
                        Err(e) => {
                            let _ = tx.send(AppEvent::ImportFinished {
                                imported: 0,
                                skipped: 0,
                                first_game_id: None,
                                error: Some(e.to_string()),
                            });
                        }
                    }
                    ctx_c.request_repaint();
                });
            }
            ImportAction::SyncLichess { username, limit } => {
                let trimmed = username.trim().to_string();
                if !trimmed.is_empty()
                    && !trimmed.eq_ignore_ascii_case(&self.settings.default_lichess_user)
                {
                    self.settings.default_lichess_user = trimmed;
                    let _ = self.store.update_settings(&self.settings.to_settings_map());
                }
                self.import_modal.busy = true;
                self.import_modal.error = None;
                let store = Arc::clone(&self.store);
                let tx = self.tx.clone();
                let ctx_c = ctx.clone();
                std::thread::spawn(move || {
                    match fetch_lichess_games(&username, limit) {
                        Ok(games) => {
                            let (imp, skip, first) = persist_imported(&store, games);
                            let _ = tx.send(AppEvent::ImportFinished {
                                imported: imp,
                                skipped: skip,
                                first_game_id: first,
                                error: None,
                            });
                        }
                        Err(e) => {
                            let _ = tx.send(AppEvent::ImportFinished {
                                imported: 0,
                                skipped: 0,
                                first_game_id: None,
                                error: Some(e.to_string()),
                            });
                        }
                    }
                    ctx_c.request_repaint();
                });
            }
            ImportAction::ImportPgn { pgn_text } => {
                self.import_modal.busy = true;
                self.import_modal.error = None;
                let store = Arc::clone(&self.store);
                let tx = self.tx.clone();
                let ctx_c = ctx.clone();
                std::thread::spawn(move || {
                    let games = parse_pgn_games(&pgn_text, "pgn");
                    if games.is_empty() {
                        let _ = tx.send(AppEvent::ImportFinished {
                            imported: 0,
                            skipped: 0,
                            first_game_id: None,
                            error: Some("No playable games found in PGN text.".to_string()),
                        });
                    } else {
                        let (imp, skip, first) = persist_imported(&store, games);
                        let _ = tx.send(AppEvent::ImportFinished {
                            imported: imp,
                            skipped: skip,
                            first_game_id: first,
                            error: None,
                        });
                    }
                    ctx_c.request_repaint();
                });
            }
        }
    }

    fn handle_settings_action(&mut self, ctx: &egui::Context, action: SettingsAction) {
        match action {
            SettingsAction::None => {}
            SettingsAction::Save(new_settings) => {
                let _ = self.store.update_settings(&new_settings.to_settings_map());
                self.audio.set_muted(new_settings.sound_muted);
                self.review_mode = new_settings.review_mode;
                self.review_depth = new_settings.review_depth;
                self.deep_target_depth = new_settings.deep_depth;
                self.deep_multipv = new_settings.deep_multipv;
                self.settings = new_settings.clone();
                self.engine.reconfigure(new_settings);
                self.refresh_diagnostics();
                self.refresh_engine_status_async(ctx);
                self.settings_modal.status = Some("Settings saved.".to_string());
                self.settings_modal.error = None;
            }
            SettingsAction::InstallStockfish => {
                self.settings_modal.installing = true;
                self.settings_modal.error = None;
                self.settings_modal.status = None;
                let bin_dir = self.paths.bin_dir.clone();
                let tx = self.tx.clone();
                let ctx_c = ctx.clone();
                std::thread::spawn(move || {
                    let res = install_stockfish(&bin_dir, |msg| {
                        let _ = tx.send(AppEvent::InstallProgress(msg.to_string()));
                        ctx_c.request_repaint();
                    });
                    match res {
                        Ok(info) => {
                            let _ = tx.send(AppEvent::InstallFinished(Ok(EngineStatus {
                                available: true,
                                path: Some(info.path),
                                name: Some(info.name),
                                author: Some(info.author),
                                error: None,
                            })));
                        }
                        Err(e) => {
                            let _ = tx.send(AppEvent::InstallFinished(Err(e.to_string())));
                        }
                    }
                    ctx_c.request_repaint();
                });
            }
            SettingsAction::TestLlm(draft) => {
                self.settings_modal.testing_llm = true;
                self.settings_modal.error = None;
                self.settings_modal.status = None;
                let tx = self.tx.clone();
                let ctx_c = ctx.clone();
                std::thread::spawn(move || {
                    let res = test_llm_connection(&draft).map_err(|e| e.to_string());
                    let _ = tx.send(AppEvent::LlmTestFinished(res));
                    ctx_c.request_repaint();
                });
            }
        }
    }
}

fn persist_imported(
    store: &Store,
    games: Vec<crate::models::ParsedGame>,
) -> (usize, usize, Option<i64>) {
    let mut imported = 0usize;
    let mut skipped = 0usize;
    let mut first_id = None;
    for g in games {
        if let Ok((rec, created)) = store.upsert_game(&g) {
            if first_id.is_none() {
                first_id = Some(rec.id);
            }
            if created {
                imported += 1;
            } else {
                skipped += 1;
            }
        }
    }
    (imported, skipped, first_id)
}

impl eframe::App for TotoFishApp {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        self.drain_events(&ctx);
        self.handle_shortcuts(&ctx);
        self.tick_deep_auto_follow(&ctx);
        self.tick_autoplay(&ctx);

        self.render_topbar(ui, &ctx);

        let p = palette(&ctx);
        egui::CentralPanel::default()
            .frame(egui::Frame::new().fill(p.bg_base).inner_margin(egui::Margin::same(0)))
            .show(ui, |ui| match self.active_view {
                AppView::Home => {
                    let logo_hero = if p.is_light {
                        &self.logo_hero_light
                    } else {
                        &self.logo_hero_dark
                    };
                    let props = HomeViewProps {
                        games: &self.games,
                        pieces: &self.pieces,
                        engine_available: self.engine_status.available,
                        engine_name: self.engine_status.name.as_deref(),
                        pro_details: self.pro_details,
                        logo_hero,
                    };
                    let act = render_home_view(ui, &ctx, &self.home_state, &props);
                    if let Some(gid) = act.open_game_id {
                        self.open_game(gid, 0);
                    }
                    if act.open_import {
                        self.import_modal.status = None;
                        self.import_modal.error = None;
                        self.import_modal.open = true;
                    }
                    if act.open_drills {
                        self.drills_state.sub_tab = DrillsSubTab::Srs;
                        self.drills_state.due_only = true;
                        self.drills_state.load_all(&self.store);
                        self.active_view = AppView::Drills;
                    }
                    if act.open_repertoire_library {
                        self.repertoire_state.mode = crate::ui::repertoire_view::RepMode::Library;
                        self.repertoire_state.refresh(&self.store, None);
                        self.active_view = AppView::Repertoire;
                    }
                    if act.open_academy {
                        self.academy_state.refresh_all(&self.store);
                        self.active_view = AppView::Academy;
                    }
                    if act.open_settings {
                        self.settings_modal.sync_from(&self.settings);
                        self.settings_modal.open = true;
                    }
                }
                AppView::Analyze => self.render_analyze_view(ui, &ctx),
                AppView::Academy => {
                    let act = render_academy_view(
                        ui,
                        &ctx,
                        &self.store,
                        &self.pieces,
                        &self.audio,
                        self.settings.board_theme,
                        self.engine_status.available,
                        &mut self.academy_state,
                    );
                    if let Some((game_id, ply, played_uci, played_san, fen_before, fen_after)) =
                        act.evaluate_guess_candidate
                    {
                        let engine = self.engine.clone();
                        let tx = self.tx.clone();
                        let ctx_c = ctx.clone();
                        std::thread::spawn(move || {
                            let before = engine.analyze_position(&fen_before, 14, 1, None).ok();
                            let after = engine.analyze_position(&fen_after, 14, 1, None).ok();
                            let b_top = before.as_ref().and_then(|v| v.first());
                            let a_top = after.as_ref().and_then(|v| v.first());
                            let best_uci = b_top.and_then(|l| l.pv.first().map(String::as_str));
                            if let Some(game) = curated_master_games().iter().find(|g| g.id == game_id) {
                                if let Some(cp) = game.checkpoints.iter().find(|c| c.ply == ply) {
                                    let sc = score_candidate_move(
                                        cp,
                                        &played_uci,
                                        &played_san,
                                        b_top.and_then(|l| l.cp),
                                        b_top.and_then(|l| l.mate),
                                        a_top.and_then(|l| l.cp),
                                        a_top.and_then(|l| l.mate),
                                        best_uci,
                                    );
                                    let _ = tx.send(AppEvent::AcademyGuessScored {
                                        game_id,
                                        score: sc,
                                    });
                                    ctx_c.request_repaint();
                                }
                            }
                        });
                    }
                    if let Some((drill_id, fen, elo, full)) = act.request_endgame_engine_move {
                        let engine = self.engine.clone();
                        let tx = self.tx.clone();
                        let ctx_c = ctx.clone();
                        std::thread::spawn(move || {
                            let res = engine
                                .play_sparring_move(&fen, elo, full, 350, None)
                                .map_err(|e| e.to_string());
                            let _ = tx.send(AppEvent::AcademyEndgameReply {
                                drill_id,
                                result: res,
                            });
                            ctx_c.request_repaint();
                        });
                    }
                    if let Some((context_key, fen)) = act.request_academy_hint {
                        let engine = self.engine.clone();
                        let tx = self.tx.clone();
                        let ctx_c = ctx.clone();
                        std::thread::spawn(move || {
                            let res = engine
                                .analyze_position(&fen, 14, 1, None)
                                .map_err(|e| e.to_string())
                                .and_then(|lines| {
                                    let uci = lines
                                        .first()
                                        .and_then(|l| l.pv.first())
                                        .cloned()
                                        .ok_or_else(|| "No hint move returned".to_string())?;
                                    let san = uci_to_san(&fen, &uci).unwrap_or_else(|| uci.clone());
                                    Ok((uci, san))
                                });
                            let _ = tx.send(AppEvent::AcademyHintReady {
                                context_key,
                                result: res,
                            });
                            ctx_c.request_repaint();
                        });
                    }
                    if let Some(fen) = act.open_deep_dive_fen {
                        self.standalone_fen = Some(fen.clone());
                        self.selected_game = None;
                        self.active_review = None;
                        self.base_moves.clear();
                        self.variation = None;
                        self.review_panel.active_tab = AnalysisTab::Deep;
                        self.active_view = AppView::Analyze;
                        self.start_deep_dive(&ctx, &fen);
                    }
                }
                AppView::Repertoire => {
                    render_repertoire_view(
                        ui,
                        &ctx,
                        &self.store,
                        &self.pieces,
                        &self.audio,
                        self.settings.board_theme,
                        &mut self.repertoire_state,
                    );
                }
                AppView::Diagnostics => {
                    egui::Frame::new().inner_margin(egui::Margin::same(12)).show(ui, |ui| {
                        let act = render_diagnostics_view(
                            ui,
                            &mut self.diagnostics_state,
                            &self.batch_status,
                            self.engine_status.available,
                        );
                        if act.refresh {
                            self.refresh_diagnostics();
                        }
                        if let Some((mode, limit)) = act.start_batch {
                            self.start_batch_review(&ctx, mode, limit);
                        }
                        if act.stop_batch {
                            if let Some(flag) = self.batch_cancel.take() {
                                flag.store(true, Ordering::Relaxed);
                            }
                        }
                        if let Some((gid, ply)) = act.inspect_move {
                            self.open_game(gid, ply);
                        }
                        if let Some((fen, label, color)) = act.spar_blown_win {
                            self.drills_state.apply_sparring_seed(SparringSeed { fen, label, color });
                            self.active_view = AppView::Drills;
                        }
                        if act.go_drills {
                            self.drills_state.sub_tab = DrillsSubTab::Srs;
                            self.drills_state.due_only = true;
                            self.drills_state.reload_drills(&self.store);
                            self.active_view = AppView::Drills;
                        }
                        if act.go_repertoire {
                            self.active_view = AppView::Repertoire;
                            self.repertoire_state.refresh(&self.store, None);
                        }
                    });
                }
                AppView::Drills => {
                    let blown = self
                        .diagnostics_state
                        .data
                        .as_ref()
                        .map(|d| d.blown_wins.clone())
                        .unwrap_or_default();
                    let act = render_drills_view(
                        ui,
                        &self.store,
                        &self.pieces,
                        &self.audio,
                        &self.settings,
                        self.engine_status.available,
                        &blown,
                        &mut self.drills_state,
                    );
                    if let Some((gid, ply)) = act.inspect_move {
                        self.open_game(gid, ply);
                    }
                    if let Some(fen) = act.open_deep_fen {
                        self.standalone_fen = Some(fen.clone());
                        self.selected_game = None;
                        self.active_review = None;
                        self.base_moves.clear();
                        self.variation = None;
                        self.review_panel.active_tab = AnalysisTab::Deep;
                        self.active_view = AppView::Analyze;
                        self.start_deep_dive(&ctx, &fen);
                    }
                    if let Some((fen, elo, full, use_custom)) = act.request_sparring_move {
                        let engine = self.engine.clone();
                        let custom_cmd = if use_custom {
                            self.settings.sparring_engine_cmd.clone()
                        } else {
                            None
                        };
                        let tx = self.tx.clone();
                        let ctx_c = ctx.clone();
                        std::thread::spawn(move || {
                            let res = engine
                                .play_sparring_move(
                                    &fen,
                                    elo,
                                    full,
                                    350,
                                    custom_cmd.as_deref(),
                                )
                                .map_err(|e| e.to_string());
                            let _ = tx.send(AppEvent::SparringReply(res));
                            ctx_c.request_repaint();
                        });
                    }
                }
            });

        let imp_act = render_import_modal(&ctx, &mut self.import_modal);
        self.handle_import_action(&ctx, imp_act);

        let set_act = render_settings_modal(
            &ctx,
            &mut self.settings_modal,
            &self.engine_status,
            &self.paths.data_dir,
        );
        self.handle_settings_action(&ctx, set_act);
    }

    fn save(&mut self, storage: &mut dyn eframe::Storage) {
        let state = PersistedUiState {
            active_view: self.active_view,
            sidebar_collapsed: self.sidebar_collapsed,
            orientation_black: self.orientation == Color::Black,
            deep_auto_follow: self.deep_auto_follow,
            ui_theme: self.ui_theme,
            pro_details: self.pro_details,
        };
        eframe::set_value(storage, eframe::APP_KEY, &state);
    }

    fn on_exit(&mut self, _gl: Option<&eframe::glow::Context>) {
        if let Some(flag) = self.review_cancel.take() {
            flag.store(true, Ordering::Relaxed);
        }
        if let Some(flag) = self.deep_stop.take() {
            flag.store(true, Ordering::Relaxed);
        }
        if let Some(flag) = self.batch_cancel.take() {
            flag.store(true, Ordering::Relaxed);
        }
        self.engine.close();
    }
}
