from pathlib import Path

from totofish.db.store import Store


def _sample_game(pgn_hash: str = "hash-1", white: str = "palaci0s", black: str = "opponent") -> dict:
    return {
        "source": "chesscom",
        "external_id": "191212581470",
        "pgn_hash": pgn_hash,
        "url": "https://www.chess.com/game/live/191212581470",
        "played_at": "2026-12-29T18:11:06Z",
        "white_player": white,
        "black_player": black,
        "white_elo": 1320,
        "black_elo": 1315,
        "result": "1-0",
        "termination": "win",
        "time_control": "300",
        "time_class": "blitz",
        "rated": True,
        "eco": "C20",
        "opening_name": "King's Pawn Game",
        "pgn": '[Event "Live"]\n\n1. e4 e5 2. Nf3 Nc6 1-0',
        "ply_count": 4,
    }


def _sample_move(ply: int = 1, classification: str = "best", depth: int = 18) -> dict:
    return {
        "ply": ply,
        "move_number": (ply + 1) // 2,
        "color": "white" if ply % 2 == 1 else "black",
        "san": "e4" if ply == 1 else "e5",
        "uci": "e2e4" if ply == 1 else "e7e5",
        "fen_before": "rnbqkbnr/pppppppp/8/8/8/8/PPPPPPPP/RNBQKBNR w KQkq - 0 1",
        "fen_after": "rnbqkbnr/pppppppp/8/8/4P3/8/PPPP1PPP/RNBQKBNR b KQkq - 0 1",
        "clock_seconds": 300.0,
        "time_spent_seconds": 1.5,
        "eval_before_cp": 25,
        "mate_before": None,
        "eval_after_cp": 25,
        "mate_after": None,
        "win_pct_before": 52.3,
        "win_pct_after": 52.3,
        "win_loss": 0.0,
        "move_accuracy": 100.0,
        "best_uci": "e2e4",
        "best_san": "e4",
        "second_best_uci": "d2d4",
        "second_best_win_pct": 51.8,
        "best_pv": ["e2e4", "e7e5"],
        "played_pv": ["e2e4", "e7e5"],
        "classification": classification,
        "headline": "Book move",
        "explanation": "Standard opening move.",
        "tactical_tags": ["opening"],
        "analyzed_depth": depth,
    }


def test_store_upsert_deduplicates_and_lists_games(tmp_path: Path) -> None:
    store = Store(tmp_path / "test.db")
    g1, created1 = store.upsert_game(_sample_game("abc"))
    g2, created2 = store.upsert_game(_sample_game("abc"))
    store.upsert_game(_sample_game("def", white="Alice", black="Bob"))

    assert created1 is True
    assert created2 is False
    assert g1["id"] == g2["id"]

    all_games = store.list_games()
    assert len(all_games) == 2

    filtered = store.list_games(q="alice")
    assert len(filtered) == 1
    assert filtered[0]["white_player"] == "Alice"


def test_store_saves_review_and_updates_deep_review(tmp_path: Path) -> None:
    store = Store(tmp_path / "test.db")
    game, _ = store.upsert_game(_sample_game("r1"))

    review_id = store.save_review(
        game["id"],
        {
            "engine_name": "Stockfish 19",
            "depth": 18,
            "multipv": 2,
            "book_ply": 2,
            "eco": "C20",
            "opening_name": "King's Pawn Game",
            "white_accuracy": 91.5,
            "black_accuracy": 84.2,
            "white_acpl": 18.0,
            "black_acpl": 34.0,
            "summary": {"white": {"best": 1}, "black": {"mistake": 1}},
            "deep_reviewed": False,
        },
        [_sample_move(1, "book", 0), _sample_move(2, "mistake", 18)],
    )

    loaded = store.get_latest_review(game["id"])
    assert loaded is not None
    assert loaded["id"] == review_id
    assert len(loaded["moves"]) == 2
    assert loaded["moves"][1]["classification"] == "mistake"

    updated_move = _sample_move(2, "blunder", 26)
    updated_move["headline"] = "Blunder found at depth 26"
    store.update_move_reviews(
        review_id,
        [updated_move],
        summary={"white": {"best": 1}, "black": {"blunder": 1}},
        white_accuracy=91.5,
        black_accuracy=78.0,
        white_acpl=18.0,
        black_acpl=52.0,
        deep_reviewed=True,
    )

    reloaded = store.get_latest_review(game["id"])
    assert reloaded is not None
    assert reloaded["deep_reviewed"] is True
    assert reloaded["moves"][1]["classification"] == "blunder"
    assert reloaded["moves"][1]["analyzed_depth"] == 26
    assert reloaded["moves"][1]["headline"] == "Blunder found at depth 26"


