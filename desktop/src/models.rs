use std::collections::HashMap;

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct EngineInfo {
    pub path: String,
    pub name: String,
    pub author: String,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct EngineStatus {
    pub available: bool,
    pub path: Option<String>,
    pub name: Option<String>,
    pub author: Option<String>,
    pub error: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct EngineLine {
    pub multipv: u32,
    pub cp: Option<i32>,
    pub mate: Option<i32>,
    pub depth: u32,
    pub seldepth: u32,
    pub nodes: u64,
    pub nps: u64,
    pub pv: Vec<String>,
    pub san_pv: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DeepDiveSnapshot {
    pub fen: String,
    pub engine_name: String,
    pub depth: u32,
    pub nodes: u64,
    pub nps: u64,
    pub time_ms: u64,
    pub lines: Vec<EngineLine>,
    #[serde(default)]
    pub cached: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct GameRecord {
    pub id: i64,
    pub source: String,
    pub external_id: Option<String>,
    pub pgn_hash: String,
    pub url: Option<String>,
    pub played_at: Option<String>,
    pub white_player: String,
    pub black_player: String,
    pub white_elo: Option<i32>,
    pub black_elo: Option<i32>,
    pub result: String,
    pub termination: Option<String>,
    pub time_control: Option<String>,
    pub time_class: Option<String>,
    pub rated: bool,
    pub eco: Option<String>,
    pub opening_name: Option<String>,
    pub pgn: String,
    pub ply_count: usize,
    pub created_at: String,
    // joined from latest review in library list
    #[serde(default)]
    pub review_id: Option<i64>,
    #[serde(default)]
    pub review_depth: Option<u32>,
    #[serde(default)]
    pub white_accuracy: Option<f64>,
    #[serde(default)]
    pub black_accuracy: Option<f64>,
    #[serde(default)]
    pub white_acpl: Option<f64>,
    #[serde(default)]
    pub black_acpl: Option<f64>,
    #[serde(default)]
    pub deep_reviewed: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ParsedGame {
    pub source: String,
    pub external_id: Option<String>,
    pub pgn_hash: String,
    pub url: Option<String>,
    pub played_at: Option<String>,
    pub white_player: String,
    pub black_player: String,
    pub white_elo: Option<i32>,
    pub black_elo: Option<i32>,
    pub result: String,
    pub termination: Option<String>,
    pub time_control: Option<String>,
    pub time_class: Option<String>,
    pub rated: bool,
    pub eco: Option<String>,
    pub opening_name: Option<String>,
    pub pgn: String,
    pub ply_count: usize,
    pub moves: Vec<BaseMove>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BaseMove {
    pub ply: usize,
    pub move_number: usize,
    pub color: String,
    pub san: String,
    pub uci: String,
    pub fen_before: String,
    pub fen_after: String,
    pub clock_seconds: Option<f64>,
    pub time_spent_seconds: Option<f64>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MoveReview {
    pub ply: usize,
    pub move_number: usize,
    pub color: String,
    pub san: String,
    pub uci: String,
    pub fen_before: String,
    pub fen_after: String,
    #[serde(default)]
    pub fen_key: Option<String>,
    pub clock_seconds: Option<f64>,
    pub time_spent_seconds: Option<f64>,
    pub eval_before_cp: Option<i32>,
    pub mate_before: Option<i32>,
    pub eval_after_cp: Option<i32>,
    pub mate_after: Option<i32>,
    pub win_pct_before: f64,
    pub win_pct_after: f64,
    pub win_loss: f64,
    pub move_accuracy: f64,
    pub best_uci: Option<String>,
    pub best_san: Option<String>,
    pub second_best_uci: Option<String>,
    pub second_best_win_pct: Option<f64>,
    pub best_pv: Vec<String>,
    pub played_pv: Vec<String>,
    pub classification: String,
    pub headline: String,
    pub explanation: String,
    pub tactical_tags: Vec<String>,
    pub analyzed_depth: u32,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct KeyMoment {
    pub ply: usize,
    pub move_number: usize,
    pub color: String,
    pub san: String,
    pub classification: String,
    pub win_loss: f64,
    pub headline: String,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct PhaseAccuracy {
    pub opening: Option<f64>,
    pub middlegame: Option<f64>,
    pub endgame: Option<f64>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct SidePhaseAccuracy {
    pub white: PhaseAccuracy,
    pub black: PhaseAccuracy,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct EstimatedElo {
    pub white: i32,
    pub black: i32,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ReviewTiming {
    pub elapsed_ms: u64,
    pub mode: String,
    pub target_depth: u32,
    pub node_limit: Option<u64>,
    pub avg_depth: f64,
    pub cache_hits: usize,
    pub forced_skips: usize,
    pub pass2_positions: usize,
    pub workers: usize,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct ReviewSummary {
    #[serde(default)]
    pub white: HashMap<String, usize>,
    #[serde(default)]
    pub black: HashMap<String, usize>,
    #[serde(default)]
    pub key_moments: Vec<KeyMoment>,
    #[serde(default)]
    pub phase_accuracy: Option<SidePhaseAccuracy>,
    #[serde(default)]
    pub estimated_elo: Option<EstimatedElo>,
    #[serde(default)]
    pub timing: Option<ReviewTiming>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ReviewMeta {
    pub engine_name: String,
    pub depth: u32,
    pub multipv: u32,
    pub book_ply: usize,
    pub eco: String,
    pub opening_name: String,
    pub white_accuracy: f64,
    pub black_accuracy: f64,
    pub white_acpl: f64,
    pub black_acpl: f64,
    pub summary: ReviewSummary,
    pub deep_reviewed: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct GameReview {
    pub id: i64,
    pub game_id: i64,
    pub engine_name: String,
    pub depth: u32,
    pub multipv: u32,
    pub book_ply: usize,
    pub eco: Option<String>,
    pub opening_name: Option<String>,
    pub white_accuracy: f64,
    pub black_accuracy: f64,
    pub white_acpl: f64,
    pub black_acpl: f64,
    pub summary: ReviewSummary,
    pub deep_reviewed: bool,
    pub created_at: String,
    pub moves: Vec<MoveReview>,
}

#[derive(Debug, Clone)]
pub struct ReviewedBundle {
    pub game: GameRecord,
    pub review: GameReview,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CachedEvalEntry {
    pub fen_key: String,
    pub engine_name: String,
    pub depth: u32,
    pub nodes: u64,
    pub multipv: u32,
    pub lines: Vec<EngineLine>,
    pub updated_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ReviewProgress {
    pub done: usize,
    pub total: usize,
    pub percent: f64,
    pub label: Option<String>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct BatchReviewStatus {
    pub running: bool,
    pub done: usize,
    pub total: usize,
    pub current_game_id: Option<i64>,
    pub current_label: Option<String>,
    pub current_ply_pct: f64,
    pub drills_created: usize,
    pub errors: Vec<String>,
    pub cancelled: bool,
    pub depth: u32,
    pub mode: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct OpeningInfo {
    pub eco: String,
    pub name: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ExplorerMove {
    pub uci: String,
    pub san: String,
    pub white: u64,
    pub draws: u64,
    pub black: u64,
    pub total: u64,
    pub average_rating: Option<u32>,
    pub avg_accuracy: Option<f64>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ExplorerRecentGame {
    pub game_id: i64,
    pub ply: usize,
    pub san: String,
    pub white_player: String,
    pub black_player: String,
    pub result: String,
    pub played_at: Option<String>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct ExplorerResponse {
    pub available: bool,
    pub source: String,
    pub white: u64,
    pub draws: u64,
    pub black: u64,
    pub opening: Option<OpeningInfo>,
    pub moves: Vec<ExplorerMove>,
    pub recent_games: Vec<ExplorerRecentGame>,
    pub error: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TablebaseMove {
    pub uci: String,
    pub san: String,
    pub category: Option<String>,
    pub dtz: Option<i32>,
    pub dtm: Option<i32>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct TablebaseResponse {
    pub available: bool,
    pub eligible: bool,
    pub category: Option<String>,
    pub dtm: Option<i32>,
    pub dtz: Option<i32>,
    pub moves: Vec<TablebaseMove>,
    pub error: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RepertoireSummary {
    pub id: i64,
    pub name: String,
    pub color: String,
    pub root_fen: String,
    pub created_at: String,
    pub node_count: usize,
    pub due_count: usize,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RepertoireNode {
    pub id: i64,
    pub repertoire_id: i64,
    pub fen_key: String,
    pub fen: String,
    pub move_uci: String,
    pub move_san: String,
    pub next_fen: String,
    pub comment: String,
    pub reps: i32,
    pub interval_days: f64,
    pub ease_factor: f64,
    pub lapses: i32,
    pub due_at: Option<String>,
    pub last_reviewed_at: Option<String>,
    pub created_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DrillCandidate {
    pub game_id: i64,
    pub ply: usize,
    pub fen: String,
    pub solution_uci: String,
    pub solution_pv: Vec<String>,
    pub pv_gap_win: f64,
    pub tactical_tags: Vec<String>,
    pub player_color: String,
    pub played_uci: Option<String>,
    pub played_san: Option<String>,
    pub best_san: Option<String>,
    pub classification: Option<String>,
    pub headline: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DrillItem {
    pub id: i64,
    pub game_id: i64,
    pub ply: usize,
    pub fen: String,
    pub solution_uci: String,
    pub solution_pv: Vec<String>,
    pub pv_gap_win: Option<f64>,
    pub tactical_tags: Vec<String>,
    pub due_at: Option<String>,
    pub interval_days: f64,
    pub ease_factor: f64,
    pub reps: i32,
    pub lapses: i32,
    pub player_color: Option<String>,
    pub played_uci: Option<String>,
    pub played_san: Option<String>,
    pub best_san: Option<String>,
    pub classification: Option<String>,
    pub headline: Option<String>,
    pub last_reviewed_at: Option<String>,
    pub created_at: String,
    pub white_player: Option<String>,
    pub black_player: Option<String>,
    pub opening_name: Option<String>,
    pub eco: Option<String>,
    pub played_at: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct WoodpeckerCycle {
    pub id: i64,
    pub name: String,
    pub cycle_number: i32,
    pub drill_ids: Vec<i64>,
    pub current_index: usize,
    pub solved_count: usize,
    pub failed_count: usize,
    pub total_elapsed_ms: u64,
    pub status: String,
    pub theme_tag: Option<String>,
    pub color_filter: Option<String>,
    pub min_pv_gap: Option<f64>,
    pub created_at: String,
    pub completed_at: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct WoodpeckerGroupRow {
    pub id: i64,
    pub cycle_number: i32,
    pub status: String,
    pub attempts: usize,
    pub total_puzzles: usize,
    pub accuracy_pct: f64,
    pub total_elapsed_ms: u64,
    pub sec_per_puzzle: f64,
    pub speedup_pct: f64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct WoodpeckerGroup {
    pub name: String,
    pub theme_tag: Option<String>,
    pub cycles: Vec<WoodpeckerGroupRow>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PlayerOption {
    pub name: String,
    pub games: usize,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ActivityDay {
    pub date: String,
    pub label: String,
    pub active: bool,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct ActivitySummary {
    pub streak: usize,
    pub days: Vec<ActivityDay>,
    pub due_drills: usize,
    pub due_repertoire_nodes: usize,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct DiagnosticsOverview {
    pub total_games: usize,
    pub reviewed_games: usize,
    pub unreviewed_games: usize,
    pub wins: usize,
    pub draws: usize,
    pub losses: usize,
    pub white_accuracy: f64,
    pub black_accuracy: f64,
    pub white_acpl: f64,
    pub black_acpl: f64,
    pub avg_blunders_per_game: f64,
    pub grade_counts: HashMap<String, usize>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct OpeningBleedRow {
    pub eco: String,
    pub opening_name: String,
    pub color: String,
    pub games: usize,
    pub wins: usize,
    pub draws: usize,
    pub losses: usize,
    pub avg_accuracy: f64,
    pub avg_eval_cp_at_exit: f64,
    pub avg_win_pct_at_exit: f64,
    pub blunder_rate_pct: f64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ClockBucketRow {
    pub key: String,
    pub label: String,
    pub moves: usize,
    pub blunders: usize,
    pub mistakes: usize,
    pub blunder_rate_pct: f64,
    pub avg_win_loss: f64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TimeTroubleMove {
    pub game_id: i64,
    pub ply: usize,
    pub move_number: usize,
    pub color: String,
    pub san: String,
    pub classification: String,
    pub clock_seconds: f64,
    pub win_loss: f64,
    pub headline: String,
    pub opponent: String,
    pub fen_before: String,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct TimeTroubleData {
    pub clock_buckets: Vec<ClockBucketRow>,
    pub think_buckets: Vec<ClockBucketRow>,
    pub worst_moves: Vec<TimeTroubleMove>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BlownWin {
    pub game_id: i64,
    pub opponent: String,
    pub color: String,
    pub result: String,
    pub outcome: String,
    pub opening_name: String,
    pub peak_ply: usize,
    pub peak_win_pct: f64,
    pub peak_eval_cp: Option<i32>,
    pub peak_mate: Option<i32>,
    pub slip_ply: usize,
    pub slip_san: String,
    pub slip_win_loss: f64,
    pub slip_headline: String,
    pub fen_at_peak: String,
    pub played_at: Option<String>,
    #[serde(default)]
    pub win_curve: Vec<f32>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TacticalThemeExample {
    pub game_id: i64,
    pub ply: usize,
    pub move_number: usize,
    pub color: String,
    pub san: String,
    pub classification: String,
    pub win_loss: f64,
    pub headline: String,
    pub opponent: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TacticalThemeRow {
    pub tag: String,
    pub count: usize,
    pub blunder_count: usize,
    pub avg_win_loss: f64,
    pub examples: Vec<TacticalThemeExample>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct DiagnosticsData {
    pub overview: DiagnosticsOverview,
    pub phase_accuracy: SidePhaseAccuracy,
    pub opening_bleed: Vec<OpeningBleedRow>,
    pub time_trouble: TimeTroubleData,
    pub blown_wins: Vec<BlownWin>,
    pub tactical_themes: Vec<TacticalThemeRow>,
    pub players: Vec<PlayerOption>,
    pub activity: ActivitySummary,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SparringMoveResult {
    pub uci: Option<String>,
    pub san: Option<String>,
    pub fen_after: String,
    pub game_over: bool,
    pub outcome: Option<String>,
    pub winner: Option<String>,
    pub eval_cp: Option<i32>,
    pub eval_mate: Option<i32>,
    pub engine_name: String,
}

#[derive(Debug, Clone)]
pub struct SrsUpdate {
    pub reps: i32,
    pub interval_days: f64,
    pub ease_factor: f64,
    pub lapses: i32,
    pub due_at: String,
}
