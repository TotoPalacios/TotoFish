use std::collections::HashMap;
use std::path::Path;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use anyhow::{Context, Result};
use chrono::{NaiveDate, SecondsFormat, TimeDelta, Utc};
use rusqlite::{params, params_from_iter, types::Value, Connection, OptionalExtension, Row};

use crate::academy::models::{
    EndgameProgress, LessonProgress, MasterGameProgress, OpeningSrsState, TacticsPuzzleStat,
    TimedDrillRun,
};
use crate::chess_util::normalize_fen_key;
use crate::models::{
    ActivityDay, ActivitySummary, CachedEvalEntry, DrillCandidate, DrillItem, EngineLine,
    ExplorerMove, ExplorerRecentGame, GameRecord, GameReview, MoveReview, ParsedGame, PlayerOption,
    RepertoireNode, RepertoireSummary, ReviewMeta, ReviewSummary, ReviewedBundle, SrsUpdate,
    WoodpeckerCycle,
};

const SCHEMA_SQL: &str = r#"
CREATE TABLE IF NOT EXISTS games (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    source TEXT NOT NULL,
    external_id TEXT,
    pgn_hash TEXT NOT NULL UNIQUE,
    url TEXT,
    played_at TEXT,
    white_player TEXT NOT NULL,
    black_player TEXT NOT NULL,
    white_elo INTEGER,
    black_elo INTEGER,
    result TEXT NOT NULL,
    termination TEXT,
    time_control TEXT,
    time_class TEXT,
    rated INTEGER NOT NULL DEFAULT 1,
    eco TEXT,
    opening_name TEXT,
    pgn TEXT NOT NULL,
    ply_count INTEGER NOT NULL DEFAULT 0,
    created_at TEXT NOT NULL
);

CREATE INDEX IF NOT EXISTS idx_games_played_at ON games(played_at DESC, id DESC);
CREATE INDEX IF NOT EXISTS idx_games_source ON games(source);

CREATE TABLE IF NOT EXISTS reviews (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    game_id INTEGER NOT NULL REFERENCES games(id) ON DELETE CASCADE,
    engine_name TEXT NOT NULL,
    depth INTEGER NOT NULL,
    multipv INTEGER NOT NULL,
    book_ply INTEGER NOT NULL DEFAULT 0,
    eco TEXT,
    opening_name TEXT,
    white_accuracy REAL,
    black_accuracy REAL,
    white_acpl REAL,
    black_acpl REAL,
    summary_json TEXT NOT NULL DEFAULT '{}',
    deep_reviewed INTEGER NOT NULL DEFAULT 0,
    created_at TEXT NOT NULL
);

CREATE INDEX IF NOT EXISTS idx_reviews_game ON reviews(game_id, id DESC);

CREATE TABLE IF NOT EXISTS move_reviews (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    review_id INTEGER NOT NULL REFERENCES reviews(id) ON DELETE CASCADE,
    game_id INTEGER NOT NULL REFERENCES games(id) ON DELETE CASCADE,
    ply INTEGER NOT NULL,
    move_number INTEGER NOT NULL,
    color TEXT NOT NULL,
    san TEXT NOT NULL,
    uci TEXT NOT NULL,
    fen_before TEXT NOT NULL,
    fen_after TEXT NOT NULL,
    fen_key TEXT,
    clock_seconds REAL,
    time_spent_seconds REAL,
    eval_before_cp INTEGER,
    mate_before INTEGER,
    eval_after_cp INTEGER,
    mate_after INTEGER,
    win_pct_before REAL NOT NULL,
    win_pct_after REAL NOT NULL,
    win_loss REAL NOT NULL,
    move_accuracy REAL NOT NULL,
    best_uci TEXT,
    best_san TEXT,
    second_best_uci TEXT,
    second_best_win_pct REAL,
    best_pv_json TEXT NOT NULL DEFAULT '[]',
    played_pv_json TEXT NOT NULL DEFAULT '[]',
    classification TEXT NOT NULL,
    headline TEXT NOT NULL,
    explanation TEXT NOT NULL,
    tactical_tags_json TEXT NOT NULL DEFAULT '[]',
    analyzed_depth INTEGER NOT NULL DEFAULT 0,
    UNIQUE(review_id, ply)
);

CREATE INDEX IF NOT EXISTS idx_move_reviews_review ON move_reviews(review_id, ply);
CREATE INDEX IF NOT EXISTS idx_move_reviews_class ON move_reviews(classification);

CREATE TABLE IF NOT EXISTS deep_evals (
    fen_key TEXT NOT NULL,
    engine_name TEXT NOT NULL,
    depth INTEGER NOT NULL,
    multipv INTEGER NOT NULL,
    lines_json TEXT NOT NULL,
    updated_at TEXT NOT NULL,
    PRIMARY KEY(fen_key, depth, multipv)
);

CREATE TABLE IF NOT EXISTS position_evals (
    fen_key TEXT PRIMARY KEY,
    engine_name TEXT NOT NULL,
    depth INTEGER NOT NULL,
    nodes INTEGER NOT NULL DEFAULT 0,
    multipv INTEGER NOT NULL DEFAULT 1,
    lines_json TEXT NOT NULL,
    updated_at TEXT NOT NULL
);

CREATE TABLE IF NOT EXISTS drills (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    game_id INTEGER NOT NULL REFERENCES games(id) ON DELETE CASCADE,
    ply INTEGER NOT NULL,
    fen TEXT NOT NULL,
    solution_uci TEXT NOT NULL,
    solution_pv_json TEXT NOT NULL DEFAULT '[]',
    pv_gap_win REAL,
    tactical_tags_json TEXT NOT NULL DEFAULT '[]',
    due_at TEXT,
    interval_days REAL NOT NULL DEFAULT 0,
    ease_factor REAL NOT NULL DEFAULT 2.5,
    reps INTEGER NOT NULL DEFAULT 0,
    lapses INTEGER NOT NULL DEFAULT 0,
    player_color TEXT,
    played_uci TEXT,
    played_san TEXT,
    best_san TEXT,
    classification TEXT,
    headline TEXT,
    last_reviewed_at TEXT,
    created_at TEXT NOT NULL,
    UNIQUE(game_id, ply)
);

CREATE INDEX IF NOT EXISTS idx_drills_due ON drills(due_at);

CREATE TABLE IF NOT EXISTS woodpecker_cycles (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    name TEXT NOT NULL,
    cycle_number INTEGER NOT NULL DEFAULT 1,
    drill_ids_json TEXT NOT NULL DEFAULT '[]',
    current_index INTEGER NOT NULL DEFAULT 0,
    solved_count INTEGER NOT NULL DEFAULT 0,
    failed_count INTEGER NOT NULL DEFAULT 0,
    total_elapsed_ms INTEGER NOT NULL DEFAULT 0,
    status TEXT NOT NULL DEFAULT 'active',
    theme_tag TEXT,
    color_filter TEXT,
    min_pv_gap REAL,
    created_at TEXT NOT NULL,
    completed_at TEXT
);

CREATE TABLE IF NOT EXISTS drill_attempts (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    drill_id INTEGER NOT NULL REFERENCES drills(id) ON DELETE CASCADE,
    mode TEXT NOT NULL DEFAULT 'srs',
    cycle_id INTEGER REFERENCES woodpecker_cycles(id) ON DELETE SET NULL,
    solved INTEGER NOT NULL,
    elapsed_ms INTEGER NOT NULL DEFAULT 0,
    created_at TEXT NOT NULL
);

CREATE INDEX IF NOT EXISTS idx_drill_attempts_drill ON drill_attempts(drill_id, id DESC);

CREATE TABLE IF NOT EXISTS repertoires (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    name TEXT NOT NULL,
    color TEXT NOT NULL,
    root_fen TEXT NOT NULL,
    created_at TEXT NOT NULL
);

CREATE TABLE IF NOT EXISTS repertoire_nodes (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    repertoire_id INTEGER NOT NULL REFERENCES repertoires(id) ON DELETE CASCADE,
    fen_key TEXT NOT NULL,
    fen TEXT NOT NULL,
    move_uci TEXT NOT NULL,
    move_san TEXT NOT NULL,
    next_fen TEXT NOT NULL,
    comment TEXT NOT NULL DEFAULT '',
    reps INTEGER NOT NULL DEFAULT 0,
    interval_days REAL NOT NULL DEFAULT 0,
    ease_factor REAL NOT NULL DEFAULT 2.5,
    lapses INTEGER NOT NULL DEFAULT 0,
    due_at TEXT,
    last_reviewed_at TEXT,
    created_at TEXT NOT NULL,
    UNIQUE(repertoire_id, fen_key, move_uci)
);

CREATE INDEX IF NOT EXISTS idx_rep_nodes_lookup ON repertoire_nodes(repertoire_id, fen_key);
CREATE INDEX IF NOT EXISTS idx_rep_nodes_due ON repertoire_nodes(repertoire_id, due_at);

CREATE TABLE IF NOT EXISTS settings (
    key TEXT PRIMARY KEY,
    value_json TEXT NOT NULL,
    updated_at TEXT NOT NULL
);

CREATE TABLE IF NOT EXISTS academy_lesson_progress (
    lesson_id TEXT PRIMARY KEY,
    completed_steps INTEGER NOT NULL DEFAULT 0,
    total_steps INTEGER NOT NULL DEFAULT 0,
    completed INTEGER NOT NULL DEFAULT 0,
    best_accuracy REAL NOT NULL DEFAULT 0,
    updated_at TEXT NOT NULL
);

CREATE TABLE IF NOT EXISTS academy_opening_srs (
    course_id TEXT NOT NULL,
    node_key TEXT NOT NULL,
    reps INTEGER NOT NULL DEFAULT 0,
    interval_days REAL NOT NULL DEFAULT 0,
    ease_factor REAL NOT NULL DEFAULT 2.5,
    lapses INTEGER NOT NULL DEFAULT 0,
    due_at TEXT,
    last_reviewed_at TEXT,
    PRIMARY KEY (course_id, node_key)
);

CREATE TABLE IF NOT EXISTS academy_master_progress (
    game_id TEXT PRIMARY KEY,
    best_score INTEGER NOT NULL DEFAULT 0,
    max_score INTEGER NOT NULL DEFAULT 0,
    checkpoints_done INTEGER NOT NULL DEFAULT 0,
    completed INTEGER NOT NULL DEFAULT 0,
    updated_at TEXT NOT NULL
);

CREATE TABLE IF NOT EXISTS academy_endgame_progress (
    drill_id TEXT PRIMARY KEY,
    attempts INTEGER NOT NULL DEFAULT 0,
    solved INTEGER NOT NULL DEFAULT 0,
    best_moves INTEGER,
    last_result TEXT NOT NULL DEFAULT '',
    updated_at TEXT NOT NULL
);

CREATE TABLE IF NOT EXISTS academy_tactics_stats (
    puzzle_id TEXT PRIMARY KEY,
    attempts INTEGER NOT NULL DEFAULT 0,
    solved INTEGER NOT NULL DEFAULT 0,
    best_ms INTEGER,
    last_attempt_at TEXT NOT NULL
);

CREATE TABLE IF NOT EXISTS academy_timed_runs (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    motif TEXT NOT NULL,
    duration_sec INTEGER NOT NULL,
    solved INTEGER NOT NULL,
    failed INTEGER NOT NULL,
    rating_after INTEGER NOT NULL,
    created_at TEXT NOT NULL
);
"#;

pub fn utc_now_iso() -> String {
    Utc::now().to_rfc3339_opts(SecondsFormat::Secs, true)
}

