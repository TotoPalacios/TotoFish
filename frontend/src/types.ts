export type Classification =
  | 'book'
  | 'brilliant'
  | 'great'
  | 'best'
  | 'excellent'
  | 'good'
  | 'inaccuracy'
  | 'mistake'
  | 'missed_win'
  | 'blunder'

export interface EngineStatus {
  available: boolean
  path: string | null
  name: string | null
  author: string | null
  error: string | null
}

export interface HealthResponse {
  ok: boolean
  version: string
  platform: string
  machine: string
  db_path: string
  engine: EngineStatus
}

export type ReviewMode = 'ultra' | 'fast' | 'strong' | 'exact'

export interface AppSettings {
  stockfish_path: string | null
  threads: number
  review_workers: number
  review_mode: ReviewMode
  hash_mb: number
  review_depth: number
  deep_depth: number
  deep_multipv: number
  syzygy_path: string | null
  default_chesscom_user: string
  default_lichess_user: string
  llm_enabled: boolean
  llm_provider: 'ollama' | 'openai'
  llm_base_url: string
  llm_model: string
  llm_api_key?: string | null
  llm_api_key_set?: boolean
  llm_auto_key_moments: boolean
  sparring_elo: number
  sparring_engine_cmd: string | null
}

export interface GameSummary {
  id: number
  source: string
  external_id: string | null
  pgn_hash: string
  url: string | null
  played_at: string | null
  white_player: string
  black_player: string
  white_elo: number | null
  black_elo: number | null
  result: string
  termination: string | null
  time_control: string | null
  time_class: string | null
  rated: boolean
  eco: string | null
  opening_name: string | null
  pgn: string
  ply_count: number
  created_at: string
  review_id?: number | null
  review_depth?: number | null
  white_accuracy?: number | null
  black_accuracy?: number | null
  white_acpl?: number | null
  black_acpl?: number | null
  deep_reviewed?: boolean
}

export interface BaseMove {
  ply: number
  move_number: number
  color: 'white' | 'black'
  san: string
  uci: string
  fen_before: string
  fen_after: string
  clock_seconds: number | null
  time_spent_seconds: number | null
}

export interface MoveReview extends BaseMove {
  eval_before_cp: number | null
  mate_before: number | null
  eval_after_cp: number | null
  mate_after: number | null
  win_pct_before: number
  win_pct_after: number
  win_loss: number
  move_accuracy: number
  best_uci: string | null
  best_san: string | null
  second_best_uci: string | null
  second_best_win_pct: number | null
  best_pv: string[]
  played_pv: string[]
  classification: Classification
  headline: string
  explanation: string
  tactical_tags: string[]
  analyzed_depth: number
}

export interface KeyMoment {
  ply: number
  move_number: number
  color: 'white' | 'black'
  san: string
  classification: Classification
  win_loss: number
  headline: string
}

export interface ReviewTiming {
  elapsed_ms: number
  mode: string
  target_depth: number
  node_limit: number | null
  avg_depth: number
  cache_hits: number
  forced_skips: number
  pass2_positions: number
  workers: number
}

export interface ReviewSummary {
  white: Partial<Record<Classification, number>>
  black: Partial<Record<Classification, number>>
  key_moments: KeyMoment[]
  phase_accuracy?: {
    white: PhaseAccuracy
    black: PhaseAccuracy
  }
  estimated_elo?: {
    white: number
    black: number
  }
  timing?: ReviewTiming
}

export interface GameReview {
  id: number
  game_id: number
  engine_name: string
  depth: number
  multipv: number
  book_ply: number
  eco: string | null
  opening_name: string | null
  white_accuracy: number
  black_accuracy: number
  white_acpl: number
  black_acpl: number
  summary: ReviewSummary
  deep_reviewed: boolean
  created_at: string
  moves: MoveReview[]
}

export interface GameDetailResponse {
  game: GameSummary
  moves: BaseMove[]
  review: GameReview | null
}

export interface ImportResponse {
  imported: number
  skipped: number
  games: GameSummary[]
}

export interface EngineLine {
  multipv: number
  cp: number | null
  mate: number | null
  depth: number
  seldepth: number
  nodes: number
  nps: number
  pv: string[]
  san_pv: string[]
}

export interface DeepDiveSnapshot {
  fen: string
  engine_name: string
  depth: number
  nodes: number
  nps: number
  time_ms: number
  lines: EngineLine[]
  cached?: boolean
}

export interface ReviewProgress {
  done: number
  total: number
  percent: number
  ply?: number | null
  san?: string | null
}

// pillar 3: diagnostics & batch review
export interface BatchReviewStatus {
  running: boolean
  done: number
  total: number
  current_game_id: number | null
  current_label: string | null
  current_ply_pct: number
  drills_created: number
  errors: Array<{ game_id: number; error: string }>
  cancelled: boolean
  depth: number
  mode?: string
}

export interface OpeningBleedRow {
  eco: string
  opening_name: string
  color: 'white' | 'black'
  games: number
  wins: number
  draws: number
  losses: number
  avg_accuracy: number
  avg_eval_cp_at_exit: number
  avg_win_pct_at_exit: number
  blunder_rate_pct: number
}

export interface ClockBucketRow {
  key: string
  label: string
  moves: number
  blunders: number
  mistakes?: number
  blunder_rate_pct: number
  avg_win_loss: number
}

