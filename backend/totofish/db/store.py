from __future__ import annotations

import json
import sqlite3
import threading
from datetime import datetime, timedelta, timezone
from pathlib import Path
from typing import Any


SCHEMA_SQL = """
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
"""

DRILL_MIGRATION_COLUMNS = (
    ("player_color", "TEXT"),
    ("played_uci", "TEXT"),
    ("played_san", "TEXT"),
    ("best_san", "TEXT"),
    ("classification", "TEXT"),
    ("headline", "TEXT"),
    ("last_reviewed_at", "TEXT"),
)

MOVE_REVIEW_MIGRATION_COLUMNS = (
    ("fen_key", "TEXT"),
)

WOODPECKER_MIGRATION_COLUMNS = (
    ("theme_tag", "TEXT"),
    ("color_filter", "TEXT"),
    ("min_pv_gap", "REAL"),
)


def _utc_now() -> str:
    return datetime.now(timezone.utc).isoformat(timespec="seconds").replace("+00:00", "Z")


def normalize_fen_key(fen: str) -> str:
    return " ".join(fen.split()[:4])


def _should_replace_eval(old: dict[str, Any], new: dict[str, Any]) -> bool:
    old_d = int(old.get("depth") or 0)
    old_n = int(old.get("nodes") or 0)
    old_m = int(old.get("multipv") or 1)
    new_d = int(new.get("depth") or 0)
    new_n = int(new.get("nodes") or 0)
    new_m = int(new.get("multipv") or 1)
    if new_m >= old_m and (new_d > old_d or (new_d == old_d and new_n > old_n)):
        return True
    if new_m > old_m and new_d >= old_d - 2:
        return True
    return new_d >= old_d + 3


def _row_to_game(row: sqlite3.Row) -> dict[str, Any]:
    item = dict(row)
    item["rated"] = bool(item.get("rated", 1))
    return item


def _row_to_move(row: sqlite3.Row) -> dict[str, Any]:
    item = dict(row)
    item["best_pv"] = json.loads(item.pop("best_pv_json", "[]") or "[]")
    item["played_pv"] = json.loads(item.pop("played_pv_json", "[]") or "[]")
    item["tactical_tags"] = json.loads(item.pop("tactical_tags_json", "[]") or "[]")
    return item


def _row_to_drill(row: sqlite3.Row) -> dict[str, Any]:
    item = dict(row)
    item["solution_pv"] = json.loads(item.pop("solution_pv_json", "[]") or "[]")
    item["tactical_tags"] = json.loads(item.pop("tactical_tags_json", "[]") or "[]")
    return item


def _row_to_cycle(row: sqlite3.Row) -> dict[str, Any]:
    item = dict(row)
    item["drill_ids"] = json.loads(item.pop("drill_ids_json", "[]") or "[]")
    return item


def _move_params(review_id: int, game_id: int, move: dict[str, Any]) -> tuple[Any, ...]:
    return (
        review_id,
        game_id,
        move["ply"],
        move["move_number"],
        move["color"],
        move["san"],
        move["uci"],
        move["fen_before"],
        move["fen_after"],
        normalize_fen_key(move["fen_before"]),
        move.get("clock_seconds"),
        move.get("time_spent_seconds"),
        move.get("eval_before_cp"),
        move.get("mate_before"),
        move.get("eval_after_cp"),
        move.get("mate_after"),
        move["win_pct_before"],
        move["win_pct_after"],
        move["win_loss"],
        move["move_accuracy"],
        move.get("best_uci"),
        move.get("best_san"),
        move.get("second_best_uci"),
        move.get("second_best_win_pct"),
        json.dumps(move.get("best_pv", [])),
        json.dumps(move.get("played_pv", [])),
        move["classification"],
        move["headline"],
        move["explanation"],
        json.dumps(move.get("tactical_tags", [])),
        move.get("analyzed_depth", 0),
    )