pub fn should_replace_eval(old_depth: u32, old_nodes: u64, old_mpv: u32, new_depth: u32, new_nodes: u64, new_mpv: u32) -> bool {
    if new_mpv >= old_mpv && (new_depth > old_depth || (new_depth == old_depth && new_nodes > old_nodes)) {
        return true;
    }
    if new_mpv > old_mpv && new_depth + 2 >= old_depth {
        return true;
    }
    new_depth >= old_depth + 3
}

#[derive(Clone)]
pub struct Store {
    conn: Arc<Mutex<Connection>>,
}

impl Store {
    pub fn open(path: &Path) -> Result<Self> {
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent)?;
        }
        let conn = Connection::open(path)
            .with_context(|| format!("Failed to open SQLite DB at {}", path.display()))?;
        conn.busy_timeout(Duration::from_secs(30))?;
        conn.execute_batch(
            "PRAGMA journal_mode = WAL;
             PRAGMA foreign_keys = ON;
             PRAGMA synchronous = NORMAL;",
        )?;
        conn.execute_batch(SCHEMA_SQL)?;
        migrate_columns(&conn)?;
        conn.execute_batch("CREATE INDEX IF NOT EXISTS idx_move_reviews_fen ON move_reviews(fen_key);")?;
        backfill_move_fen_keys(&conn)?;
        Ok(Self {
            conn: Arc::new(Mutex::new(conn)),
        })
    }

    pub fn open_in_memory() -> Result<Self> {
        let conn = Connection::open_in_memory()?;
        conn.execute_batch("PRAGMA foreign_keys = ON;")?;
        conn.execute_batch(SCHEMA_SQL)?;
        migrate_columns(&conn)?;
        conn.execute_batch("CREATE INDEX IF NOT EXISTS idx_move_reviews_fen ON move_reviews(fen_key);")?;
        Ok(Self {
            conn: Arc::new(Mutex::new(conn)),
        })
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, Connection> {
        self.conn.lock().unwrap_or_else(|e| e.into_inner())
    }

    pub fn upsert_game(&self, item: &ParsedGame) -> Result<(GameRecord, bool)> {
        let conn = self.lock();
        if let Some(existing) = conn
            .query_row(
                "SELECT * FROM games WHERE pgn_hash = ?",
                params![item.pgn_hash],
                row_to_game,
            )
            .optional()?
        {
            return Ok((existing, false));
        }

        let now = utc_now_iso();
        conn.execute(
            r#"
            INSERT INTO games (
                source, external_id, pgn_hash, url, played_at,
                white_player, black_player, white_elo, black_elo,
                result, termination, time_control, time_class, rated,
                eco, opening_name, pgn, ply_count, created_at
            ) VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)
            "#,
            params![
                item.source,
                item.external_id,
                item.pgn_hash,
                item.url,
                item.played_at,
                item.white_player,
                item.black_player,
                item.white_elo,
                item.black_elo,
                item.result,
                item.termination,
                item.time_control,
                item.time_class,
                if item.rated { 1i32 } else { 0i32 },
                item.eco,
                item.opening_name,
                item.pgn,
                item.ply_count as i64,
                now,
            ],
        )?;
        let id = conn.last_insert_rowid();
        let saved = conn.query_row("SELECT * FROM games WHERE id = ?", params![id], row_to_game)?;
        Ok((saved, true))
    }

    pub fn list_known_external_ids(&self, source: &str) -> Result<std::collections::HashSet<String>> {
        let conn = self.lock();
        let mut stmt = conn.prepare(
            "SELECT external_id FROM games WHERE source = ? AND external_id IS NOT NULL AND external_id != ''",
        )?;
        let rows = stmt.query_map(params![source], |r| r.get::<_, String>(0))?;
        let mut set = std::collections::HashSet::new();
        for r in rows {
            if let Ok(id) = r {
                set.insert(id);
            }
        }
        Ok(set)
    }

    pub fn latest_played_at_ms(&self, source: &str) -> Result<Option<i64>> {
        let conn = self.lock();
        let raw: Option<String> = conn
            .query_row(
                "SELECT MAX(played_at) FROM games WHERE source = ? AND played_at IS NOT NULL",
                params![source],
                |r| r.get(0),
            )
            .optional()?
            .flatten();
        let Some(iso) = raw else {
            return Ok(None);
        };
        Ok(chrono::DateTime::parse_from_rfc3339(&iso)
            .ok()
            .map(|dt| dt.timestamp_millis()))
    }

    /// Inserts parsed games in a single SQLite transaction, skipping duplicates by pgn_hash.
    pub fn upsert_games_batch(&self, items: &[ParsedGame]) -> Result<(usize, usize, Option<i64>)> {
        if items.is_empty() {
            return Ok((0, 0, None));
        }
        let mut conn = self.lock();
        let tx = conn.transaction()?;
        let now = utc_now_iso();
        let mut imported = 0usize;
        let mut skipped = 0usize;
        let mut first_id: Option<i64> = None;

        {
            let mut check_stmt =
                tx.prepare_cached("SELECT id FROM games WHERE pgn_hash = ? LIMIT 1")?;
            let mut insert_stmt = tx.prepare_cached(
                r#"
                INSERT INTO games (
                    source, external_id, pgn_hash, url, played_at,
                    white_player, black_player, white_elo, black_elo,
                    result, termination, time_control, time_class, rated,
                    eco, opening_name, pgn, ply_count, created_at
                ) VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)
                "#,
            )?;

            for item in items {
                if let Some(existing_id) = check_stmt
                    .query_row(params![item.pgn_hash], |r| r.get::<_, i64>(0))
                    .optional()?
                {
                    if first_id.is_none() {
                        first_id = Some(existing_id);
                    }
                    skipped += 1;
                    continue;
                }
                insert_stmt.execute(params![
                    item.source,
                    item.external_id,
                    item.pgn_hash,
                    item.url,
                    item.played_at,
                    item.white_player,
                    item.black_player,
                    item.white_elo,
                    item.black_elo,
                    item.result,
                    item.termination,
                    item.time_control,
                    item.time_class,
                    if item.rated { 1i32 } else { 0i32 },
                    item.eco,
                    item.opening_name,
                    item.pgn,
                    item.ply_count as i64,
                    now,
                ])?;
                let id = tx.last_insert_rowid();
                if first_id.is_none() {
                    first_id = Some(id);
                }
                imported += 1;
            }
        }

        tx.commit()?;
        Ok((imported, skipped, first_id))
    }

    pub fn count_games(&self) -> Result<usize> {
        let conn = self.lock();
        let n: i64 = conn.query_row("SELECT COUNT(*) FROM games", [], |r| r.get(0))?;
        Ok(n.max(0) as usize)
    }

    pub fn list_games(&self, source: Option<&str>, search: Option<&str>, limit: usize) -> Result<Vec<GameRecord>> {
        let conn = self.lock();
        let mut clauses: Vec<String> = Vec::new();
        let mut values: Vec<Value> = Vec::new();

        if let Some(src) = source.map(str::trim).filter(|s| !s.is_empty() && *s != "all") {
            clauses.push("g.source = ?".to_string());
            values.push(Value::Text(src.to_string()));
        }
        if let Some(q) = search.map(str::trim).filter(|s| !s.is_empty()) {
            let like = format!("%{}%", q);
            clauses.push(
                "(g.white_player LIKE ? OR g.black_player LIKE ? OR COALESCE(g.opening_name, '') LIKE ? OR COALESCE(g.eco, '') LIKE ?)".to_string(),
            );
            for _ in 0..4 {
                values.push(Value::Text(like.clone()));
            }
        }
        values.push(Value::Integer(limit.max(1) as i64));

        let where_sql = if clauses.is_empty() {
            String::new()
        } else {
            format!("WHERE {}", clauses.join(" AND "))
        };
        let sql = format!(
            r#"
            SELECT
                g.*,
                r.id AS review_id,
                r.depth AS review_depth,
                r.white_accuracy,
                r.black_accuracy,
                r.white_acpl,
                r.black_acpl,
                r.deep_reviewed
            FROM games g
            LEFT JOIN reviews r ON r.id = (
                SELECT r2.id FROM reviews r2 WHERE r2.game_id = g.id ORDER BY r2.id DESC LIMIT 1
            )
            {}
            ORDER BY COALESCE(g.played_at, g.created_at) DESC, g.id DESC
            LIMIT ?
            "#,
            where_sql
        );
        let mut stmt = conn.prepare(&sql)?;
        let rows = stmt.query_map(params_from_iter(values), row_to_game_joined)?;
        let mut out = Vec::new();
        for r in rows {
            out.push(r?);
        }
        Ok(out)
    }

    pub fn list_unreviewed_games(&self, limit: usize, source: Option<&str>, player: Option<&str>) -> Result<Vec<GameRecord>> {
        let conn = self.lock();
        let mut clauses = vec!["NOT EXISTS (SELECT 1 FROM reviews r WHERE r.game_id = g.id)".to_string()];
        let mut values: Vec<Value> = Vec::new();
        if let Some(src) = source.map(str::trim).filter(|s| !s.is_empty() && *s != "all") {
            clauses.push("g.source = ?".to_string());
            values.push(Value::Text(src.to_string()));
        }
        if let Some(pl) = player.map(str::trim).filter(|s| !s.is_empty()) {
            let handle = pl.to_ascii_lowercase();
            clauses.push("(LOWER(g.white_player) = ? OR LOWER(g.black_player) = ?)".to_string());
            values.push(Value::Text(handle.clone()));
            values.push(Value::Text(handle));
        }
        values.push(Value::Integer(limit.max(1) as i64));
        let sql = format!(
            "SELECT g.* FROM games g WHERE {} ORDER BY COALESCE(g.played_at, g.created_at) DESC, g.id DESC LIMIT ?",
            clauses.join(" AND ")
        );
        let mut stmt = conn.prepare(&sql)?;
        let rows = stmt.query_map(params_from_iter(values), row_to_game)?;
        let mut out = Vec::new();
        for r in rows {
            out.push(r?);
        }
        Ok(out)
    }

    pub fn list_players(&self, limit: usize) -> Result<Vec<PlayerOption>> {
        let conn = self.lock();
        let sql = r#"
            SELECT name, COUNT(*) AS games FROM (
                SELECT white_player AS name FROM games
                UNION ALL
                SELECT black_player AS name FROM games
            )
            GROUP BY LOWER(name)
            ORDER BY games DESC, LOWER(name) ASC
            LIMIT ?
        "#;
        let mut stmt = conn.prepare(sql)?;
        let rows = stmt.query_map(params![limit as i64], |r| {
            Ok(PlayerOption {
                name: r.get(0)?,
                games: r.get::<_, i64>(1)? as usize,
            })
        })?;
        let mut out = Vec::new();
        for r in rows {
            out.push(r?);
        }
        Ok(out)
    }

    pub fn get_game(&self, game_id: i64) -> Result<Option<GameRecord>> {
        let conn = self.lock();
        conn.query_row("SELECT * FROM games WHERE id = ?", params![game_id], row_to_game)
            .optional()
            .map_err(Into::into)
    }

    pub fn delete_game(&self, game_id: i64) -> Result<bool> {
        let conn = self.lock();
        let changed = conn.execute("DELETE FROM games WHERE id = ?", params![game_id])?;
        Ok(changed > 0)
    }

    pub fn save_review(&self, game_id: i64, meta: &ReviewMeta, moves: &[MoveReview]) -> Result<i64> {
        let mut conn = self.lock();
        let tx = conn.transaction()?;
        let now = utc_now_iso();
        tx.execute("DELETE FROM reviews WHERE game_id = ?", params![game_id])?;
        tx.execute(
            r#"
            INSERT INTO reviews (
                game_id, engine_name, depth, multipv, book_ply,
                eco, opening_name, white_accuracy, black_accuracy,
                white_acpl, black_acpl, summary_json, deep_reviewed, created_at
            ) VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)
            "#,
            params![
                game_id,
                meta.engine_name,
                meta.depth,
                meta.multipv,
                meta.book_ply as i64,
                meta.eco,
                meta.opening_name,
                meta.white_accuracy,
                meta.black_accuracy,
                meta.white_acpl,
                meta.black_acpl,
                serde_json::to_string(&meta.summary)?,
                if meta.deep_reviewed { 1i32 } else { 0i32 },
                now,
            ],
        )?;
        let review_id = tx.last_insert_rowid();
        {
            let mut stmt = tx.prepare(
                r#"
                INSERT INTO move_reviews (
                    review_id, game_id, ply, move_number, color, san, uci,
                    fen_before, fen_after, fen_key, clock_seconds, time_spent_seconds,
                    eval_before_cp, mate_before, eval_after_cp, mate_after,
                    win_pct_before, win_pct_after, win_loss, move_accuracy,
                    best_uci, best_san, second_best_uci, second_best_win_pct,
                    best_pv_json, played_pv_json, classification, headline,
                    explanation, tactical_tags_json, analyzed_depth
                ) VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)
                "#,
            )?;
            for m in moves {
                let fk = m
                    .fen_key
                    .clone()
                    .unwrap_or_else(|| normalize_fen_key(&m.fen_before));
                stmt.execute(params![
                    review_id,
                    game_id,
                    m.ply as i64,
                    m.move_number as i64,
                    m.color,
                    m.san,
                    m.uci,
                    m.fen_before,
                    m.fen_after,
                    fk,
                    m.clock_seconds,
                    m.time_spent_seconds,
                    m.eval_before_cp,
                    m.mate_before,
                    m.eval_after_cp,
                    m.mate_after,
                    m.win_pct_before,
                    m.win_pct_after,
                    m.win_loss,
                    m.move_accuracy,
                    m.best_uci,
                    m.best_san,
                    m.second_best_uci,
                    m.second_best_win_pct,
                    serde_json::to_string(&m.best_pv)?,
                    serde_json::to_string(&m.played_pv)?,
                    m.classification,
                    m.headline,
                    m.explanation,
                    serde_json::to_string(&m.tactical_tags)?,
                    m.analyzed_depth,
                ])?;
            }
        }
        if !meta.eco.is_empty() || !meta.opening_name.is_empty() {
            let eco_opt = if meta.eco.is_empty() { None } else { Some(meta.eco.as_str()) };
            let name_opt = if meta.opening_name.is_empty() { None } else { Some(meta.opening_name.as_str()) };
            tx.execute(
                "UPDATE games SET eco = COALESCE(?, eco), opening_name = COALESCE(?, opening_name) WHERE id = ?",
                params![eco_opt, name_opt, game_id],
            )?;
        }
        tx.commit()?;
        Ok(review_id)
    }

    pub fn get_latest_review(&self, game_id: i64) -> Result<Option<GameReview>> {
        let conn = self.lock();
        let review_opt = conn
            .query_row(
                "SELECT * FROM reviews WHERE game_id = ? ORDER BY id DESC LIMIT 1",
                params![game_id],
                row_to_review,
            )
            .optional()?;
        let Some(mut review) = review_opt else {
            return Ok(None);
        };
        let mut stmt = conn.prepare("SELECT * FROM move_reviews WHERE review_id = ? ORDER BY ply ASC")?;
        let rows = stmt.query_map(params![review.id], row_to_move_review)?;
        let mut moves = Vec::new();
        for r in rows {
            moves.push(r?);
        }
        review.moves = moves;
        Ok(Some(review))
    }

    pub fn update_move_reviews(
        &self,
        review_id: i64,
        moves: &[MoveReview],
        summary: &ReviewSummary,
        white_accuracy: f64,
        black_accuracy: f64,
        white_acpl: f64,
        black_acpl: f64,
        deep_reviewed: bool,
    ) -> Result<()> {
        let mut conn = self.lock();
        let tx = conn.transaction()?;
        let game_id_opt: Option<i64> = tx
            .query_row(
                "SELECT game_id FROM reviews WHERE id = ?",
                params![review_id],
                |r| r.get(0),
            )
            .optional()?;
        let Some(game_id) = game_id_opt else {
            return Ok(());
        };
        {
            let mut stmt = tx.prepare(
                r#"
                UPDATE move_reviews SET
                    eval_before_cp = ?, mate_before = ?,
                    eval_after_cp = ?, mate_after = ?,
                    win_pct_before = ?, win_pct_after = ?,
                    win_loss = ?, move_accuracy = ?,
                    best_uci = ?, best_san = ?,
                    second_best_uci = ?, second_best_win_pct = ?,
                    best_pv_json = ?, played_pv_json = ?,
                    classification = ?, headline = ?,
                    explanation = ?, tactical_tags_json = ?,
                    analyzed_depth = ?
                WHERE review_id = ? AND ply = ? AND game_id = ?
                "#,
            )?;
            for m in moves {
                stmt.execute(params![
                    m.eval_before_cp,
                    m.mate_before,
                    m.eval_after_cp,
                    m.mate_after,
                    m.win_pct_before,
                    m.win_pct_after,
                    m.win_loss,
                    m.move_accuracy,
                    m.best_uci,
                    m.best_san,
                    m.second_best_uci,
                    m.second_best_win_pct,
                    serde_json::to_string(&m.best_pv)?,
                    serde_json::to_string(&m.played_pv)?,
                    m.classification,
                    m.headline,
                    m.explanation,
                    serde_json::to_string(&m.tactical_tags)?,
                    m.analyzed_depth,
                    review_id,
                    m.ply as i64,
                    game_id,
                ])?;
            }
        }
        tx.execute(
            r#"
            UPDATE reviews SET
                summary_json = ?, white_accuracy = ?, black_accuracy = ?,
                white_acpl = ?, black_acpl = ?, deep_reviewed = ?
            WHERE id = ?
            "#,
            params![
                serde_json::to_string(summary)?,
                white_accuracy,
                black_accuracy,
                white_acpl,
                black_acpl,
                if deep_reviewed { 1i32 } else { 0i32 },
                review_id,
            ],
        )?;
        tx.commit()?;
        Ok(())
    }

    pub fn update_move_explanation(&self, review_id: i64, ply: usize, headline: &str, explanation: &str) -> Result<()> {
        let conn = self.lock();
        conn.execute(
            "UPDATE move_reviews SET headline = ?, explanation = ? WHERE review_id = ? AND ply = ?",
            params![headline, explanation, review_id, ply as i64],
        )?;
        Ok(())
    }

    pub fn get_reviewed_games_and_moves(
        &self,
        player: Option<&str>,
        time_class: Option<&str>,
        color: Option<&str>,
    ) -> Result<(usize, Vec<ReviewedBundle>)> {
        let conn = self.lock();
        let mut clauses: Vec<String> = Vec::new();
        let mut values: Vec<Value> = Vec::new();

        if let Some(pl) = player.map(str::trim).filter(|s| !s.is_empty()) {
            let handle = pl.to_ascii_lowercase();
            match color {
                Some("white") => {
                    clauses.push("LOWER(g.white_player) = ?".to_string());
                    values.push(Value::Text(handle));
                }
                Some("black") => {
                    clauses.push("LOWER(g.black_player) = ?".to_string());
                    values.push(Value::Text(handle));
                }
                _ => {
                    clauses.push("(LOWER(g.white_player) = ? OR LOWER(g.black_player) = ?)".to_string());
                    values.push(Value::Text(handle.clone()));
                    values.push(Value::Text(handle));
                }
            }
        }
        if let Some(tc) = time_class.map(str::trim).filter(|s| !s.is_empty() && *s != "all") {
            clauses.push("LOWER(COALESCE(g.time_class, '')) = ?".to_string());
            values.push(Value::Text(tc.to_ascii_lowercase()));
        }

        let where_sql = if clauses.is_empty() {
            String::new()
        } else {
            format!("WHERE {}", clauses.join(" AND "))
        };
        let total_sql = format!("SELECT COUNT(*) FROM games g {}", where_sql);
        let total_games: i64 = conn.query_row(&total_sql, params_from_iter(values.clone()), |r| r.get(0))?;

        let games_sql = format!(
            r#"
            SELECT
                g.*,
                r.id AS r_id,
                r.engine_name AS r_engine_name,
                r.depth AS r_depth,
                r.multipv AS r_multipv,
                r.book_ply AS r_book_ply,
                r.eco AS r_eco,
                r.opening_name AS r_opening_name,
                r.white_accuracy AS r_white_accuracy,
                r.black_accuracy AS r_black_accuracy,
                r.white_acpl AS r_white_acpl,
                r.black_acpl AS r_black_acpl,
                r.summary_json AS r_summary_json,
                r.deep_reviewed AS r_deep_reviewed,
                r.created_at AS r_created_at
            FROM games g
            INNER JOIN reviews r ON r.id = (
                SELECT r2.id FROM reviews r2 WHERE r2.game_id = g.id ORDER BY r2.id DESC LIMIT 1
            )
            {}
            ORDER BY COALESCE(g.played_at, g.created_at) DESC, g.id DESC
            "#,
            where_sql
        );

        let mut stmt = conn.prepare(&games_sql)?;
        let rows = stmt.query_map(params_from_iter(values), |row| {
            let game = row_to_game(row)?;
            let summary_json: String = row.get("r_summary_json")?;
            let summary: ReviewSummary = serde_json::from_str(&summary_json).unwrap_or_default();
            let review = GameReview {
                id: row.get("r_id")?,
                game_id: game.id,
                engine_name: row.get("r_engine_name")?,
                depth: row.get("r_depth")?,
                multipv: row.get("r_multipv")?,
                book_ply: row.get::<_, i64>("r_book_ply")? as usize,
                eco: row.get("r_eco")?,
                opening_name: row.get("r_opening_name")?,
                white_accuracy: row.get::<_, Option<f64>>("r_white_accuracy")?.unwrap_or(0.0),
                black_accuracy: row.get::<_, Option<f64>>("r_black_accuracy")?.unwrap_or(0.0),
                white_acpl: row.get::<_, Option<f64>>("r_white_acpl")?.unwrap_or(0.0),
                black_acpl: row.get::<_, Option<f64>>("r_black_acpl")?.unwrap_or(0.0),
                summary,
                deep_reviewed: row.get::<_, i32>("r_deep_reviewed")? != 0,
                created_at: row.get("r_created_at")?,
                moves: Vec::new(),
            };
            Ok((game, review))
        })?;

        let mut pairs = Vec::new();
        for item in rows {
            pairs.push(item?);
        }
        if pairs.is_empty() {
            return Ok((total_games as usize, Vec::new()));
        }

        let review_ids: Vec<i64> = pairs.iter().map(|(_, r)| r.id).collect();
        let mut moves_by_review: HashMap<i64, Vec<MoveReview>> = HashMap::new();
        for chunk in review_ids.chunks(400) {
            let ph = vec!["?"; chunk.len()].join(",");
            let sql = format!(
                "SELECT * FROM move_reviews WHERE review_id IN ({}) ORDER BY review_id ASC, ply ASC",
                ph
            );
            let mut mstmt = conn.prepare(&sql)?;
            let mrows = mstmt.query_map(
                params_from_iter(chunk.iter().map(|id| Value::Integer(*id))),
                |row| Ok((row.get::<_, i64>("review_id")?, row_to_move_review(row)?)),
            )?;
            for item in mrows {
                let (rid, mv) = item?;
                moves_by_review.entry(rid).or_default().push(mv);
            }
        }

        let bundles = pairs
            .into_iter()
            .map(|(game, mut review)| {
                review.moves = moves_by_review.remove(&review.id).unwrap_or_default();
                ReviewedBundle { game, review }
            })
            .collect();

        Ok((total_games as usize, bundles))
    }

    pub fn search_personal_position(
        &self,
        fen_key: &str,
        player: Option<&str>,
        limit_games: usize,
    ) -> Result<(u64, u64, u64, Vec<ExplorerMove>, Vec<ExplorerRecentGame>)> {
        let conn = self.lock();
        let mut clauses = vec!["m.fen_key = ?".to_string()];
        let mut values: Vec<Value> = vec![Value::Text(fen_key.to_string())];
        if let Some(pl) = player.map(str::trim).filter(|s| !s.is_empty()) {
            let handle = pl.to_ascii_lowercase();
            clauses.push("(LOWER(g.white_player) = ? OR LOWER(g.black_player) = ?)".to_string());
            values.push(Value::Text(handle.clone()));
            values.push(Value::Text(handle));
        }
        let where_sql = clauses.join(" AND ");

        let agg_sql = format!(
            r#"
            SELECT
                m.uci, m.san,
                COUNT(*) AS games,
                SUM(CASE WHEN g.result = '1-0' THEN 1 ELSE 0 END) AS white_wins,
                SUM(CASE WHEN g.result = '1/2-1/2' THEN 1 ELSE 0 END) AS draws,
                SUM(CASE WHEN g.result = '0-1' THEN 1 ELSE 0 END) AS black_wins,
                AVG(m.move_accuracy) AS avg_accuracy
            FROM move_reviews m
            INNER JOIN reviews r ON r.id = m.review_id
            INNER JOIN games g ON g.id = m.game_id
            WHERE {}
              AND r.id = (SELECT r2.id FROM reviews r2 WHERE r2.game_id = g.id ORDER BY r2.id DESC LIMIT 1)
            GROUP BY m.uci, m.san
            ORDER BY games DESC, avg_accuracy DESC
            "#,
            where_sql
        );
        let mut astmt = conn.prepare(&agg_sql)?;
        let mrows = astmt.query_map(params_from_iter(values.clone()), |row| {
            let w = row.get::<_, i64>("white_wins")? as u64;
            let d = row.get::<_, i64>("draws")? as u64;
            let b = row.get::<_, i64>("black_wins")? as u64;
            let avg_acc = row.get::<_, Option<f64>>("avg_accuracy")?.unwrap_or(0.0);
            Ok(ExplorerMove {
                uci: row.get("uci")?,
                san: row.get("san")?,
                white: w,
                draws: d,
                black: b,
                total: row.get::<_, i64>("games")? as u64,
                average_rating: None,
                avg_accuracy: Some((avg_acc * 10.0).round() / 10.0),
            })
        })?;
        let mut moves = Vec::new();
        let mut total_w = 0u64;
        let mut total_d = 0u64;
        let mut total_b = 0u64;
        for m in mrows {
            let mv = m?;
            total_w += mv.white;
            total_d += mv.draws;
            total_b += mv.black;
            moves.push(mv);
        }

        let recent_sql = format!(
            r#"
            SELECT g.id AS game_id, m.ply, m.san, g.white_player, g.black_player, g.result, g.played_at
            FROM move_reviews m
            INNER JOIN reviews r ON r.id = m.review_id
            INNER JOIN games g ON g.id = m.game_id
            WHERE {}
              AND r.id = (SELECT r2.id FROM reviews r2 WHERE r2.game_id = g.id ORDER BY r2.id DESC LIMIT 1)
            ORDER BY COALESCE(g.played_at, g.created_at) DESC, g.id DESC
            LIMIT ?
            "#,
            where_sql
        );
        let mut rvals = values;
        rvals.push(Value::Integer(limit_games.max(1) as i64));
        let mut rstmt = conn.prepare(&recent_sql)?;
        let grows = rstmt.query_map(params_from_iter(rvals), |row| {
            Ok(ExplorerRecentGame {
                game_id: row.get("game_id")?,
                ply: row.get::<_, i64>("ply")? as usize,
                san: row.get("san")?,
                white_player: row.get("white_player")?,
                black_player: row.get("black_player")?,
                result: row.get("result")?,
                played_at: row.get("played_at")?,
            })
        })?;
        let mut recent = Vec::new();
        for g in grows {
            recent.push(g?);
        }
        Ok((total_w, total_d, total_b, moves, recent))
    }

    pub fn save_deep_eval(&self, fen: &str, engine_name: &str, depth: u32, multipv: u32, lines: &[EngineLine]) -> Result<()> {
        let fk = normalize_fen_key(fen);
        let conn = self.lock();
        conn.execute(
            r#"
            INSERT INTO deep_evals (fen_key, engine_name, depth, multipv, lines_json, updated_at)
            VALUES (?, ?, ?, ?, ?, ?)
            ON CONFLICT(fen_key, depth, multipv) DO UPDATE SET
                engine_name = excluded.engine_name,
                lines_json = excluded.lines_json,
                updated_at = excluded.updated_at
            "#,
            params![fk, engine_name, depth, multipv, serde_json::to_string(lines)?, utc_now_iso()],
        )?;
        Ok(())
    }

    pub fn get_deep_eval(&self, fen: &str, min_depth: u32, multipv: usize) -> Result<Option<CachedEvalEntry>> {
        let fk = normalize_fen_key(fen);
        let conn = self.lock();
        let entry = conn
            .query_row(
                r#"
                SELECT fen_key, engine_name, depth, multipv, lines_json, updated_at
                FROM deep_evals
                WHERE fen_key = ? AND depth >= ? AND multipv >= ?
                ORDER BY depth DESC, multipv DESC
                LIMIT 1
                "#,
                params![fk, min_depth, multipv as u32],
                |r| {
                    let lines_json: String = r.get(4)?;
                    let mut lines: Vec<EngineLine> = serde_json::from_str(&lines_json).unwrap_or_default();
                    lines.truncate(multipv);
                    Ok(CachedEvalEntry {
                        fen_key: r.get(0)?,
                        engine_name: r.get(1)?,
                        depth: r.get(2)?,
                        nodes: lines.iter().map(|l| l.nodes).max().unwrap_or(0),
                        multipv: r.get(3)?,
                        lines,
                        updated_at: r.get(5)?,
                    })
                },
            )
            .optional()?;
        Ok(entry)
    }

    pub fn get_position_evals_batch(&self, fen_keys: &[String]) -> Result<HashMap<String, CachedEvalEntry>> {
        let mut unique: Vec<&str> = fen_keys.iter().map(String::as_str).filter(|s| !s.is_empty()).collect();
        unique.sort_unstable();
        unique.dedup();
        let mut out = HashMap::new();
        if unique.is_empty() {
            return Ok(out);
        }
        let conn = self.lock();
        for chunk in unique.chunks(400) {
            let ph = vec!["?"; chunk.len()].join(",");
            let sql = format!(
                "SELECT fen_key, engine_name, depth, nodes, multipv, lines_json, updated_at FROM position_evals WHERE fen_key IN ({})",
                ph
            );
            let mut stmt = conn.prepare(&sql)?;
            let rows = stmt.query_map(
                params_from_iter(chunk.iter().map(|s| Value::Text((*s).to_string()))),
                |r| {
                    let lines_json: String = r.get(5)?;
                    let lines: Vec<EngineLine> = serde_json::from_str(&lines_json).unwrap_or_default();
                    Ok(CachedEvalEntry {
                        fen_key: r.get(0)?,
                        engine_name: r.get(1)?,
                        depth: r.get(2)?,
                        nodes: r.get::<_, i64>(3)? as u64,
                        multipv: r.get(4)?,
                        lines,
                        updated_at: r.get(6)?,
                    })
                },
            )?;
            for item in rows {
                let entry = item?;
                out.insert(entry.fen_key.clone(), entry);
            }
        }
        Ok(out)
    }

    pub fn save_position_evals_batch(&self, entries: &[CachedEvalEntry]) -> Result<()> {
        if entries.is_empty() {
            return Ok(());
        }
        let mut dedup: HashMap<String, &CachedEvalEntry> = HashMap::new();
        for e in entries {
            if e.fen_key.is_empty() || e.lines.is_empty() {
                continue;
            }
            match dedup.get(&e.fen_key) {
                None => {
                    dedup.insert(e.fen_key.clone(), e);
                }
                Some(prev) => {
                    if should_replace_eval(prev.depth, prev.nodes, prev.multipv, e.depth, e.nodes, e.multipv) {
                        dedup.insert(e.fen_key.clone(), e);
                    }
                }
            }
        }
        if dedup.is_empty() {
            return Ok(());
        }

        let mut conn = self.lock();
        let tx = conn.transaction()?;
        let keys: Vec<String> = dedup.keys().cloned().collect();
        let mut existing: HashMap<String, (u32, u64, u32)> = HashMap::new();
        for chunk in keys.chunks(400) {
            let ph = vec!["?"; chunk.len()].join(",");
            let sql = format!("SELECT fen_key, depth, nodes, multipv FROM position_evals WHERE fen_key IN ({})", ph);
            let mut stmt = tx.prepare(&sql)?;
            let rows = stmt.query_map(
                params_from_iter(chunk.iter().map(|s| Value::Text(s.clone()))),
                |r| Ok((r.get::<_, String>(0)?, r.get::<_, u32>(1)?, r.get::<_, i64>(2)? as u64, r.get::<_, u32>(3)?)),
            )?;
            for item in rows {
                let (fk, d, n, m) = item?;
                existing.insert(fk, (d, n, m));
            }
        }

        let now = utc_now_iso();
        {
            let mut stmt = tx.prepare(
                r#"
                INSERT OR REPLACE INTO position_evals (
                    fen_key, engine_name, depth, nodes, multipv, lines_json, updated_at
                ) VALUES (?, ?, ?, ?, ?, ?, ?)
                "#,
            )?;
            for (fk, e) in dedup {
                if let Some((od, on, om)) = existing.get(&fk) {
                    if !should_replace_eval(*od, *on, *om, e.depth, e.nodes, e.multipv) {
                        continue;
                    }
                }
                stmt.execute(params![
                    fk,
                    e.engine_name,
                    e.depth,
                    e.nodes as i64,
                    e.multipv,
                    serde_json::to_string(&e.lines)?,
                    now,
                ])?;
            }
        }
        tx.commit()?;
        Ok(())
    }

    pub fn upsert_drill(&self, d: &DrillCandidate) -> Result<(DrillItem, bool)> {
        let conn = self.lock();
        if let Some(existing_id) = conn
            .query_row(
                "SELECT id FROM drills WHERE game_id = ? AND ply = ?",
                params![d.game_id, d.ply as i64],
                |r| r.get::<_, i64>(0),
            )
            .optional()?
        {
            drop(conn);
            let item = self.get_drill(existing_id)?.context("Drill missing")?;
            return Ok((item, false));
        }
        let now = utc_now_iso();
        conn.execute(
            r#"
            INSERT INTO drills (
                game_id, ply, fen, solution_uci, solution_pv_json, pv_gap_win,
                tactical_tags_json, due_at, player_color, played_uci, played_san,
                best_san, classification, headline, created_at
            ) VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)
            "#,
            params![
                d.game_id,
                d.ply as i64,
                d.fen,
                d.solution_uci,
                serde_json::to_string(&d.solution_pv)?,
                d.pv_gap_win,
                serde_json::to_string(&d.tactical_tags)?,
                now,
                d.player_color,
                d.played_uci,
                d.played_san,
                d.best_san,
                d.classification,
                d.headline,
                now,
            ],
        )?;
        let id = conn.last_insert_rowid();
        drop(conn);
        let item = self.get_drill(id)?.context("Inserted drill missing")?;
        Ok((item, true))
    }

    pub fn get_drill(&self, drill_id: i64) -> Result<Option<DrillItem>> {
        let conn = self.lock();
        conn.query_row(
            r#"
            SELECT d.*, g.white_player, g.black_player, g.opening_name, g.eco, g.played_at
            FROM drills d
            INNER JOIN games g ON g.id = d.game_id
            WHERE d.id = ?
            "#,
            params![drill_id],
            row_to_drill,
        )
        .optional()
        .map_err(Into::into)
    }

    pub fn list_drills(
        &self,
        player: Option<&str>,
        due_only: bool,
        tag: Option<&str>,
        color: Option<&str>,
        min_pv_gap: Option<f64>,
        limit: usize,
    ) -> Result<Vec<DrillItem>> {
        let conn = self.lock();
        let mut clauses: Vec<String> = Vec::new();
        let mut values: Vec<Value> = Vec::new();

        if let Some(pl) = player.map(str::trim).filter(|s| !s.is_empty()) {
            let h = pl.to_ascii_lowercase();
            clauses.push(
                "((d.player_color = 'white' AND LOWER(g.white_player) = ?) OR (d.player_color = 'black' AND LOWER(g.black_player) = ?) OR (d.player_color IS NULL AND (LOWER(g.white_player) = ? OR LOWER(g.black_player) = ?)))"
                    .to_string(),
            );
            for _ in 0..4 {
                values.push(Value::Text(h.clone()));
            }
        }
        if due_only {
            clauses.push("(d.due_at IS NULL OR d.due_at <= ?)".to_string());
            values.push(Value::Text(utc_now_iso()));
        }
        if let Some(t) = tag.map(str::trim).filter(|s| !s.is_empty() && *s != "all") {
            clauses.push("d.tactical_tags_json LIKE ?".to_string());
            values.push(Value::Text(format!("%\"{}\"%", t)));
        }
        if let Some(c) = color.filter(|c| *c == "white" || *c == "black") {
            clauses.push("d.player_color = ?".to_string());
            values.push(Value::Text(c.to_string()));
        }
        if let Some(g) = min_pv_gap {
            clauses.push("COALESCE(d.pv_gap_win, 0) >= ?".to_string());
            values.push(Value::Real(g));
        }

        let where_sql = if clauses.is_empty() {
            String::new()
        } else {
            format!("WHERE {}", clauses.join(" AND "))
        };
        values.push(Value::Integer(limit.max(1) as i64));
        let sql = format!(
            r#"
            SELECT d.*, g.white_player, g.black_player, g.opening_name, g.eco, g.played_at
            FROM drills d
            INNER JOIN games g ON g.id = d.game_id
            {}
            ORDER BY COALESCE(d.due_at, d.created_at) ASC, COALESCE(d.pv_gap_win, 0) DESC, d.id ASC
            LIMIT ?
            "#,
            where_sql
        );
        let mut stmt = conn.prepare(&sql)?;
        let rows = stmt.query_map(params_from_iter(values), row_to_drill)?;
        let mut out = Vec::new();
        for r in rows {
            out.push(r?);
        }
        Ok(out)
    }

    pub fn list_drill_tags(&self) -> Result<Vec<String>> {
        let conn = self.lock();
        let mut stmt = conn.prepare("SELECT tactical_tags_json FROM drills")?;
        let rows = stmt.query_map([], |r| r.get::<_, String>(0))?;
        let mut set = std::collections::BTreeSet::new();
        for r in rows {
            if let Ok(tags) = serde_json::from_str::<Vec<String>>(&r?) {
                for t in tags {
                    set.insert(t);
                }
            }
        }
        Ok(set.into_iter().collect())
    }

    pub fn record_drill_attempt(
        &self,
        drill_id: i64,
        solved: bool,
        elapsed_ms: u64,
        mode: &str,
        cycle_id: Option<i64>,
        srs: Option<&SrsUpdate>,
    ) -> Result<Option<DrillItem>> {
        let now = utc_now_iso();
        {
            let conn = self.lock();
            let exists: Option<i64> = conn
                .query_row("SELECT id FROM drills WHERE id = ?", params![drill_id], |r| r.get(0))
                .optional()?;
            if exists.is_none() {
                return Ok(None);
            }
            conn.execute(
                "INSERT INTO drill_attempts (drill_id, mode, cycle_id, solved, elapsed_ms, created_at) VALUES (?, ?, ?, ?, ?, ?)",
                params![drill_id, mode, cycle_id, if solved { 1i32 } else { 0i32 }, elapsed_ms as i64, now],
            )?;
            if let Some(u) = srs {
                conn.execute(
                    "UPDATE drills SET due_at = ?, interval_days = ?, ease_factor = ?, reps = ?, lapses = ?, last_reviewed_at = ? WHERE id = ?",
                    params![u.due_at, u.interval_days, u.ease_factor, u.reps, u.lapses, now, drill_id],
                )?;
            }
        }
        self.get_drill(drill_id)
    }

    pub fn create_woodpecker_cycle(
        &self,
        name: &str,
        drill_ids: &[i64],
        cycle_number: i32,
        theme_tag: Option<&str>,
        color_filter: Option<&str>,
        min_pv_gap: Option<f64>,
    ) -> Result<WoodpeckerCycle> {
        let now = utc_now_iso();
        let conn = self.lock();
        let clean_name = if name.trim().is_empty() { "Woodpecker Set" } else { name.trim() };
        conn.execute(
            r#"
            INSERT INTO woodpecker_cycles (
                name, cycle_number, drill_ids_json, current_index,
                solved_count, failed_count, total_elapsed_ms, status,
                theme_tag, color_filter, min_pv_gap, created_at
            ) VALUES (?, ?, ?, 0, 0, 0, 0, 'active', ?, ?, ?, ?)
            "#,
            params![
                clean_name,
                cycle_number,
                serde_json::to_string(drill_ids)?,
                theme_tag,
                color_filter,
                min_pv_gap,
                now,
            ],
        )?;
        let id = conn.last_insert_rowid();
        conn.query_row("SELECT * FROM woodpecker_cycles WHERE id = ?", params![id], row_to_cycle)
            .map_err(Into::into)
    }

    pub fn list_woodpecker_cycles(&self) -> Result<Vec<WoodpeckerCycle>> {
        let conn = self.lock();
        let mut stmt = conn.prepare("SELECT * FROM woodpecker_cycles ORDER BY id DESC")?;
        let rows = stmt.query_map([], row_to_cycle)?;
        let mut out = Vec::new();
        for r in rows {
            out.push(r?);
        }
        Ok(out)
    }

    pub fn get_woodpecker_cycle(&self, cycle_id: i64) -> Result<Option<WoodpeckerCycle>> {
        let conn = self.lock();
        conn.query_row(
            "SELECT * FROM woodpecker_cycles WHERE id = ?",
            params![cycle_id],
            row_to_cycle,
        )
        .optional()
        .map_err(Into::into)
    }

    pub fn get_woodpecker_drills(&self, cycle: &WoodpeckerCycle) -> Result<Vec<DrillItem>> {
        let mut out = Vec::new();
        for did in &cycle.drill_ids {
            if let Some(d) = self.get_drill(*did)? {
                out.push(d);
            }
        }
        Ok(out)
    }

    pub fn record_woodpecker_step(&self, cycle_id: i64, solved: bool, elapsed_ms: u64) -> Result<Option<WoodpeckerCycle>> {
        let Some(cycle) = self.get_woodpecker_cycle(cycle_id)? else {
            return Ok(None);
        };
        if cycle.status == "completed" {
            return Ok(Some(cycle));
        }
        let next_idx = cycle.current_index + 1;
        let solved_count = cycle.solved_count + usize::from(solved);
        let failed_count = cycle.failed_count + usize::from(!solved);
        let total_ms = cycle.total_elapsed_ms + elapsed_ms;
        let done = next_idx >= cycle.drill_ids.len();
        let status = if done { "completed" } else { "active" };
        let completed_at = if done { Some(utc_now_iso()) } else { None };
        {
            let conn = self.lock();
            conn.execute(
                r#"
                UPDATE woodpecker_cycles SET
                    current_index = ?, solved_count = ?, failed_count = ?,
                    total_elapsed_ms = ?, status = ?, completed_at = ?
                WHERE id = ?
                "#,
                params![
                    next_idx as i64,
                    solved_count as i64,
                    failed_count as i64,
                    total_ms as i64,
                    status,
                    completed_at,
                    cycle_id,
                ],
            )?;
        }
        self.get_woodpecker_cycle(cycle_id)
    }

    pub fn start_next_woodpecker_cycle(&self, cycle_id: i64) -> Result<Option<WoodpeckerCycle>> {
        let Some(prev) = self.get_woodpecker_cycle(cycle_id)? else {
            return Ok(None);
        };
        let next = self.create_woodpecker_cycle(
            &prev.name,
            &prev.drill_ids,
            prev.cycle_number + 1,
            prev.theme_tag.as_deref(),
            prev.color_filter.as_deref(),
            prev.min_pv_gap,
        )?;
        Ok(Some(next))
    }

    pub fn delete_woodpecker_cycle(&self, cycle_id: i64) -> Result<bool> {
        let conn = self.lock();
        let changed = conn.execute("DELETE FROM woodpecker_cycles WHERE id = ?", params![cycle_id])?;
        Ok(changed > 0)
    }

    pub fn list_repertoires(&self) -> Result<Vec<RepertoireSummary>> {
        let now = utc_now_iso();
        let conn = self.lock();
        let sql = r#"
            SELECT
                r.*,
                (SELECT COUNT(*) FROM repertoire_nodes n WHERE n.repertoire_id = r.id) AS node_count,
                (SELECT COUNT(*) FROM repertoire_nodes n WHERE n.repertoire_id = r.id AND (n.due_at IS NULL OR n.due_at <= ?)) AS due_count
            FROM repertoires r
            ORDER BY r.id DESC
        "#;
        let mut stmt = conn.prepare(sql)?;
        let rows = stmt.query_map(params![now], row_to_repertoire)?;
        let mut out = Vec::new();
        for r in rows {
            out.push(r?);
        }
        Ok(out)
    }

    pub fn create_repertoire(&self, name: &str, color: &str, root_fen: &str) -> Result<RepertoireSummary> {
        let norm_color = if color == "black" { "black" } else { "white" };
        let clean_name = if name.trim().is_empty() { "New Repertoire" } else { name.trim() };
        let now = utc_now_iso();
        let conn = self.lock();
        conn.execute(
            "INSERT INTO repertoires (name, color, root_fen, created_at) VALUES (?, ?, ?, ?)",
            params![clean_name, norm_color, root_fen, now],
        )?;
        let id = conn.last_insert_rowid();
        Ok(RepertoireSummary {
            id,
            name: clean_name.to_string(),
            color: norm_color.to_string(),
            root_fen: root_fen.to_string(),
            created_at: now,
            node_count: 0,
            due_count: 0,
        })
    }

    pub fn get_repertoire(&self, rep_id: i64) -> Result<Option<RepertoireSummary>> {
        let now = utc_now_iso();
        let conn = self.lock();
        conn.query_row(
            r#"
            SELECT
                r.*,
                (SELECT COUNT(*) FROM repertoire_nodes n WHERE n.repertoire_id = r.id) AS node_count,
                (SELECT COUNT(*) FROM repertoire_nodes n WHERE n.repertoire_id = r.id AND (n.due_at IS NULL OR n.due_at <= ?)) AS due_count
            FROM repertoires r
            WHERE r.id = ?
            "#,
            params![now, rep_id],
            row_to_repertoire,
        )
        .optional()
        .map_err(Into::into)
    }

    pub fn delete_repertoire(&self, rep_id: i64) -> Result<bool> {
        let conn = self.lock();
        let changed = conn.execute("DELETE FROM repertoires WHERE id = ?", params![rep_id])?;
        Ok(changed > 0)
    }

    pub fn upsert_repertoire_node(
        &self,
        repertoire_id: i64,
        fen: &str,
        move_uci: &str,
        move_san: &str,
        next_fen: &str,
        comment: &str,
    ) -> Result<(RepertoireNode, bool)> {
        let fk = normalize_fen_key(fen);
        let now = utc_now_iso();
        let conn = self.lock();
        let existing = conn
            .query_row(
                "SELECT * FROM repertoire_nodes WHERE repertoire_id = ? AND fen_key = ? AND move_uci = ?",
                params![repertoire_id, fk, move_uci],
                row_to_rep_node,
            )
            .optional()?;
        if let Some(node) = existing {
            if !comment.is_empty() && comment != node.comment {
                conn.execute(
                    "UPDATE repertoire_nodes SET comment = ? WHERE id = ?",
                    params![comment, node.id],
                )?;
                let updated = conn.query_row(
                    "SELECT * FROM repertoire_nodes WHERE id = ?",
                    params![node.id],
                    row_to_rep_node,
                )?;
                return Ok((updated, false));
            }
            return Ok((node, false));
        }
        conn.execute(
            r#"
            INSERT INTO repertoire_nodes (
                repertoire_id, fen_key, fen, move_uci, move_san,
                next_fen, comment, due_at, created_at
            ) VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?)
            "#,
            params![repertoire_id, fk, fen, move_uci, move_san, next_fen, comment, now, now],
        )?;
        let id = conn.last_insert_rowid();
        let saved = conn.query_row("SELECT * FROM repertoire_nodes WHERE id = ?", params![id], row_to_rep_node)?;
        Ok((saved, true))
    }

    pub fn upsert_repertoire_nodes_batch(
        &self,
        repertoire_id: i64,
        items: &[(String, String, String, String, String)],
    ) -> Result<usize> {
        if items.is_empty() {
            return Ok(0);
        }
        let now = utc_now_iso();
        let mut conn = self.lock();
        let tx = conn.transaction()?;
        let mut added = 0usize;
        for (fen, move_uci, move_san, next_fen, comment) in items {
            let fk = normalize_fen_key(fen);
            let existing: Option<(i64, String)> = tx
                .query_row(
                    "SELECT id, comment FROM repertoire_nodes WHERE repertoire_id = ? AND fen_key = ? AND move_uci = ?",
                    params![repertoire_id, fk, move_uci],
                    |r| Ok((r.get(0)?, r.get(1)?)),
                )
                .optional()?;
            if let Some((id, old_comment)) = existing {
                if !comment.is_empty() && comment != &old_comment {
                    tx.execute(
                        "UPDATE repertoire_nodes SET comment = ? WHERE id = ?",
                        params![comment, id],
                    )?;
                }
            } else {
                tx.execute(
                    r#"
                    INSERT INTO repertoire_nodes (
                        repertoire_id, fen_key, fen, move_uci, move_san,
                        next_fen, comment, due_at, created_at
                    ) VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?)
                    "#,
                    params![repertoire_id, fk, fen, move_uci, move_san, next_fen, comment, now, now],
                )?;
                added += 1;
            }
        }
        tx.commit()?;
        Ok(added)
    }

    pub fn list_repertoire_nodes(&self, rep_id: i64, fen_key: Option<&str>) -> Result<Vec<RepertoireNode>> {
        let conn = self.lock();
        let mut out = Vec::new();
        if let Some(fk) = fen_key {
            let mut stmt = conn.prepare(
                "SELECT * FROM repertoire_nodes WHERE repertoire_id = ? AND fen_key = ? ORDER BY id ASC",
            )?;
            let rows = stmt.query_map(params![rep_id, fk], row_to_rep_node)?;
            for r in rows {
                out.push(r?);
            }
        } else {
            let mut stmt = conn.prepare("SELECT * FROM repertoire_nodes WHERE repertoire_id = ? ORDER BY id ASC")?;
            let rows = stmt.query_map(params![rep_id], row_to_rep_node)?;
            for r in rows {
                out.push(r?);
            }
        }
        Ok(out)
    }

    pub fn delete_repertoire_node(&self, rep_id: i64, node_id: i64) -> Result<bool> {
        let conn = self.lock();
        let changed = conn.execute(
            "DELETE FROM repertoire_nodes WHERE repertoire_id = ? AND id = ?",
            params![rep_id, node_id],
        )?;
        Ok(changed > 0)
    }

    pub fn list_due_repertoire_nodes(&self, rep_id: i64, limit: usize) -> Result<Vec<RepertoireNode>> {
        let now = utc_now_iso();
        let conn = self.lock();
        let mut stmt = conn.prepare(
            r#"
            SELECT * FROM repertoire_nodes
            WHERE repertoire_id = ? AND (due_at IS NULL OR due_at <= ?)
            ORDER BY COALESCE(due_at, created_at) ASC, id ASC
            LIMIT ?
            "#,
        )?;
        let rows = stmt.query_map(params![rep_id, now, limit as i64], row_to_rep_node)?;
        let mut out = Vec::new();
        for r in rows {
            out.push(r?);
        }
        Ok(out)
    }

    pub fn update_repertoire_node_srs(&self, node_id: i64, srs: &SrsUpdate) -> Result<Option<RepertoireNode>> {
        let now = utc_now_iso();
        let conn = self.lock();
        conn.execute(
            r#"
            UPDATE repertoire_nodes SET
                due_at = ?, interval_days = ?, ease_factor = ?,
                reps = ?, lapses = ?, last_reviewed_at = ?
            WHERE id = ?
            "#,
            params![srs.due_at, srs.interval_days, srs.ease_factor, srs.reps, srs.lapses, now, node_id],
        )?;
        conn.query_row("SELECT * FROM repertoire_nodes WHERE id = ?", params![node_id], row_to_rep_node)
            .optional()
            .map_err(Into::into)
    }

    pub fn get_activity_summary(&self) -> Result<ActivitySummary> {
        let today: NaiveDate = Utc::now().date_naive();
        let now_iso = utc_now_iso();
        let conn = self.lock();
        let mut active_dates = std::collections::HashSet::new();
        for sql in [
            "SELECT DISTINCT SUBSTR(created_at, 1, 10) FROM reviews",
            "SELECT DISTINCT SUBSTR(created_at, 1, 10) FROM drill_attempts",
            "SELECT DISTINCT SUBSTR(last_reviewed_at, 1, 10) FROM repertoire_nodes WHERE last_reviewed_at IS NOT NULL",
        ] {
            let mut stmt = conn.prepare(sql)?;
            let rows = stmt.query_map([], |r| r.get::<_, Option<String>>(0))?;
            for item in rows {
                if let Some(d) = item? {
                    active_dates.insert(d);
                }
            }
        }

        let due_drills: i64 = conn.query_row(
            "SELECT COUNT(*) FROM drills WHERE due_at IS NULL OR due_at <= ?",
            params![now_iso],
            |r| r.get(0),
        )?;
        let due_rep: i64 = conn.query_row(
            "SELECT COUNT(*) FROM repertoire_nodes WHERE due_at IS NULL OR due_at <= ?",
            params![now_iso],
            |r| r.get(0),
        )?;

        let mut cursor = today;
        let yesterday = today - TimeDelta::days(1);
        if !active_dates.contains(&cursor.to_string()) && active_dates.contains(&yesterday.to_string()) {
            cursor = yesterday;
        }
        let mut streak = 0usize;
        while active_dates.contains(&cursor.to_string()) {
            streak += 1;
            cursor -= TimeDelta::days(1);
        }

        let mut days = Vec::with_capacity(7);
        for offset in (0..7).rev() {
            let day = today - TimeDelta::days(offset);
            let iso = day.to_string();
            let label = day.format("%a").to_string().chars().next().unwrap_or('?').to_string();
            days.push(ActivityDay {
                active: active_dates.contains(&iso),
                date: iso,
                label,
            });
        }

        Ok(ActivitySummary {
            streak,
            days,
            due_drills: due_drills as usize,
            due_repertoire_nodes: due_rep as usize,
        })
    }

    pub fn get_settings(&self) -> Result<HashMap<String, serde_json::Value>> {
        let conn = self.lock();
        let mut stmt = conn.prepare("SELECT key, value_json FROM settings")?;
        let rows = stmt.query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)))?;
        let mut map = HashMap::new();
        for item in rows {
            let (k, v) = item?;
            if let Ok(parsed) = serde_json::from_str(&v) {
                map.insert(k, parsed);
            }
        }
        Ok(map)
    }

    pub fn update_settings(&self, updates: &HashMap<String, serde_json::Value>) -> Result<()> {
        let now = utc_now_iso();
        let mut conn = self.lock();
        let tx = conn.transaction()?;
        {
            let mut stmt = tx.prepare(
                r#"
                INSERT INTO settings (key, value_json, updated_at)
                VALUES (?, ?, ?)
                ON CONFLICT(key) DO UPDATE SET
                    value_json = excluded.value_json,
                    updated_at = excluded.updated_at
                "#,
            )?;
            for (k, v) in updates {
                stmt.execute(params![k, serde_json::to_string(v)?, now])?;
            }
        }
        tx.commit()?;
        Ok(())
    }

    pub fn get_opening_favorites(&self) -> Result<Vec<String>> {
        let map = self.get_settings()?;
        let Some(val) = map.get("opening_library_favorites") else {
            return Ok(Vec::new());
        };
        Ok(val
            .as_array()
            .map(|arr| {
                arr.iter()
                    .filter_map(|v| v.as_str().map(str::to_string))
                    .collect()
            })
            .unwrap_or_default())
    }

    pub fn set_opening_favorites(&self, keys: &[String]) -> Result<()> {
        let mut updates = HashMap::new();
        updates.insert(
            "opening_library_favorites".to_string(),
            serde_json::json!(keys),
        );
        self.update_settings(&updates)
    }

    pub fn list_lesson_progress(&self) -> Result<HashMap<String, LessonProgress>> {
        let conn = self.lock();
        let mut stmt = conn.prepare(
            "SELECT lesson_id, completed_steps, total_steps, completed, best_accuracy, updated_at FROM academy_lesson_progress",
        )?;
        let rows = stmt.query_map([], |r| {
            Ok(LessonProgress {
                lesson_id: r.get(0)?,
                completed_steps: r.get::<_, i64>(1)? as usize,
                total_steps: r.get::<_, i64>(2)? as usize,
                completed: r.get::<_, i64>(3)? != 0,
                best_accuracy: r.get(4)?,
                updated_at: r.get(5)?,
            })
        })?;
        let mut out = HashMap::new();
        for item in rows {
            let p = item?;
            out.insert(p.lesson_id.clone(), p);
        }
        Ok(out)
    }

    pub fn upsert_lesson_progress(&self, p: &LessonProgress) -> Result<()> {
        let now = utc_now_iso();
        let conn = self.lock();
        conn.execute(
            r#"
            INSERT INTO academy_lesson_progress (
                lesson_id, completed_steps, total_steps, completed, best_accuracy, updated_at
            ) VALUES (?, ?, ?, ?, ?, ?)
            ON CONFLICT(lesson_id) DO UPDATE SET
                completed_steps = MAX(completed_steps, excluded.completed_steps),
                total_steps = excluded.total_steps,
                completed = MAX(completed, excluded.completed),
                best_accuracy = MAX(best_accuracy, excluded.best_accuracy),
                updated_at = excluded.updated_at
            "#,
            params![
                p.lesson_id,
                p.completed_steps as i64,
                p.total_steps as i64,
                if p.completed { 1i64 } else { 0i64 },
                p.best_accuracy,
                now
            ],
        )?;
        Ok(())
    }

    pub fn list_opening_srs(&self, course_id: &str) -> Result<HashMap<String, OpeningSrsState>> {
        let conn = self.lock();
        let mut stmt = conn.prepare(
            "SELECT course_id, node_key, reps, interval_days, ease_factor, lapses, due_at, last_reviewed_at FROM academy_opening_srs WHERE course_id = ?",
        )?;
        let rows = stmt.query_map(params![course_id], |r| {
            Ok(OpeningSrsState {
                course_id: r.get(0)?,
                node_key: r.get(1)?,
                reps: r.get(2)?,
                interval_days: r.get(3)?,
                ease_factor: r.get(4)?,
                lapses: r.get(5)?,
                due_at: r.get(6)?,
                last_reviewed_at: r.get(7)?,
            })
        })?;
        let mut out = HashMap::new();
        for item in rows {
            let s = item?;
            out.insert(s.node_key.clone(), s);
        }
        Ok(out)
    }

    pub fn upsert_opening_srs(&self, s: &OpeningSrsState) -> Result<()> {
        let now = utc_now_iso();
        let conn = self.lock();
        conn.execute(
            r#"
            INSERT INTO academy_opening_srs (
                course_id, node_key, reps, interval_days, ease_factor, lapses, due_at, last_reviewed_at
            ) VALUES (?, ?, ?, ?, ?, ?, ?, ?)
            ON CONFLICT(course_id, node_key) DO UPDATE SET
                reps = excluded.reps,
                interval_days = excluded.interval_days,
                ease_factor = excluded.ease_factor,
                lapses = excluded.lapses,
                due_at = excluded.due_at,
                last_reviewed_at = excluded.last_reviewed_at
            "#,
            params![
                s.course_id,
                s.node_key,
                s.reps,
                s.interval_days,
                s.ease_factor,
                s.lapses,
                s.due_at,
                s.last_reviewed_at.as_deref().unwrap_or(&now)
            ],
        )?;
        Ok(())
    }

    pub fn count_all_due_opening_srs(&self, course_keys: &[(String, Vec<String>)]) -> Result<usize> {
        let now = utc_now_iso();
        let mut due_total = 0usize;
        for (cid, keys) in course_keys {
            let map = self.list_opening_srs(cid)?;
            for k in keys {
                match map.get(k) {
                    None => due_total += 1,
                    Some(st) => {
                        let is_due = st
                            .due_at
                            .as_deref()
                            .map(|d| d <= now.as_str())
                            .unwrap_or(true);
                        if is_due {
                            due_total += 1;
                        }
                    }
                }
            }
        }
        Ok(due_total)
    }

    pub fn list_master_progress(&self) -> Result<HashMap<String, MasterGameProgress>> {
        let conn = self.lock();
        let mut stmt = conn.prepare(
            "SELECT game_id, best_score, max_score, checkpoints_done, completed, updated_at FROM academy_master_progress",
        )?;
        let rows = stmt.query_map([], |r| {
            Ok(MasterGameProgress {
                game_id: r.get(0)?,
                best_score: r.get::<_, i64>(1)? as u32,
                max_score: r.get::<_, i64>(2)? as u32,
                checkpoints_done: r.get::<_, i64>(3)? as usize,
                completed: r.get::<_, i64>(4)? != 0,
                updated_at: r.get(5)?,
            })
        })?;
        let mut out = HashMap::new();
        for item in rows {
            let p = item?;
            out.insert(p.game_id.clone(), p);
        }
        Ok(out)
    }

    pub fn upsert_master_progress(&self, p: &MasterGameProgress) -> Result<()> {
        let now = utc_now_iso();
        let conn = self.lock();
        conn.execute(
            r#"
            INSERT INTO academy_master_progress (
                game_id, best_score, max_score, checkpoints_done, completed, updated_at
            ) VALUES (?, ?, ?, ?, ?, ?)
            ON CONFLICT(game_id) DO UPDATE SET
                best_score = MAX(best_score, excluded.best_score),
                max_score = excluded.max_score,
                checkpoints_done = MAX(checkpoints_done, excluded.checkpoints_done),
                completed = MAX(completed, excluded.completed),
                updated_at = excluded.updated_at
            "#,
            params![
                p.game_id,
                p.best_score as i64,
                p.max_score as i64,
                p.checkpoints_done as i64,
                if p.completed { 1i64 } else { 0i64 },
                now
            ],
        )?;
        Ok(())
    }

    pub fn list_endgame_progress(&self) -> Result<HashMap<String, EndgameProgress>> {
        let conn = self.lock();
        let mut stmt = conn.prepare(
            "SELECT drill_id, attempts, solved, best_moves, last_result, updated_at FROM academy_endgame_progress",
        )?;
        let rows = stmt.query_map([], |r| {
            Ok(EndgameProgress {
                drill_id: r.get(0)?,
                attempts: r.get::<_, i64>(1)? as usize,
                solved: r.get::<_, i64>(2)? as usize,
                best_moves: r.get(3)?,
                last_result: r.get(4)?,
                updated_at: r.get(5)?,
            })
        })?;
        let mut out = HashMap::new();
        for item in rows {
            let p = item?;
            out.insert(p.drill_id.clone(), p);
        }
        Ok(out)
    }

    pub fn record_endgame_result(
        &self,
        drill_id: &str,
        solved: bool,
        moves: i32,
        last_result: &str,
    ) -> Result<EndgameProgress> {
        let now = utc_now_iso();
        let conn = self.lock();
        let existing: Option<(i64, i64, Option<i32>)> = conn
            .query_row(
                "SELECT attempts, solved, best_moves FROM academy_endgame_progress WHERE drill_id = ?",
                params![drill_id],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
            )
            .optional()?;
        let (attempts, solved_cnt, best_moves) = match existing {
            Some((a, s, bm)) => {
                let next_bm = if solved {
                    Some(match bm {
                        Some(prev) => prev.min(moves),
                        None => moves,
                    })
                } else {
                    bm
                };
                (a + 1, s + if solved { 1 } else { 0 }, next_bm)
            }
            None => (1, if solved { 1 } else { 0 }, if solved { Some(moves) } else { None }),
        };
        conn.execute(
            r#"
            INSERT INTO academy_endgame_progress (drill_id, attempts, solved, best_moves, last_result, updated_at)
            VALUES (?, ?, ?, ?, ?, ?)
            ON CONFLICT(drill_id) DO UPDATE SET
                attempts = excluded.attempts,
                solved = excluded.solved,
                best_moves = excluded.best_moves,
                last_result = excluded.last_result,
                updated_at = excluded.updated_at
            "#,
            params![drill_id, attempts, solved_cnt, best_moves, last_result, now],
        )?;
        Ok(EndgameProgress {
            drill_id: drill_id.to_string(),
            attempts: attempts as usize,
            solved: solved_cnt as usize,
            best_moves,
            last_result: last_result.to_string(),
            updated_at: now,
        })
    }

    pub fn list_tactics_stats(&self) -> Result<HashMap<String, TacticsPuzzleStat>> {
        let conn = self.lock();
        let mut stmt = conn.prepare(
            "SELECT puzzle_id, attempts, solved, best_ms, last_attempt_at FROM academy_tactics_stats",
        )?;
        let rows = stmt.query_map([], |r| {
            Ok(TacticsPuzzleStat {
                puzzle_id: r.get(0)?,
                attempts: r.get::<_, i64>(1)? as usize,
                solved: r.get::<_, i64>(2)? as usize,
                best_ms: r.get::<_, Option<i64>>(3)?.map(|v| v as u64),
                last_attempt_at: r.get(4)?,
            })
        })?;
        let mut out = HashMap::new();
        for item in rows {
            let s = item?;
            out.insert(s.puzzle_id.clone(), s);
        }
        Ok(out)
    }

    pub fn record_tactics_attempt(
        &self,
        puzzle_id: &str,
        solved: bool,
        elapsed_ms: u64,
    ) -> Result<TacticsPuzzleStat> {
        let now = utc_now_iso();
        let conn = self.lock();
        let existing: Option<(i64, i64, Option<i64>)> = conn
            .query_row(
                "SELECT attempts, solved, best_ms FROM academy_tactics_stats WHERE puzzle_id = ?",
                params![puzzle_id],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
            )
            .optional()?;
        let (attempts, solved_cnt, best_ms) = match existing {
            Some((a, s, bm)) => {
                let next_bm = if solved {
                    Some(match bm {
                        Some(prev) => prev.min(elapsed_ms as i64),
                        None => elapsed_ms as i64,
                    })
                } else {
                    bm
                };
                (a + 1, s + if solved { 1 } else { 0 }, next_bm)
            }
            None => (
                1,
                if solved { 1 } else { 0 },
                if solved { Some(elapsed_ms as i64) } else { None },
            ),
        };
        conn.execute(
            r#"
            INSERT INTO academy_tactics_stats (puzzle_id, attempts, solved, best_ms, last_attempt_at)
            VALUES (?, ?, ?, ?, ?)
            ON CONFLICT(puzzle_id) DO UPDATE SET
                attempts = excluded.attempts,
                solved = excluded.solved,
                best_ms = excluded.best_ms,
                last_attempt_at = excluded.last_attempt_at
            "#,
            params![puzzle_id, attempts, solved_cnt, best_ms, now],
        )?;
        Ok(TacticsPuzzleStat {
            puzzle_id: puzzle_id.to_string(),
            attempts: attempts as usize,
            solved: solved_cnt as usize,
            best_ms: best_ms.map(|v| v as u64),
            last_attempt_at: now,
        })
    }

    pub fn get_academy_tactics_rating(&self) -> Result<i32> {
        let map = self.get_settings()?;
        Ok(map
            .get("academy_tactics_rating")
            .and_then(|v| v.as_i64())
            .map(|v| v as i32)
            .unwrap_or(1200))
    }

    pub fn set_academy_tactics_rating(&self, rating: i32) -> Result<()> {
        let mut updates = HashMap::new();
        updates.insert(
            "academy_tactics_rating".to_string(),
            serde_json::json!(rating.clamp(600, 2600)),
        );
        self.update_settings(&updates)
    }

    pub fn save_timed_drill_run(
        &self,
        motif: &str,
        duration_sec: u32,
        solved: usize,
        failed: usize,
        rating_after: i32,
    ) -> Result<TimedDrillRun> {
        let now = utc_now_iso();
        let conn = self.lock();
        conn.execute(
            "INSERT INTO academy_timed_runs (motif, duration_sec, solved, failed, rating_after, created_at) VALUES (?, ?, ?, ?, ?, ?)",
            params![motif, duration_sec as i64, solved as i64, failed as i64, rating_after, now],
        )?;
        let id = conn.last_insert_rowid();
        Ok(TimedDrillRun {
            id,
            motif: motif.to_string(),
            duration_sec,
            solved,
            failed,
            rating_after,
            created_at: now,
        })
    }

    pub fn list_timed_drill_runs(&self, limit: usize) -> Result<Vec<TimedDrillRun>> {
        let conn = self.lock();
        let mut stmt = conn.prepare(
            "SELECT id, motif, duration_sec, solved, failed, rating_after, created_at FROM academy_timed_runs ORDER BY id DESC LIMIT ?",
        )?;
        let rows = stmt.query_map(params![limit as i64], |r| {
            Ok(TimedDrillRun {
                id: r.get(0)?,
                motif: r.get(1)?,
                duration_sec: r.get::<_, i64>(2)? as u32,
                solved: r.get::<_, i64>(3)? as usize,
                failed: r.get::<_, i64>(4)? as usize,
                rating_after: r.get(5)?,
                created_at: r.get(6)?,
            })
        })?;
        let mut out = Vec::new();
        for item in rows {
            out.push(item?);
        }
        Ok(out)
    }
}

