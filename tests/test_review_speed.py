from __future__ import annotations

from pathlib import Path

from totofish.analysis.explainer import RuleBasedExplainer
from totofish.analysis.openings import OpeningBook
from totofish.analysis.reviewer import review_game
from totofish.config import AppPaths, EngineSettings
from totofish.db.store import Store
from totofish.engine.uci import EngineLine, StockfishService


class _RecordingMockEngine:
    engine_name = "MockFish"
    review_workers = 4

    def __init__(self, evals_by_fen: dict[str, list[EngineLine]]) -> None:
        self.evals_by_fen = evals_by_fen
        self.calls: list[tuple[str, int, int, int | None]] = []

    def analyze_position(self, fen: str, depth: int, multipv: int = 2) -> list[EngineLine]:
        self.calls.append((fen, depth, multipv, None))
        return self.evals_by_fen.get(fen, [EngineLine(1, 0, None, depth, depth, 1000, 100000, [], [])])[:multipv]

    def analyze_batch(self, batches, on_item=None, cancel_event=None):
        out = {}
        for batch in batches:
            for key, fen, depth, multipv, node_limit in batch:
                self.calls.append((fen, depth, multipv, node_limit))
                lines = self.evals_by_fen.get(
                    fen,
                    [EngineLine(1, 0, None, depth, depth, node_limit or 1000, 100000, [], [])],
                )[:multipv]
                out[key] = lines
                if on_item:
                    on_item(key, lines)
        return out


def _line(mpv: int, cp: int | None, mate: int | None, depth: int, pv: list[str], nodes: int = 50_000) -> EngineLine:
    return EngineLine(
        multipv=mpv,
        cp=cp,
        mate=mate,
        depth=depth,
        seldepth=depth + 2,
        nodes=nodes,
        nps=1_000_000,
        pv=pv,
        san_pv=pv,
    )


def test_review_skips_forced_single_legal_move_and_propagates_child_eval() -> None:
    # black has only one legal reply (1... Kh7) after 1. Ra8+
    pgn = """
[Event "Forced"]
[White "W"]
[Black "B"]
[Result "*"]
[FEN "6k1/R7/5K2/8/8/8/8/8 w - - 0 1"]
[SetUp "1"]

1. Ra8+ Kh7 2. Rb8 *
"""
    from totofish.importers.pgn import parse_pgn_game

    parsed = parse_pgn_game(pgn)
    assert parsed is not None and len(parsed["moves"]) == 3

    engine = _RecordingMockEngine({})
    meta, moves = review_game(
        {"pgn": pgn, "source": "pgn"},
        engine,
        OpeningBook.default(),
        RuleBasedExplainer(),
        mode="fast",
    )
    assert meta["summary"]["timing"]["forced_skips"] >= 1
    assert len(moves) == 3
    # ply 2 (1... Kh7) was forced so engine was not called for its fen_before
    forced_fen = moves[1]["fen_before"]
    assert all(fen != forced_fen for fen, _, _, _ in engine.calls)


def test_two_pass_runs_multipv2_only_on_candidates() -> None:
    pgn = """
[Event "TwoPass"]
[White "W"]
[Black "B"]
[Result "0-1"]

1. e4 e5 2. Nf3 Nc6 3. Bc4 Bc5 4. d3 Nf6 5. g4 d6 6. c3 Bxg4 0-1
"""
    from totofish.importers.pgn import parse_pgn_game

    parsed = parse_pgn_game(pgn)
    assert parsed is not None
    moves = parsed["moves"]
    # keep eval steady at +10 before 5. g4, drop to -350 after 5. g4, and stay -350 through the end
    evals: dict[str, list[EngineLine]] = {}
    for idx, m in enumerate(moves):
        if idx < 8:
            evals[m["fen_before"]] = [_line(1, 10, None, 18, ["a2a3", "a7a6"])]
        elif idx == 8:
            evals[m["fen_before"]] = [
                _line(1, 30, None, 18, ["e1g1", "d7d6"]),
                _line(2, 20, None, 16, ["c2c3", "d7d6"]),
            ]
        else:
            evals[m["fen_before"]] = [_line(1, -350, None, 18, ["a7a6"])]
    evals[moves[-1]["fen_after"]] = [_line(1, -350, None, 18, ["h2h3"])]

    engine = _RecordingMockEngine(evals)
    meta, reviews = review_game(
        {"pgn": pgn, "source": "pgn"},
        engine,
        OpeningBook.default(),
        RuleBasedExplainer(),
        mode="fast",
    )
    pass2_calls = [c for c in engine.calls if c[2] == 2]
    assert len(pass2_calls) == 1
    assert pass2_calls[0][0] == moves[8]["fen_before"]  # 5. g4
    assert reviews[8]["classification"] == "blunder"
    assert meta["summary"]["timing"]["pass2_positions"] == 1


def test_real_stockfish_ultra_mode_and_eval_cache_speed(tmp_path: Path) -> None:
    paths = AppPaths(
        data_dir=tmp_path,
        db_path=tmp_path / "speed.db",
        bin_dir=AppPaths.default().bin_dir,
    )
    store = Store(paths.db_path)
    settings = EngineSettings(review_mode="ultra")
    engine = StockfishService(settings, paths.bin_dir)
    if engine.binary_path is None:
        store.close()
        return
    try:
        pgn = """
[Event "Speed"]
[White "W"]
[Black "B"]
[Result "1-0"]

1. e4 e5 2. Nf3 Nc6 3. Bb5 a6 4. Ba4 Nf6 5. O-O Be7 6. Re1 b5 7. Bb3 d6 8. c3 O-O 9. h3 Na5 10. Bc2 c5 1-0
"""
        game, _ = store.upsert_game(
            {
                "source": "pgn",
                "pgn_hash": "spd-1",
                "white_player": "W",
                "black_player": "B",
                "result": "1-0",
                "pgn": pgn,
                "ply_count": 20,
            }
        )
        openings = OpeningBook.default()
        explainer = RuleBasedExplainer()

        # cold cache run populates position_evals
        meta1, moves1 = review_game(game, engine, openings, explainer, mode="ultra", eval_cache=store)
        assert len(moves1) == 20
        assert meta1["summary"]["timing"]["elapsed_ms"] > 0

        # warm cache run reuses every position from SQLite
        meta2, moves2 = review_game(game, engine, openings, explainer, mode="ultra", eval_cache=store)
        assert len(moves2) == 20
        assert meta2["summary"]["timing"]["cache_hits"] > 0
        assert meta2["summary"]["timing"]["elapsed_ms"] < 500
    finally:
        engine.close()
        store.close()
