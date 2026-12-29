from __future__ import annotations

import json
import sqlite3
import threading
from datetime import datetime, timezone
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
    created_at TEXT NOT NULL,
    UNIQUE(game_id, ply)
);

CREATE TABLE IF NOT EXISTS settings (
    key TEXT PRIMARY KEY,
    value_json TEXT NOT NULL,
    updated_at TEXT NOT NULL
);
"""


def _utc_now() -> str:
    return datetime.now(timezone.utc).isoformat(timespec="seconds").replace("+00:00", "Z")


def normalize_fen_key(fen: str) -> str:
    return " ".join(fen.split()[:4])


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
    """Thread-safe SQLite store for games, reviews, deep evaluations, and settings."""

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
            self._conn.commit()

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
                    fen_before, fen_after, clock_seconds, time_spent_seconds,
                    eval_before_cp, mate_before, eval_after_cp, mate_after,
                    win_pct_before, win_pct_after, win_loss, move_accuracy,
                    best_uci, best_san, second_best_uci, second_best_win_pct,
                    best_pv_json, played_pv_json, classification, headline,
                    explanation, tactical_tags_json, analyzed_depth
                ) VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)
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