fn migrate_columns(conn: &Connection) -> Result<()> {
    let tables = [
        (
            "drills",
            &[
                ("player_color", "TEXT"),
                ("played_uci", "TEXT"),
                ("played_san", "TEXT"),
                ("best_san", "TEXT"),
                ("classification", "TEXT"),
                ("headline", "TEXT"),
                ("last_reviewed_at", "TEXT"),
            ][..],
        ),
        ("move_reviews", &[("fen_key", "TEXT")][..]),
        (
            "woodpecker_cycles",
            &[
                ("theme_tag", "TEXT"),
                ("color_filter", "TEXT"),
                ("min_pv_gap", "REAL"),
            ][..],
        ),
    ];
    for (table, cols) in tables {
        let mut stmt = conn.prepare(&format!("PRAGMA table_info({})", table))?;
        let existing: std::collections::HashSet<String> = stmt
            .query_map([], |r| r.get::<_, String>(1))?
            .filter_map(Result::ok)
            .collect();
        for (col, spec) in cols {
            if !existing.contains(*col) {
                conn.execute(&format!("ALTER TABLE {} ADD COLUMN {} {}", table, col, spec), [])?;
            }
        }
    }
    Ok(())
}

fn backfill_move_fen_keys(conn: &Connection) -> Result<()> {
    let mut stmt = conn.prepare("SELECT id, fen_before FROM move_reviews WHERE fen_key IS NULL OR fen_key = ''")?;
    let rows: Vec<(i64, String)> = stmt
        .query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?
        .filter_map(Result::ok)
        .collect();
    if rows.is_empty() {
        return Ok(());
    }
    let mut upd = conn.prepare("UPDATE move_reviews SET fen_key = ? WHERE id = ?")?;
    for (id, fen) in rows {
        upd.execute(params![normalize_fen_key(&fen), id])?;
    }
    Ok(())
}