class Store:
    """Thread-safe SQLite store for games, reviews, deep evaluations, drills, repertoires, and settings."""

    def __init__(self, db_path: Path) -> None:
        self.db_path = Path(db_path)
        self.db_path.parent.mkdir(parents=True, exist_ok=True)
        self._lock = threading.RLock()
        self._conn = sqlite3.connect(str(self.db_path), check_same_thread=False)
        self._conn.row_factory = sqlite3.Row
        with self._lock:
            self._conn.execute("PRAGMA journal_mode=WAL")
            self._conn.execute("PRAGMA foreign_keys=ON")
            self._conn.executescript(SCHEMA_SQL)
            for col, col_def in DRILL_MIGRATION_COLUMNS:
                self._ensure_column("drills", col, col_def)
            for col, col_def in MOVE_REVIEW_MIGRATION_COLUMNS:
                self._ensure_column("move_reviews", col, col_def)
            for col, col_def in WOODPECKER_MIGRATION_COLUMNS:
                self._ensure_column("woodpecker_cycles", col, col_def)
            self._conn.execute("CREATE INDEX IF NOT EXISTS idx_move_reviews_fen_key ON move_reviews(fen_key)")
            self._backfill_move_fen_keys()
            self._conn.commit()

    def _ensure_column(self, table: str, col: str, col_def: str) -> None:
        cols = {
            row["name"]
            for row in self._conn.execute(f"PRAGMA table_info({table})").fetchall()
        }
        if col not in cols:
            self._conn.execute(f"ALTER TABLE {table} ADD COLUMN {col} {col_def}")

    def _backfill_move_fen_keys(self) -> None:
        missing = self._conn.execute(
            "SELECT id, fen_before FROM move_reviews WHERE fen_key IS NULL OR fen_key = ''"
        ).fetchall()
        if not missing:
            return
        self._conn.executemany(
            "UPDATE move_reviews SET fen_key = ? WHERE id = ?",
            [(normalize_fen_key(r["fen_before"]), r["id"]) for r in missing],
        )

    def close(self) -> None:
        with self._lock:
            self._conn.close()

    def upsert_game(self, game: dict[str, Any]) -> tuple[dict[str, Any], bool]:
        with self._lock:
            existing = self._conn.execute(
                "SELECT * FROM games WHERE pgn_hash = ?",
                (game["pgn_hash"],),
            ).fetchone()
            if existing:
                return _row_to_game(existing), False

            now = _utc_now()
            cur = self._conn.execute(
                """
                INSERT INTO games (
                    source, external_id, pgn_hash, url, played_at,
                    white_player, black_player, white_elo, black_elo,
                    result, termination, time_control, time_class, rated,
                    eco, opening_name, pgn, ply_count, created_at
                ) VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)
                """,
                (
                    game["source"],
                    game.get("external_id"),
                    game["pgn_hash"],
                    game.get("url"),
                    game.get("played_at"),
                    game["white_player"],
                    game["black_player"],
                    game.get("white_elo"),
                    game.get("black_elo"),
                    game["result"],
                    game.get("termination"),
                    game.get("time_control"),
                    game.get("time_class"),
                    1 if game.get("rated", True) else 0,
                    game.get("eco"),
                    game.get("opening_name"),
                    game["pgn"],
                    game.get("ply_count", 0),
                    now,
                ),
            )
            self._conn.commit()
            row = self._conn.execute("SELECT * FROM games WHERE id = ?", (cur.lastrowid,)).fetchone()
            return _row_to_game(row), True

    def list_games(
        self,
        source: str | None = None,
        q: str | None = None,
        limit: int = 100,
        offset: int = 0,
    ) -> list[dict[str, Any]]:
        clauses: list[str] = []
        params: list[Any] = []
        if source and source != "all":
            clauses.append("g.source = ?")
            params.append(source)
        if q:
            like = f"%{q.strip()}%"
            clauses.append(
                "(g.white_player LIKE ? OR g.black_player LIKE ? OR COALESCE(g.opening_name, '') LIKE ? OR COALESCE(g.eco, '') LIKE ?)"
            )
            params.extend([like, like, like, like])

        where = f"WHERE {' AND '.join(clauses)}" if clauses else ""
        sql = f"""
            SELECT
                g.*,
                r.id AS review_id,
                r.depth AS review_depth,
                r.white_accuracy,
                r.black_accuracy,
                r.white_acpl,
                r.black_acpl,
                r.deep_reviewed,
                r.eco AS review_eco,
                r.opening_name AS review_opening_name
            FROM games g
            LEFT JOIN reviews r ON r.id = (
                SELECT r2.id FROM reviews r2 WHERE r2.game_id = g.id ORDER BY r2.id DESC LIMIT 1
            )
            {where}
            ORDER BY COALESCE(g.played_at, g.created_at) DESC, g.id DESC
            LIMIT ? OFFSET ?
        """
        params.extend([limit, offset])
        with self._lock:
            rows = self._conn.execute(sql, params).fetchall()
        out: list[dict[str, Any]] = []
        for row in rows:
            item = _row_to_game(row)
            item["deep_reviewed"] = bool(item["deep_reviewed"]) if item.get("deep_reviewed") is not None else False
            if item.get("review_eco"):
                item["eco"] = item["review_eco"]
            if item.get("review_opening_name"):
                item["opening_name"] = item["review_opening_name"]
            item.pop("review_eco", None)
            item.pop("review_opening_name", None)
            out.append(item)
        return out

    def list_unreviewed_games(
        self,
        limit: int = 100,
        source: str | None = None,
        player: str | None = None,
    ) -> list[dict[str, Any]]:
        clauses = ["NOT EXISTS (SELECT 1 FROM reviews r WHERE r.game_id = g.id)"]
        params: list[Any] = []
        if source and source != "all":
            clauses.append("g.source = ?")
            params.append(source)
        if player:
            handle = player.strip().lower()
            clauses.append("(LOWER(g.white_player) = ? OR LOWER(g.black_player) = ?)")
            params.extend([handle, handle])
        where = f"WHERE {' AND '.join(clauses)}"
        sql = f"""
            SELECT g.* FROM games g
            {where}
            ORDER BY COALESCE(g.played_at, g.created_at) DESC, g.id DESC
            LIMIT ?
        """
        params.append(limit)
        with self._lock:
            rows = self._conn.execute(sql, params).fetchall()
        return [_row_to_game(r) for r in rows]

    def list_players(self, limit: int = 25) -> list[dict[str, Any]]:
        sql = """
            SELECT MIN(name) AS name, COUNT(*) AS games
            FROM (
                SELECT white_player AS name FROM games
                UNION ALL
                SELECT black_player AS name FROM games
            )
            GROUP BY LOWER(name)
            ORDER BY games DESC, LOWER(name) ASC
            LIMIT ?
        """
        with self._lock:
            rows = self._conn.execute(sql, (limit,)).fetchall()
        return [{"name": r["name"], "games": int(r["games"])} for r in rows]

    def get_reviewed_games_and_moves(
        self,
        player: str | None = None,
        time_class: str | None = None,
        color: str | None = None,
    ) -> tuple[int, list[dict[str, Any]]]:
        clauses: list[str] = []
        params: list[Any] = []
        if player:
            handle = player.strip().lower()
            if color == "white":
                clauses.append("LOWER(g.white_player) = ?")
                params.append(handle)
            elif color == "black":
                clauses.append("LOWER(g.black_player) = ?")
                params.append(handle)
            else:
                clauses.append("(LOWER(g.white_player) = ? OR LOWER(g.black_player) = ?)")
                params.extend([handle, handle])
        if time_class and time_class != "all":
            clauses.append("LOWER(COALESCE(g.time_class, '')) = ?")
            params.append(time_class.strip().lower())

        where = f"WHERE {' AND '.join(clauses)}" if clauses else ""
        with self._lock:
            total_row = self._conn.execute(
                f"SELECT COUNT(*) AS cnt FROM games g {where}",
                params,
            ).fetchone()
            total_games = int(total_row["cnt"]) if total_row else 0

            game_rows = self._conn.execute(
                f"""
                SELECT g.*, r.id AS review_id, r.book_ply, r.eco AS review_eco,
                       r.opening_name AS review_opening_name,
                       r.white_accuracy, r.black_accuracy, r.white_acpl, r.black_acpl,
                       r.summary_json
                FROM games g
                INNER JOIN reviews r ON r.id = (
                    SELECT r2.id FROM reviews r2 WHERE r2.game_id = g.id ORDER BY r2.id DESC LIMIT 1
                )
                {where}
                ORDER BY COALESCE(g.played_at, g.created_at) DESC, g.id DESC
                """,
                params,
            ).fetchall()

            if not game_rows:
                return total_games, []

            review_ids = [int(r["review_id"]) for r in game_rows]
            placeholders = ",".join("?" for _ in review_ids)
            move_rows = self._conn.execute(
                f"SELECT * FROM move_reviews WHERE review_id IN ({placeholders}) ORDER BY review_id ASC, ply ASC",
                review_ids,
            ).fetchall()

        moves_by_review: dict[int, list[dict[str, Any]]] = {}
        for m in move_rows:
            rid = int(m["review_id"])
            moves_by_review.setdefault(rid, []).append(_row_to_move(m))

        bundles: list[dict[str, Any]] = []
        for row in game_rows:
            game = _row_to_game(row)
            rid = int(game.pop("review_id"))
            review_eco = game.pop("review_eco", None)
            review_opening = game.pop("review_opening_name", None)
            book_ply = int(game.pop("book_ply", 0) or 0)
            w_acc = game.pop("white_accuracy", None)
            b_acc = game.pop("black_accuracy", None)
            w_acpl = game.pop("white_acpl", None)
            b_acpl = game.pop("black_acpl", None)
            summary = json.loads(game.pop("summary_json", "{}") or "{}")
            bundles.append({
                "game": game,
                "review": {
                    "id": rid,
                    "book_ply": book_ply,
                    "eco": review_eco or game.get("eco") or "",
                    "opening_name": review_opening or game.get("opening_name") or "",
                    "white_accuracy": w_acc,
                    "black_accuracy": b_acc,
                    "white_acpl": w_acpl,
                    "black_acpl": b_acpl,
                    "summary": summary,
                },
                "moves": moves_by_review.get(rid, []),
            })
        return total_games, bundles

    def search_personal_position(
        self,
        fen_key: str,
        player: str | None = None,
        limit_games: int = 8,
    ) -> dict[str, Any]:
        clauses = ["m.fen_key = ?"]
        params: list[Any] = [fen_key]
        if player:
            handle = player.strip().lower()
            clauses.append("(LOWER(g.white_player) = ? OR LOWER(g.black_player) = ?)")
            params.extend([handle, handle])

        where = " AND ".join(clauses)
        agg_sql = f"""
            SELECT
                m.uci,
                m.san,
                COUNT(*) AS games,
                SUM(CASE WHEN g.result = '1-0' THEN 1 ELSE 0 END) AS white_wins,
                SUM(CASE WHEN g.result = '1/2-1/2' THEN 1 ELSE 0 END) AS draws,
                SUM(CASE WHEN g.result = '0-1' THEN 1 ELSE 0 END) AS black_wins,
                AVG(m.move_accuracy) AS avg_accuracy
            FROM move_reviews m
            INNER JOIN reviews r ON r.id = m.review_id
            INNER JOIN games g ON g.id = m.game_id
            WHERE {where}
              AND r.id = (SELECT r2.id FROM reviews r2 WHERE r2.game_id = g.id ORDER BY r2.id DESC LIMIT 1)
            GROUP BY m.uci, m.san
            ORDER BY games DESC, avg_accuracy DESC
        """
        recent_sql = f"""
            SELECT
                g.id AS game_id,
                m.ply,
                m.san,
                g.white_player,
                g.black_player,
                g.result,
                g.played_at
            FROM move_reviews m
            INNER JOIN reviews r ON r.id = m.review_id
            INNER JOIN games g ON g.id = m.game_id
            WHERE {where}
              AND r.id = (SELECT r2.id FROM reviews r2 WHERE r2.game_id = g.id ORDER BY r2.id DESC LIMIT 1)
            ORDER BY COALESCE(g.played_at, g.created_at) DESC, g.id DESC
            LIMIT ?
        """
        with self._lock:
            move_rows = self._conn.execute(agg_sql, params).fetchall()
            game_rows = self._conn.execute(recent_sql, [*params, limit_games]).fetchall()

        moves = [
            {
                "uci": r["uci"],
                "san": r["san"],
                "white": int(r["white_wins"] or 0),
                "draws": int(r["draws"] or 0),
                "black": int(r["black_wins"] or 0),
                "total": int(r["games"] or 0),
                "avg_accuracy": round(float(r["avg_accuracy"] or 0.0), 1),
            }
            for r in move_rows
        ]
        total_w = sum(m["white"] for m in moves)
        total_d = sum(m["draws"] for m in moves)
        total_b = sum(m["black"] for m in moves)
        return {
            "white": total_w,
            "draws": total_d,
            "black": total_b,
            "moves": moves,
            "recent_games": [dict(r) for r in game_rows],
        }

    def get_game(self, game_id: int) -> dict[str, Any] | None:
        with self._lock:
            row = self._conn.execute("SELECT * FROM games WHERE id = ?", (game_id,)).fetchone()
        return _row_to_game(row) if row else None

    def delete_game(self, game_id: int) -> bool:
        with self._lock:
            cur = self._conn.execute("DELETE FROM games WHERE id = ?", (game_id,))
            self._conn.commit()
            return cur.rowcount > 0

    def save_review(
        self,
        game_id: int,
        review: dict[str, Any],
        moves: list[dict[str, Any]],
    ) -> int:
        with self._lock:
            now = _utc_now()
            self._conn.execute("DELETE FROM reviews WHERE game_id = ?", (game_id,))
            cur = self._conn.execute(
                """
                INSERT INTO reviews (
                    game_id, engine_name, depth, multipv, book_ply,
                    eco, opening_name, white_accuracy, black_accuracy,
                    white_acpl, black_acpl, summary_json, deep_reviewed, created_at
                ) VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)
                """,
                (
                    game_id,
                    review["engine_name"],
                    review["depth"],
                    review.get("multipv", 2),
                    review.get("book_ply", 0),
                    review.get("eco"),
                    review.get("opening_name"),
                    review.get("white_accuracy"),
                    review.get("black_accuracy"),
                    review.get("white_acpl"),
                    review.get("black_acpl"),
                    json.dumps(review.get("summary", {})),
                    1 if review.get("deep_reviewed") else 0,
                    now,
                ),
            )
            review_id = int(cur.lastrowid)
            self._conn.executemany(
                """
                INSERT INTO move_reviews (
                    review_id, game_id, ply, move_number, color, san, uci,
                    fen_before, fen_after, fen_key, clock_seconds, time_spent_seconds,
                    eval_before_cp, mate_before, eval_after_cp, mate_after,
                    win_pct_before, win_pct_after, win_loss, move_accuracy,
                    best_uci, best_san, second_best_uci, second_best_win_pct,
                    best_pv_json, played_pv_json, classification, headline,
                    explanation, tactical_tags_json, analyzed_depth
                ) VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)
                """,
                [_move_params(review_id, game_id, m) for m in moves],
            )
            if review.get("eco") or review.get("opening_name"):
                self._conn.execute(
                    "UPDATE games SET eco = COALESCE(?, eco), opening_name = COALESCE(?, opening_name) WHERE id = ?",
                    (review.get("eco"), review.get("opening_name"), game_id),
                )
            self._conn.commit()
            return review_id

    def get_latest_review(self, game_id: int) -> dict[str, Any] | None:
        with self._lock:
            row = self._conn.execute(
                "SELECT * FROM reviews WHERE game_id = ? ORDER BY id DESC LIMIT 1",
                (game_id,),
            ).fetchone()
            if not row:
                return None
            move_rows = self._conn.execute(
                "SELECT * FROM move_reviews WHERE review_id = ? ORDER BY ply ASC",
                (row["id"],),
            ).fetchall()

        result = dict(row)
        result["summary"] = json.loads(result.pop("summary_json", "{}") or "{}")
        result["deep_reviewed"] = bool(result.get("deep_reviewed", 0))
        result["moves"] = [_row_to_move(m) for m in move_rows]
        return result

    def update_move_reviews(
        self,
        review_id: int,
        moves: list[dict[str, Any]],
        summary: dict[str, Any],
        white_accuracy: float,
        black_accuracy: float,
        white_acpl: float,
        black_acpl: float,
        deep_reviewed: bool = True,
    ) -> None:
        with self._lock:
            row = self._conn.execute(
                "SELECT game_id FROM reviews WHERE id = ?",
                (review_id,),
            ).fetchone()
            if not row:
                return
            game_id = row["game_id"]
            for move in moves:
                self._conn.execute(
                    """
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
                    """,
                    (
                        move.get("eval_before_cp"),
                        move.get("mate_before"),
                        move.get("eval_after_cp"),
                        move.get("mate_after"),
                        move["win_pct_before"],
                        move["win_pct_after"],
                        move["win_loss"],
                        move["move_accuracy"],
                        move.get("best_uci"),
                        move.get("best_san"),
                        move.get("second_best_uci"),
                        move.get("second_best_win_pct"),
                        json.dumps(move.get("best_pv", [])),
                        json.dumps(move.get("played_pv", [])),
                        move["classification"],
                        move["headline"],
                        move["explanation"],
                        json.dumps(move.get("tactical_tags", [])),
                        move.get("analyzed_depth", 0),
                        review_id,
                        move["ply"],
                        game_id,
                    ),
                )
            self._conn.execute(
                """
                UPDATE reviews SET
                    summary_json = ?, white_accuracy = ?, black_accuracy = ?,
                    white_acpl = ?, black_acpl = ?, deep_reviewed = ?
                WHERE id = ?
                """,
                (
                    json.dumps(summary),
                    white_accuracy,
                    black_accuracy,
                    white_acpl,
                    black_acpl,
                    1 if deep_reviewed else 0,
                    review_id,
                ),
            )
            self._conn.commit()

    def update_move_explanation(
        self,
        review_id: int,
        ply: int,
        headline: str,
        explanation: str,
    ) -> None:
        with self._lock:
            self._conn.execute(
                "UPDATE move_reviews SET headline = ?, explanation = ? WHERE review_id = ? AND ply = ?",
                (headline, explanation, review_id, ply),
            )
            self._conn.commit()

    def save_deep_eval(
        self,
        fen: str,
        engine_name: str,
        depth: int,
        multipv: int,
        lines: list[dict[str, Any]],
    ) -> None:
        fen_key = normalize_fen_key(fen)
        with self._lock:
            self._conn.execute(
                """
                INSERT INTO deep_evals (fen_key, engine_name, depth, multipv, lines_json, updated_at)
                VALUES (?, ?, ?, ?, ?, ?)
                ON CONFLICT(fen_key, depth, multipv) DO UPDATE SET
                    engine_name = excluded.engine_name,
                    lines_json = excluded.lines_json,
                    updated_at = excluded.updated_at
                """,
                (fen_key, engine_name, depth, multipv, json.dumps(lines), _utc_now()),
            )
            self._conn.commit()

    def get_deep_eval(
        self,
        fen: str,
        min_depth: int,
        multipv: int,
    ) -> dict[str, Any] | None:
        fen_key = normalize_fen_key(fen)
        with self._lock:
            row = self._conn.execute(
                """
                SELECT * FROM deep_evals
                WHERE fen_key = ? AND depth >= ? AND multipv >= ?
                ORDER BY depth DESC, multipv DESC
                LIMIT 1
                """,
                (fen_key, min_depth, multipv),
            ).fetchone()
        if not row:
            return None
        lines = json.loads(row["lines_json"] or "[]")
        return {
            "fen_key": row["fen_key"],
            "engine_name": row["engine_name"],
            "depth": row["depth"],
            "multipv": row["multipv"],
            "lines": lines[:multipv],
            "updated_at": row["updated_at"],
        }

    def get_position_evals_batch(self, fen_keys: list[str]) -> dict[str, dict[str, Any]]:
        unique = list({k for k in fen_keys if k})
        if not unique:
            return {}
        out: dict[str, dict[str, Any]] = {}
        with self._lock:
            for i in range(0, len(unique), 400):
                chunk = unique[i : i + 400]
                placeholders = ",".join("?" for _ in chunk)
                rows = self._conn.execute(
                    f"SELECT fen_key, engine_name, depth, nodes, multipv, lines_json, updated_at FROM position_evals WHERE fen_key IN ({placeholders})",
                    chunk,
                ).fetchall()
                for row in rows:
                    out[row["fen_key"]] = {
                        "fen_key": row["fen_key"],
                        "engine_name": row["engine_name"],
                        "depth": int(row["depth"]),
                        "nodes": int(row["nodes"] or 0),
                        "multipv": int(row["multipv"] or 1),
                        "lines": json.loads(row["lines_json"] or "[]"),
                        "updated_at": row["updated_at"],
                    }
        return out

    def save_position_evals_batch(self, entries: list[dict[str, Any]]) -> None:
        if not entries:
            return
        dedup: dict[str, dict[str, Any]] = {}
        for item in entries:
            fk = item.get("fen_key")
            if not fk or not item.get("lines"):
                continue
            prev = dedup.get(fk)
            if prev is None or _should_replace_eval(prev, item):
                dedup[fk] = item
        if not dedup:
            return

        now = _utc_now()
        keys = list(dedup.keys())
        with self._lock:
            existing: dict[str, dict[str, Any]] = {}
            for i in range(0, len(keys), 400):
                chunk = keys[i : i + 400]
                placeholders = ",".join("?" for _ in chunk)
                rows = self._conn.execute(
                    f"SELECT fen_key, depth, nodes, multipv FROM position_evals WHERE fen_key IN ({placeholders})",
                    chunk,
                ).fetchall()
                for row in rows:
                    existing[row["fen_key"]] = {
                        "depth": int(row["depth"]),
                        "nodes": int(row["nodes"] or 0),
                        "multipv": int(row["multipv"] or 1),
                    }

            to_write: list[tuple[Any, ...]] = []
            for fk, entry in dedup.items():
                old = existing.get(fk)
                if old is not None and not _should_replace_eval(old, entry):
                    continue
                to_write.append(
                    (
                        fk,
                        entry.get("engine_name") or "Stockfish",
                        int(entry.get("depth") or 0),
                        int(entry.get("nodes") or 0),
                        int(entry.get("multipv") or len(entry["lines"]) or 1),
                        json.dumps(entry["lines"]),
                        now,
                    )
                )
            if to_write:
                self._conn.executemany(
                    """
                    INSERT OR REPLACE INTO position_evals (
                        fen_key, engine_name, depth, nodes, multipv, lines_json, updated_at
                    ) VALUES (?, ?, ?, ?, ?, ?, ?)
                    """,
                    to_write,
                )
                self._conn.commit()

    # drills & woodpecker cycles
    def upsert_drill(self, drill: dict[str, Any]) -> tuple[dict[str, Any], bool]:
        with self._lock:
            existing = self._conn.execute(
                "SELECT * FROM drills WHERE game_id = ? AND ply = ?",
                (drill["game_id"], drill["ply"]),
            ).fetchone()
            if existing:
                return _row_to_drill(existing), False
            now = _utc_now()
            cur = self._conn.execute(
                """
                INSERT INTO drills (
                    game_id, ply, fen, solution_uci, solution_pv_json,
                    pv_gap_win, tactical_tags_json, due_at,
                    interval_days, ease_factor, reps, lapses,
                    player_color, played_uci, played_san, best_san,
                    classification, headline, last_reviewed_at, created_at
                ) VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)
                """,
                (
                    drill["game_id"],
                    drill["ply"],
                    drill["fen"],
                    drill["solution_uci"],
                    json.dumps(drill.get("solution_pv", [])),
                    drill.get("pv_gap_win"),
                    json.dumps(drill.get("tactical_tags", [])),
                    drill.get("due_at") or now,
                    float(drill.get("interval_days", 0)),
                    float(drill.get("ease_factor", 2.5)),
                    int(drill.get("reps", 0)),
                    int(drill.get("lapses", 0)),
                    drill.get("player_color"),
                    drill.get("played_uci"),
                    drill.get("played_san"),
                    drill.get("best_san"),
                    drill.get("classification"),
                    drill.get("headline"),
                    drill.get("last_reviewed_at"),
                    now,
                ),
            )
            self._conn.commit()
            row = self._conn.execute("SELECT * FROM drills WHERE id = ?", (cur.lastrowid,)).fetchone()
            return _row_to_drill(row), True

    def list_drills(
        self,
        player: str | None = None,
        due_only: bool = False,
        tag: str | None = None,
        color: str | None = None,
        min_pv_gap: float | None = None,
        limit: int = 200,
    ) -> list[dict[str, Any]]:
        clauses: list[str] = []
        params: list[Any] = []
        if player:
            handle = player.strip().lower()
            clauses.append(
                "((d.player_color = 'white' AND LOWER(g.white_player) = ?) OR "
                "(d.player_color = 'black' AND LOWER(g.black_player) = ?))"
            )
            params.extend([handle, handle])
        if color in ("white", "black"):
            clauses.append("d.player_color = ?")
            params.append(color)
        if due_only:
            clauses.append("(d.due_at IS NULL OR d.due_at <= ?)")
            params.append(_utc_now())
        if tag:
            clauses.append("d.tactical_tags_json LIKE ?")
            params.append(f'%"{tag.strip()}"%')
        if min_pv_gap is not None:
            clauses.append("COALESCE(d.pv_gap_win, 0) >= ?")
            params.append(float(min_pv_gap))

        where = f"WHERE {' AND '.join(clauses)}" if clauses else ""
        sql = f"""
            SELECT d.*, g.white_player, g.black_player, g.opening_name, g.eco, g.played_at
            FROM drills d
            INNER JOIN games g ON g.id = d.game_id
            {where}
            ORDER BY COALESCE(d.due_at, d.created_at) ASC, COALESCE(d.pv_gap_win, 0) DESC, d.id ASC
            LIMIT ?
        """
        params.append(limit)
        with self._lock:
            rows = self._conn.execute(sql, params).fetchall()
        return [_row_to_drill(r) for r in rows]

    def get_drill(self, drill_id: int) -> dict[str, Any] | None:
        with self._lock:
            row = self._conn.execute(
                """
                SELECT d.*, g.white_player, g.black_player, g.opening_name, g.eco, g.played_at
                FROM drills d
                INNER JOIN games g ON g.id = d.game_id
                WHERE d.id = ?
                """,
                (drill_id,),
            ).fetchone()
        return _row_to_drill(row) if row else None

    def record_drill_attempt(
        self,
        drill_id: int,
        solved: bool,
        elapsed_ms: int = 0,
        mode: str = "srs",
        cycle_id: int | None = None,
        srs_fields: dict[str, Any] | None = None,
    ) -> dict[str, Any] | None:
        now = _utc_now()
        with self._lock:
            exists = self._conn.execute("SELECT id FROM drills WHERE id = ?", (drill_id,)).fetchone()
            if not exists:
                return None
            self._conn.execute(
                """
                INSERT INTO drill_attempts (drill_id, mode, cycle_id, solved, elapsed_ms, created_at)
                VALUES (?, ?, ?, ?, ?, ?)
                """,
                (drill_id, mode, cycle_id, 1 if solved else 0, max(0, int(elapsed_ms)), now),
            )
            if srs_fields:
                self._conn.execute(
                    """
                    UPDATE drills SET
                        due_at = ?, interval_days = ?, ease_factor = ?,
                        reps = ?, lapses = ?, last_reviewed_at = ?
                    WHERE id = ?
                    """,
                    (
                        srs_fields["due_at"],
                        srs_fields["interval_days"],
                        srs_fields["ease_factor"],
                        srs_fields["reps"],
                        srs_fields["lapses"],
                        now,
                        drill_id,
                    ),
                )
            self._conn.commit()
        return self.get_drill(drill_id)

    def create_woodpecker_cycle(
        self,
        name: str,
        drill_ids: list[int],
        cycle_number: int = 1,
        theme_tag: str | None = None,
        color_filter: str | None = None,
        min_pv_gap: float | None = None,
    ) -> dict[str, Any]:
        now = _utc_now()
        with self._lock:
            cur = self._conn.execute(
                """
                INSERT INTO woodpecker_cycles (
                    name, cycle_number, drill_ids_json, current_index,
                    solved_count, failed_count, total_elapsed_ms, status,
                    theme_tag, color_filter, min_pv_gap, created_at
                ) VALUES (?, ?, ?, 0, 0, 0, 0, 'active', ?, ?, ?, ?)
                """,
                (
                    name.strip() or "Woodpecker Set",
                    cycle_number,
                    json.dumps(drill_ids),
                    theme_tag or None,
                    color_filter or None,
                    min_pv_gap,
                    now,
                ),
            )
            self._conn.commit()
            row = self._conn.execute(
                "SELECT * FROM woodpecker_cycles WHERE id = ?",
                (cur.lastrowid,),
            ).fetchone()
        return _row_to_cycle(row)

    def list_woodpecker_cycles(self) -> list[dict[str, Any]]:
        with self._lock:
            rows = self._conn.execute(
                "SELECT * FROM woodpecker_cycles ORDER BY id DESC"
            ).fetchall()
        return [_row_to_cycle(r) for r in rows]

    def get_woodpecker_cycle(self, cycle_id: int) -> dict[str, Any] | None:
        with self._lock:
            row = self._conn.execute(
                "SELECT * FROM woodpecker_cycles WHERE id = ?",
                (cycle_id,),
            ).fetchone()
        return _row_to_cycle(row) if row else None

    def record_woodpecker_step(
        self,
        cycle_id: int,
        solved: bool,
        elapsed_ms: int,
    ) -> dict[str, Any] | None:
        with self._lock:
            cycle = self.get_woodpecker_cycle(cycle_id)
            if not cycle or cycle["status"] == "completed":
                return cycle
            total_items = len(cycle["drill_ids"])
            next_idx = cycle["current_index"] + 1
            solved_count = cycle["solved_count"] + (1 if solved else 0)
            failed_count = cycle["failed_count"] + (0 if solved else 1)
            total_ms = cycle["total_elapsed_ms"] + max(0, int(elapsed_ms))
            done = next_idx >= total_items
            status = "completed" if done else "active"
            completed_at = _utc_now() if done else None
            self._conn.execute(
                """
                UPDATE woodpecker_cycles SET
                    current_index = ?, solved_count = ?, failed_count = ?,
                    total_elapsed_ms = ?, status = ?, completed_at = ?
                WHERE id = ?
                """,
                (next_idx, solved_count, failed_count, total_ms, status, completed_at, cycle_id),
            )
            self._conn.commit()
        return self.get_woodpecker_cycle(cycle_id)

    def start_next_woodpecker_cycle(self, cycle_id: int) -> dict[str, Any] | None:
        prev = self.get_woodpecker_cycle(cycle_id)
        if not prev:
            return None
        return self.create_woodpecker_cycle(
            name=prev["name"],
            drill_ids=prev["drill_ids"],
            cycle_number=int(prev["cycle_number"]) + 1,
            theme_tag=prev.get("theme_tag"),
            color_filter=prev.get("color_filter"),
            min_pv_gap=prev.get("min_pv_gap"),
        )

    def delete_woodpecker_cycle(self, cycle_id: int) -> bool:
        with self._lock:
            cur = self._conn.execute("DELETE FROM woodpecker_cycles WHERE id = ?", (cycle_id,))
            self._conn.commit()
            return cur.rowcount > 0

    # repertoires (transposition-aware via fen_key)
    def list_repertoires(self) -> list[dict[str, Any]]:
        now = _utc_now()
        sql = """
            SELECT
                r.*,
                (SELECT COUNT(*) FROM repertoire_nodes n WHERE n.repertoire_id = r.id) AS node_count,
                (
                    SELECT COUNT(*) FROM repertoire_nodes n
                    WHERE n.repertoire_id = r.id AND (n.due_at IS NULL OR n.due_at <= ?)
                ) AS due_count
            FROM repertoires r
            ORDER BY r.id DESC
        """
        with self._lock:
            rows = self._conn.execute(sql, (now,)).fetchall()
        return [dict(r) for r in rows]

    def create_repertoire(self, name: str, color: str, root_fen: str) -> dict[str, Any]:
        norm_color = "black" if color == "black" else "white"
        now = _utc_now()
        with self._lock:
            cur = self._conn.execute(
                "INSERT INTO repertoires (name, color, root_fen, created_at) VALUES (?, ?, ?, ?)",
                (name.strip() or "New Repertoire", norm_color, root_fen, now),
            )
            self._conn.commit()
            row = self._conn.execute("SELECT * FROM repertoires WHERE id = ?", (cur.lastrowid,)).fetchone()
        data = dict(row)
        data["node_count"] = 0
        data["due_count"] = 0
        return data

    def get_repertoire(self, rep_id: int) -> dict[str, Any] | None:
        now = _utc_now()
        with self._lock:
            row = self._conn.execute(
                """
                SELECT
                    r.*,
                    (SELECT COUNT(*) FROM repertoire_nodes n WHERE n.repertoire_id = r.id) AS node_count,
                    (
                        SELECT COUNT(*) FROM repertoire_nodes n
                        WHERE n.repertoire_id = r.id AND (n.due_at IS NULL OR n.due_at <= ?)
                    ) AS due_count
                FROM repertoires r
                WHERE r.id = ?
                """,
                (now, rep_id),
            ).fetchone()
        return dict(row) if row else None

    def delete_repertoire(self, rep_id: int) -> bool:
        with self._lock:
            cur = self._conn.execute("DELETE FROM repertoires WHERE id = ?", (rep_id,))
            self._conn.commit()
            return cur.rowcount > 0

    def upsert_repertoire_node(
        self,
        repertoire_id: int,
        fen: str,
        move_uci: str,
        move_san: str,
        next_fen: str,
        comment: str = "",
    ) -> tuple[dict[str, Any], bool]:
        fen_key = normalize_fen_key(fen)
        now = _utc_now()
        with self._lock:
            existing = self._conn.execute(
                "SELECT * FROM repertoire_nodes WHERE repertoire_id = ? AND fen_key = ? AND move_uci = ?",
                (repertoire_id, fen_key, move_uci),
            ).fetchone()
            if existing:
                if comment and comment != existing["comment"]:
                    self._conn.execute(
                        "UPDATE repertoire_nodes SET comment = ? WHERE id = ?",
                        (comment, existing["id"]),
                    )
                    self._conn.commit()
                    existing = self._conn.execute(
                        "SELECT * FROM repertoire_nodes WHERE id = ?",
                        (existing["id"],),
                    ).fetchone()
                return dict(existing), False
            cur = self._conn.execute(
                """
                INSERT INTO repertoire_nodes (
                    repertoire_id, fen_key, fen, move_uci, move_san,
                    next_fen, comment, due_at, created_at
                ) VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?)
                """,
                (repertoire_id, fen_key, fen, move_uci, move_san, next_fen, comment or "", now, now),
            )
            self._conn.commit()
            row = self._conn.execute(
                "SELECT * FROM repertoire_nodes WHERE id = ?",
                (cur.lastrowid,),
            ).fetchone()
        return dict(row), True

    def list_repertoire_nodes(self, rep_id: int, fen_key: str | None = None) -> list[dict[str, Any]]:
        with self._lock:
            if fen_key:
                rows = self._conn.execute(
                    "SELECT * FROM repertoire_nodes WHERE repertoire_id = ? AND fen_key = ? ORDER BY id ASC",
                    (rep_id, fen_key),
                ).fetchall()
            else:
                rows = self._conn.execute(
                    "SELECT * FROM repertoire_nodes WHERE repertoire_id = ? ORDER BY id ASC",
                    (rep_id,),
                ).fetchall()
        return [dict(r) for r in rows]

    def delete_repertoire_node(self, rep_id: int, node_id: int) -> bool:
        with self._lock:
            cur = self._conn.execute(
                "DELETE FROM repertoire_nodes WHERE repertoire_id = ? AND id = ?",
                (rep_id, node_id),
            )
            self._conn.commit()
            return cur.rowcount > 0

    def list_due_repertoire_nodes(self, rep_id: int, limit: int = 100) -> list[dict[str, Any]]:
        now = _utc_now()
        with self._lock:
            rows = self._conn.execute(
                """
                SELECT * FROM repertoire_nodes
                WHERE repertoire_id = ? AND (due_at IS NULL OR due_at <= ?)
                ORDER BY COALESCE(due_at, created_at) ASC, id ASC
                LIMIT ?
                """,
                (rep_id, now, limit),
            ).fetchall()
        return [dict(r) for r in rows]

    def get_repertoire_node(self, rep_id: int, node_id: int) -> dict[str, Any] | None:
        with self._lock:
            row = self._conn.execute(
                "SELECT * FROM repertoire_nodes WHERE repertoire_id = ? AND id = ?",
                (rep_id, node_id),
            ).fetchone()
        return dict(row) if row else None

    def update_repertoire_node_srs(self, node_id: int, srs_fields: dict[str, Any]) -> dict[str, Any] | None:
        now = _utc_now()
        with self._lock:
            self._conn.execute(
                """
                UPDATE repertoire_nodes SET
                    due_at = ?, interval_days = ?, ease_factor = ?,
                    reps = ?, lapses = ?, last_reviewed_at = ?
                WHERE id = ?
                """,
                (
                    srs_fields["due_at"],
                    srs_fields["interval_days"],
                    srs_fields["ease_factor"],
                    srs_fields["reps"],
                    srs_fields["lapses"],
                    now,
                    node_id,
                ),
            )
            self._conn.commit()
            row = self._conn.execute("SELECT * FROM repertoire_nodes WHERE id = ?", (node_id,)).fetchone()
        return dict(row) if row else None

    def get_activity_summary(self) -> dict[str, Any]:
        today = datetime.now(timezone.utc).date()
        now_iso = _utc_now()
        with self._lock:
            active_dates: set[str] = set()
            for query in (
                "SELECT DISTINCT SUBSTR(created_at, 1, 10) AS d FROM reviews",
                "SELECT DISTINCT SUBSTR(created_at, 1, 10) AS d FROM drill_attempts",
                "SELECT DISTINCT SUBSTR(last_reviewed_at, 1, 10) AS d FROM repertoire_nodes WHERE last_reviewed_at IS NOT NULL",
            ):
                for row in self._conn.execute(query).fetchall():
                    if row["d"]:
                        active_dates.add(row["d"])

            due_drills = int(
                self._conn.execute(
                    "SELECT COUNT(*) AS cnt FROM drills WHERE due_at IS NULL OR due_at <= ?",
                    (now_iso,),
                ).fetchone()["cnt"]
            )
            due_rep = int(
                self._conn.execute(
                    "SELECT COUNT(*) AS cnt FROM repertoire_nodes WHERE due_at IS NULL OR due_at <= ?",
                    (now_iso,),
                ).fetchone()["cnt"]
            )

        streak = 0
        cursor = today
        # allow continuing yesterday's streak before today's first session
        if cursor.isoformat() not in active_dates and (cursor - timedelta(days=1)).isoformat() in active_dates:
            cursor -= timedelta(days=1)
        while cursor.isoformat() in active_dates:
            streak += 1
            cursor -= timedelta(days=1)

        days = []
        for offset in range(6, -1, -1):
            day = today - timedelta(days=offset)
            iso = day.isoformat()
            days.append({
                "date": iso,
                "label": day.strftime("%a")[0],
                "active": iso in active_dates,
            })

        return {
            "streak": streak,
            "days": days,
            "due_drills": due_drills,
            "due_repertoire_nodes": due_rep,
        }

    def get_settings(self) -> dict[str, Any]:
        with self._lock:
            rows = self._conn.execute("SELECT key, value_json FROM settings").fetchall()
        return {row["key"]: json.loads(row["value_json"]) for row in rows}

    def update_settings(self, updates: dict[str, Any]) -> dict[str, Any]:
        now = _utc_now()
        with self._lock:
            for key, value in updates.items():
                self._conn.execute(
                    """
                    INSERT INTO settings (key, value_json, updated_at)
                    VALUES (?, ?, ?)
                    ON CONFLICT(key) DO UPDATE SET
                        value_json = excluded.value_json,
                        updated_at = excluded.updated_at
                    """,
                    (key, json.dumps(value), now),
                )
            self._conn.commit()
        return self.get_settings()