def test_store_caches_deep_eval_and_persists_settings(tmp_path: Path) -> None:
    store = Store(tmp_path / "test.db")
    fen = "rnbqkbnr/pppppppp/8/8/4P3/8/PPPP1PPP/RNBQKBNR b KQkq - 0 1"
    lines = [{"multipv": 1, "cp": 22, "mate": None, "pv": ["e7e5"], "san_pv": ["e5"], "depth": 26}]
    store.save_deep_eval(fen, "Stockfish 19", 26, 3, lines)

    hit = store.get_deep_eval(fen, min_depth=24, multipv=3)
    assert hit is not None
    assert hit["depth"] == 26
    assert hit["lines"][0]["pv"] == ["e7e5"]
    assert store.get_deep_eval(fen, min_depth=30, multipv=3) is None

    store.update_settings({"threads": 4, "hash_mb": 512})
    assert store.get_settings()["threads"] == 4
    assert store.get_settings()["hash_mb"] == 512


def test_store_delete_game_cascades_reviews(tmp_path: Path) -> None:
    store = Store(tmp_path / "test.db")
    game, _ = store.upsert_game(_sample_game("del1"))
    store.save_review(
        game["id"],
        {
            "engine_name": "Stockfish 19",
            "depth": 18,
            "multipv": 2,
            "book_ply": 0,
            "eco": "A00",
            "opening_name": "Unknown",
            "white_accuracy": 80.0,
            "black_accuracy": 80.0,
            "white_acpl": 20.0,
            "black_acpl": 20.0,
            "summary": {},
            "deep_reviewed": False,
        },
        [_sample_move(1)],
    )
    assert store.delete_game(game["id"]) is True
    assert store.get_game(game["id"]) is None
    assert store.get_latest_review(game["id"]) is None
    assert store.delete_game(game["id"]) is False


def test_store_creates_future_drills_table(tmp_path: Path) -> None:
    store = Store(tmp_path / "test.db")
    tables = {
        row["name"]
        for row in store._conn.execute(
            "SELECT name FROM sqlite_master WHERE type='table'"
        ).fetchall()
    }
    assert {"games", "reviews", "move_reviews", "deep_evals", "drills", "woodpecker_cycles", "drill_attempts", "settings"} <= tables


def test_store_migrates_v01_drills_schema_and_runs_woodpecker(tmp_path: Path) -> None:
    import sqlite3

    db_path = tmp_path / "legacy.db"
    conn = sqlite3.connect(str(db_path))
    conn.execute(
        """
        CREATE TABLE drills (
            id INTEGER PRIMARY KEY AUTOINCREMENT,
            game_id INTEGER NOT NULL,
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
        )
        """
    )
    conn.commit()
    conn.close()

    store = Store(db_path)
    cols = {row["name"] for row in store._conn.execute("PRAGMA table_info(drills)").fetchall()}
    assert {"player_color", "played_uci", "played_san", "best_san", "classification", "headline", "last_reviewed_at"} <= cols

    game, _ = store.upsert_game(_sample_game("wp1"))
    d1, created = store.upsert_drill({
        "game_id": game["id"],
        "ply": 3,
        "fen": "rnbqkbnr/pppppppp/8/8/8/8/PPPPPPPP/RNBQKBNR w KQkq - 0 1",
        "solution_uci": "e2e4",
        "solution_pv": ["e2e4", "e7e5"],
        "pv_gap_win": 16.0,
        "tactical_tags": ["fork"],
        "player_color": "white",
        "played_uci": "a2a3",
        "played_san": "a3",
        "best_san": "e4",
        "classification": "blunder",
        "headline": "Allows fork",
    })
    assert created is True
    cycle = store.create_woodpecker_cycle("Opening Set", [d1["id"]])
    done_cycle = store.record_woodpecker_step(cycle["id"], solved=True, elapsed_ms=4200)
    assert done_cycle is not None
    assert done_cycle["status"] == "completed"
    assert done_cycle["solved_count"] == 1
    next_cycle = store.start_next_woodpecker_cycle(cycle["id"])
    assert next_cycle is not None
    assert next_cycle["cycle_number"] == 2