fn row_to_game(row: &Row<'_>) -> rusqlite::Result<GameRecord> {
    Ok(GameRecord {
        id: row.get("id")?,
        source: row.get("source")?,
        external_id: row.get("external_id")?,
        pgn_hash: row.get("pgn_hash")?,
        url: row.get("url")?,
        played_at: row.get("played_at")?,
        white_player: row.get("white_player")?,
        black_player: row.get("black_player")?,
        white_elo: row.get("white_elo")?,
        black_elo: row.get("black_elo")?,
        result: row.get("result")?,
        termination: row.get("termination")?,
        time_control: row.get("time_control")?,
        time_class: row.get("time_class")?,
        rated: row.get::<_, i32>("rated")? != 0,
        eco: row.get("eco")?,
        opening_name: row.get("opening_name")?,
        pgn: row.get("pgn")?,
        ply_count: row.get::<_, i64>("ply_count")? as usize,
        created_at: row.get("created_at")?,
        review_id: None,
        review_depth: None,
        white_accuracy: None,
        black_accuracy: None,
        white_acpl: None,
        black_acpl: None,
        deep_reviewed: false,
    })
}

fn row_to_game_joined(row: &Row<'_>) -> rusqlite::Result<GameRecord> {
    let mut g = row_to_game(row)?;
    g.review_id = row.get("review_id")?;
    g.review_depth = row.get("review_depth")?;
    g.white_accuracy = row.get("white_accuracy")?;
    g.black_accuracy = row.get("black_accuracy")?;
    g.white_acpl = row.get("white_acpl")?;
    g.black_acpl = row.get("black_acpl")?;
    g.deep_reviewed = row.get::<_, Option<i32>>("deep_reviewed")?.unwrap_or(0) != 0;
    Ok(g)
}

