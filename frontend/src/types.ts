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

export interface AppSettings {
  stockfish_path: string | null
  threads: number
  hash_mb: number
  review_depth: number
  deep_depth: number
  deep_multipv: number
  syzygy_path: string | null
  default_chesscom_user: string
  default_lichess_user: string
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

export interface ReviewSummary {
  white: Partial<Record<Classification, number>>
  black: Partial<Record<Classification, number>>
  key_moments: KeyMoment[]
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