def test_store_position_evals_batch_and_no_downgrade(tmp_path: Path) -> None:
    store = Store(tmp_path / "test.db")
    fk1 = "rnbqkbnr/pppppppp/8/8/8/8/PPPPPPPP/RNBQKBNR w KQkq -"
    fk2 = "rnbqkbnr/pppppppp/8/8/4P3/8/PPPP1PPP/RNBQKBNR b KQkq -"

    store.save_position_evals_batch([
        {
            "fen_key": fk1,
            "engine_name": "Stockfish 19",
            "depth": 18,
            "nodes": 50000,
            "multipv": 2,
            "lines": [
                {"multipv": 1, "cp": 25, "mate": None, "depth": 18, "seldepth": 22, "nodes": 50000, "nps": 1000000, "pv": ["e2e4"], "san_pv": ["e4"]},
                {"multipv": 2, "cp": 20, "mate": None, "depth": 18, "seldepth": 20, "nodes": 50000, "nps": 1000000, "pv": ["d2d4"], "san_pv": ["d4"]},
            ],
        },
        {
            "fen_key": fk2,
            "engine_name": "Stockfish 19",
            "depth": 14,
            "nodes": 20000,
            "multipv": 1,
            "lines": [
                {"multipv": 1, "cp": 30, "mate": None, "depth": 14, "seldepth": 18, "nodes": 20000, "nps": 900000, "pv": ["e7e5"], "san_pv": ["e5"]},
            ],
        },
    ])

    fetched = store.get_position_evals_batch([fk1, fk2, "missing"])
    assert set(fetched.keys()) == {fk1, fk2}
    assert fetched[fk1]["multipv"] == 2
    assert fetched[fk1]["depth"] == 18

    # shallower single-PV entry must not overwrite deeper MultiPV=2 entry
    store.save_position_evals_batch([
        {
            "fen_key": fk1,
            "engine_name": "Stockfish 19",
            "depth": 12,
            "nodes": 10000,
            "multipv": 1,
            "lines": [
                {"multipv": 1, "cp": 10, "mate": None, "depth": 12, "seldepth": 14, "nodes": 10000, "nps": 900000, "pv": ["c2c4"], "san_pv": ["c4"]},
            ],
        },
        # higher MultiPV near the same depth upgrades fk2
        {
            "fen_key": fk2,
            "engine_name": "Stockfish 19",
            "depth": 13,
            "nodes": 25000,
            "multipv": 2,
            "lines": [
                {"multipv": 1, "cp": 32, "mate": None, "depth": 13, "seldepth": 18, "nodes": 25000, "nps": 900000, "pv": ["c7c5"], "san_pv": ["c5"]},
                {"multipv": 2, "cp": 28, "mate": None, "depth": 13, "seldepth": 17, "nodes": 25000, "nps": 900000, "pv": ["e7e5"], "san_pv": ["e5"]},
            ],
        },
    ])
    after = store.get_position_evals_batch([fk1, fk2])
    assert after[fk1]["depth"] == 18
    assert after[fk1]["multipv"] == 2
    assert after[fk2]["multipv"] == 2
    assert after[fk2]["depth"] == 13