fn row_to_review(row: &Row<'_>) -> rusqlite::Result<GameReview> {
    let summary_json: String = row.get("summary_json")?;
    let summary: ReviewSummary = serde_json::from_str(&summary_json).unwrap_or_default();
    Ok(GameReview {
        id: row.get("id")?,
        game_id: row.get("game_id")?,
        engine_name: row.get("engine_name")?,
        depth: row.get("depth")?,
        multipv: row.get("multipv")?,
        book_ply: row.get::<_, i64>("book_ply")? as usize,
        eco: row.get("eco")?,
        opening_name: row.get("opening_name")?,
        white_accuracy: row.get::<_, Option<f64>>("white_accuracy")?.unwrap_or(0.0),
        black_accuracy: row.get::<_, Option<f64>>("black_accuracy")?.unwrap_or(0.0),
        white_acpl: row.get::<_, Option<f64>>("white_acpl")?.unwrap_or(0.0),
        black_acpl: row.get::<_, Option<f64>>("black_acpl")?.unwrap_or(0.0),
        summary,
        deep_reviewed: row.get::<_, i32>("deep_reviewed")? != 0,
        created_at: row.get("created_at")?,
        moves: Vec::new(),
    })
}

fn row_to_move_review(row: &Row<'_>) -> rusqlite::Result<MoveReview> {
    let best_pv_json: String = row.get("best_pv_json")?;
    let played_pv_json: String = row.get("played_pv_json")?;
    let tags_json: String = row.get("tactical_tags_json")?;
    Ok(MoveReview {
        ply: row.get::<_, i64>("ply")? as usize,
        move_number: row.get::<_, i64>("move_number")? as usize,
        color: row.get("color")?,
        san: row.get("san")?,
        uci: row.get("uci")?,
        fen_before: row.get("fen_before")?,
        fen_after: row.get("fen_after")?,
        fen_key: row.get("fen_key")?,
        clock_seconds: row.get("clock_seconds")?,
        time_spent_seconds: row.get("time_spent_seconds")?,
        eval_before_cp: row.get("eval_before_cp")?,
        mate_before: row.get("mate_before")?,
        eval_after_cp: row.get("eval_after_cp")?,
        mate_after: row.get("mate_after")?,
        win_pct_before: row.get("win_pct_before")?,
        win_pct_after: row.get("win_pct_after")?,
        win_loss: row.get("win_loss")?,
        move_accuracy: row.get("move_accuracy")?,
        best_uci: row.get("best_uci")?,
        best_san: row.get("best_san")?,
        second_best_uci: row.get("second_best_uci")?,
        second_best_win_pct: row.get("second_best_win_pct")?,
        best_pv: serde_json::from_str(&best_pv_json).unwrap_or_default(),
        played_pv: serde_json::from_str(&played_pv_json).unwrap_or_default(),
        classification: row.get("classification")?,
        headline: row.get("headline")?,
        explanation: row.get("explanation")?,
        tactical_tags: serde_json::from_str(&tags_json).unwrap_or_default(),
        analyzed_depth: row.get("analyzed_depth")?,
    })
}