export interface TimeTroubleMove {
  game_id: number
  ply: number
  move_number: number
  color: 'white' | 'black'
  san: string
  classification: Classification
  clock_seconds: number
  win_loss: number
  headline: string
  opponent: string
  fen_before: string
}

export interface BlownWin {
  game_id: number
  opponent: string
  color: 'white' | 'black'
  result: string
  outcome: 'draw' | 'loss'
  opening_name: string
  peak_ply: number
  peak_win_pct: number
  peak_eval_cp: number | null
  peak_mate: number | null
  slip_ply: number
  slip_san: string
  slip_win_loss: number
  slip_headline: string
  fen_at_peak: string
  played_at: string | null
}

export interface TacticalThemeExample {
  game_id: number
  ply: number
  move_number: number
  color: 'white' | 'black'
  san: string
  classification: Classification
  win_loss: number
  headline: string
  opponent: string
}

export interface TacticalThemeRow {
  tag: string
  count: number
  blunder_count: number
  avg_win_loss: number
  examples: TacticalThemeExample[]
}

export interface DiagnosticsResponse {
  overview: {
    total_games: number
    reviewed_games: number
    unreviewed_games: number
    wins: number
    draws: number
    losses: number
    white_accuracy: number
    black_accuracy: number
    white_acpl: number
    black_acpl: number
    avg_blunders_per_game: number
    grade_counts: Partial<Record<Classification, number>>
  }
  opening_bleed: OpeningBleedRow[]
  time_trouble: {
    clock_buckets: ClockBucketRow[]
    think_buckets: ClockBucketRow[]
    worst_moves: TimeTroubleMove[]
  }
  blown_wins: BlownWin[]
  tactical_themes: TacticalThemeRow[]
  phase_accuracy?: {
    white: PhaseAccuracy
    black: PhaseAccuracy
  }
  activity?: ActivitySummary
  players: Array<{ name: string; games: number }>
  batch: BatchReviewStatus
}

// pillar 4: drills, woodpecker & conversion sparring
export interface DrillItem {
  id: number
  game_id: number
  ply: number
  fen: string
  solution_uci: string
  solution_pv: string[]
  pv_gap_win: number | null
  tactical_tags: string[]
  due_at: string | null
  interval_days: number
  ease_factor: number
  reps: number
  lapses: number
  player_color: 'white' | 'black' | null
  played_uci: string | null
  played_san: string | null
  best_san: string | null
  classification: Classification | null
  headline: string | null
  last_reviewed_at: string | null
  created_at: string
  white_player: string
  black_player: string
  opening_name: string | null
  eco: string | null
  played_at: string | null
}

export interface WoodpeckerCycle {
  id: number
  name: string
  cycle_number: number
  drill_ids: number[]
  current_index: number
  solved_count: number
  failed_count: number
  total_elapsed_ms: number
  status: 'active' | 'completed'
  created_at: string
  completed_at: string | null
}

export interface SparringMoveResponse {
  uci: string | null
  san: string | null
  fen_after: string
  game_over: boolean
  outcome: string | null
  winner: 'white' | 'black' | 'draw' | null
  eval_cp: number | null
  eval_mate: number | null
  engine_name: string
}

// v0.3: phase accuracy, explorer, tablebase, repertoire, activity, woodpecker groups
export interface PhaseAccuracy {
  opening: number | null
  middlegame: number | null
  endgame: number | null
}

export interface ExplorerMove {
  uci: string
  san: string
  white: number
  draws: number
  black: number
  total: number
  average_rating?: number | null
  avg_accuracy?: number | null
}

export interface ExplorerGameRef {
  game_id: number
  ply: number
  san: string
  white_player: string
  black_player: string
  result: string
  played_at: string | null
}

export interface ExplorerResponse {
  available: boolean
  source: 'personal' | 'masters' | 'lichess'
  white: number
  draws: number
  black: number
  opening: { eco: string; name: string } | null
  moves: ExplorerMove[]
  recent_games: ExplorerGameRef[]
  error: string | null
}

export interface TablebaseMove {
  uci: string
  san: string
  category: string
  dtz: number | null
  dtm: number | null
}

export interface TablebaseResponse {
  available: boolean
  eligible: boolean
  category: string | null
  dtm: number | null
  dtz: number | null
  moves: TablebaseMove[]
  error?: string | null
}

export interface ActivitySummary {
  streak: number
  days: Array<{ date: string; label: string; active: boolean }>
  due_drills: number
  due_repertoire_nodes: number
}

export interface RepertoireSummary {
  id: number
  name: string
  color: 'white' | 'black'
  root_fen: string
  created_at: string
  node_count: number
  due_count: number
}

export interface RepertoireNode {
  id: number
  repertoire_id: number
  fen_key: string
  fen: string
  move_uci: string
  move_san: string
  next_fen: string
  comment: string
  reps: number
  interval_days: number
  ease_factor: number
  lapses: number
  due_at: string | null
  last_reviewed_at: string | null
  created_at: string
}

export interface WoodpeckerCycleStat {
  id: number
  cycle_number: number
  status: 'active' | 'completed'
  attempts: number
  total_puzzles: number
  accuracy_pct: number
  total_elapsed_ms: number
  sec_per_puzzle: number
  speedup_pct: number
}

export interface WoodpeckerGroup {
  name: string
  theme_tag: string | null
  cycles: WoodpeckerCycleStat[]
}
