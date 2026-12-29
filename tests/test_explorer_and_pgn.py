from pathlib import Path

import chess
import httpx

from totofish.analysis.diagnostics import summarize_woodpecker_groups
from totofish.analysis.explorer import count_pieces, lookup_opening_explorer, lookup_tablebase, query_personal_explorer
from totofish.analysis.reviewer import export_annotated_pgn
from totofish.db.store import Store


def test_count_pieces_and_tablebase_graceful_fallback() -> None:
    assert count_pieces(chess.STARTING_FEN) == 32
    endgame_fen = "4k3/8/8/8/8/8/4P3/4K3 w - - 0 1"
    assert count_pieces(endgame_fen) == 3
    assert lookup_tablebase(chess.STARTING_FEN) is None

    def ok_handler(_: httpx.Request) -> httpx.Response:
        return httpx.Response(
            200,
            json={"category": "win", "dtm": 43, "dtz": 9, "moves": [{"uci": "e1d2", "san": "Kd2", "category": "loss", "dtz": -8, "dtm": -42}]},
        )

    tb = lookup_tablebase(endgame_fen, transport=httpx.MockTransport(ok_handler))
    assert tb is not None and tb["available"] is True
    assert tb["category"] == "win"
    assert tb["moves"][0]["san"] == "Kd2"

    def fail_handler(_: httpx.Request) -> httpx.Response:
        raise httpx.ConnectError("offline")

    tb_off = lookup_tablebase(endgame_fen, transport=httpx.MockTransport(fail_handler))
    assert tb_off is not None and tb_off["available"] is False


def test_opening_explorer_and_personal_explorer(tmp_path: Path) -> None:
    def handler(_: httpx.Request) -> httpx.Response:
        return httpx.Response(
            200,
            json={
                "white": 100,
                "draws": 50,
                "black": 50,
                "opening": {"eco": "C20", "name": "King's Pawn Game"},
                "moves": [{"uci": "e7e5", "san": "e5", "white": 40, "draws": 20, "black": 20, "averageRating": 2500}],
            },
        )

    res = lookup_opening_explorer(chess.STARTING_FEN, source="masters", transport=httpx.MockTransport(handler))
    assert res["available"] is True
    assert res["moves"][0]["total"] == 80

    store = Store(tmp_path / "exp.db")
    g, _ = store.upsert_game({
        "source": "pgn",
        "pgn_hash": "exp-1",
        "white_player": "Alice",
        "black_player": "Bob",
        "result": "1-0",
        "pgn": "1. e4 e5 1-0",
        "ply_count": 2,
    })
    store.save_review(
        g["id"],
        {"engine_name": "SF", "depth": 10, "white_accuracy": 95.0, "black_accuracy": 90.0},
        [{
            "ply": 1,
            "move_number": 1,
            "color": "white",
            "san": "e4",
            "uci": "e2e4",
            "fen_before": chess.STARTING_FEN,
            "fen_after": "rnbqkbnr/pppppppp/8/8/4P3/8/PPPP1PPP/RNBQKBNR b KQkq - 0 1",
            "win_pct_before": 52.0,
            "win_pct_after": 52.0,
            "win_loss": 0.0,
            "move_accuracy": 100.0,
            "classification": "book",
            "headline": "Book move",
            "explanation": "Standard.",
        }],
    )
    personal = query_personal_explorer(store, chess.STARTING_FEN)
    assert personal["white"] == 1
    assert personal["moves"][0]["san"] == "e4"
    assert personal["recent_games"][0]["game_id"] == g["id"]


def test_export_annotated_pgn_includes_eval_clk_nag_and_variation() -> None:
    board = chess.Board()
    board.push_san("f3")
    board.push_san("e5")
    fen_g4 = board.fen()
    game = {
        "white_player": "Alice",
        "black_player": "Bob",
        "result": "0-1",
        "played_at": "2026-12-29T10:00:00Z",
        "url": "https://example.com/1",
        "eco": "A00",
        "opening_name": "Barnes Opening",
    }
    review = {
        "engine_name": "Stockfish 19",
        "depth": 16,
        "moves": [
            {
                "ply": 1, "move_number": 1, "color": "white", "san": "f3", "uci": "f2f3",
                "fen_before": chess.STARTING_FEN, "clock_seconds": 300.0,
                "eval_after_cp": -50, "mate_after": None, "classification": "inaccuracy",
                "headline": "Inaccuracy", "explanation": "Weakens kingside.", "best_pv": ["e2e4", "e7e5"],
            },
            {
                "ply": 2, "move_number": 1, "color": "black", "san": "e5", "uci": "e7e5",
                "fen_before": "rnbqkbnr/pppppppp/8/8/8/5P2/PPPPP1PP/RNBQKBNR b KQkq - 0 1", "clock_seconds": 298.0,
                "eval_after_cp": -55, "mate_after": None, "classification": "best",
                "headline": "Best move", "explanation": "Strong center.", "best_pv": ["e7e5"],
            },
            {
                "ply": 3, "move_number": 2, "color": "white", "san": "g4", "uci": "g2g4",
                "fen_before": fen_g4, "clock_seconds": 295.0,
                "eval_after_cp": None, "mate_after": -1, "classification": "blunder",
                "headline": "Allows mate in 1", "explanation": "Walks into Qh4#.", "best_pv": ["e2e4", "d7d5"],
            },
        ],
    }
    out = export_annotated_pgn(game, review)
    assert '[Annotator "TotoFish (Stockfish 19 d16)"]' in out
    assert "[%eval -0.50]" in out
    assert "[%eval #-1]" in out
    assert "[%clk 0:04:55]" in out
    assert "$4" in out
    compact = " ".join(out.split())
    assert "( 1. e4 e5 )" in compact
    assert "( 2. e4 d5 )" in compact


def test_woodpecker_groups_compute_speedup() -> None:
    cycles = [
        {"id": 1, "name": "Forks", "cycle_number": 1, "status": "completed", "solved_count": 6, "failed_count": 4, "total_elapsed_ms": 100000, "drill_ids": list(range(10)), "theme_tag": "fork"},
        {"id": 2, "name": "Forks", "cycle_number": 2, "status": "completed", "solved_count": 9, "failed_count": 1, "total_elapsed_ms": 50000, "drill_ids": list(range(10)), "theme_tag": "fork"},
    ]
    groups = summarize_woodpecker_groups(cycles)
    assert len(groups) == 1
    assert groups[0]["cycles"][1]["accuracy_pct"] == 90.0
    assert groups[0]["cycles"][1]["speedup_pct"] == 50.0