fn row_to_drill(row: &Row<'_>) -> rusqlite::Result<DrillItem> {
    let pv_json: String = row.get("solution_pv_json")?;
    let tags_json: String = row.get("tactical_tags_json")?;
    Ok(DrillItem {
        id: row.get("id")?,
        game_id: row.get("game_id")?,
        ply: row.get::<_, i64>("ply")? as usize,
        fen: row.get("fen")?,
        solution_uci: row.get("solution_uci")?,
        solution_pv: serde_json::from_str(&pv_json).unwrap_or_default(),
        pv_gap_win: row.get("pv_gap_win")?,
        tactical_tags: serde_json::from_str(&tags_json).unwrap_or_default(),
        due_at: row.get("due_at")?,
        interval_days: row.get("interval_days")?,
        ease_factor: row.get("ease_factor")?,
        reps: row.get("reps")?,
        lapses: row.get("lapses")?,
        player_color: row.get("player_color")?,
        played_uci: row.get("played_uci")?,
        played_san: row.get("played_san")?,
        best_san: row.get("best_san")?,
        classification: row.get("classification")?,
        headline: row.get("headline")?,
        last_reviewed_at: row.get("last_reviewed_at")?,
        created_at: row.get("created_at")?,
        white_player: row.get("white_player")?,
        black_player: row.get("black_player")?,
        opening_name: row.get("opening_name")?,
        eco: row.get("eco")?,
        played_at: row.get("played_at")?,
    })
}

fn row_to_cycle(row: &Row<'_>) -> rusqlite::Result<WoodpeckerCycle> {
    let ids_json: String = row.get("drill_ids_json")?;
    Ok(WoodpeckerCycle {
        id: row.get("id")?,
        name: row.get("name")?,
        cycle_number: row.get("cycle_number")?,
        drill_ids: serde_json::from_str(&ids_json).unwrap_or_default(),
        current_index: row.get::<_, i64>("current_index")? as usize,
        solved_count: row.get::<_, i64>("solved_count")? as usize,
        failed_count: row.get::<_, i64>("failed_count")? as usize,
        total_elapsed_ms: row.get::<_, i64>("total_elapsed_ms")? as u64,
        status: row.get("status")?,
        theme_tag: row.get("theme_tag")?,
        color_filter: row.get("color_filter")?,
        min_pv_gap: row.get("min_pv_gap")?,
        created_at: row.get("created_at")?,
        completed_at: row.get("completed_at")?,
    })
}

fn row_to_repertoire(row: &Row<'_>) -> rusqlite::Result<RepertoireSummary> {
    Ok(RepertoireSummary {
        id: row.get("id")?,
        name: row.get("name")?,
        color: row.get("color")?,
        root_fen: row.get("root_fen")?,
        created_at: row.get("created_at")?,
        node_count: row.get::<_, i64>("node_count")? as usize,
        due_count: row.get::<_, i64>("due_count")? as usize,
    })
}

fn row_to_rep_node(row: &Row<'_>) -> rusqlite::Result<RepertoireNode> {
    Ok(RepertoireNode {
        id: row.get("id")?,
        repertoire_id: row.get("repertoire_id")?,
        fen_key: row.get("fen_key")?,
        fen: row.get("fen")?,
        move_uci: row.get("move_uci")?,
        move_san: row.get("move_san")?,
        next_fen: row.get("next_fen")?,
        comment: row.get("comment")?,
        reps: row.get("reps")?,
        interval_days: row.get("interval_days")?,
        ease_factor: row.get("ease_factor")?,
        lapses: row.get("lapses")?,
        due_at: row.get("due_at")?,
        last_reviewed_at: row.get("last_reviewed_at")?,
        created_at: row.get("created_at")?,
    })
}
