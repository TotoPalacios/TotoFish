from totofish.analysis.diagnostics import compute_diagnostics


def _mk_move(
    ply: int,
    color: str,
    san: str,
    cls: str,
    eval_after_cp: int,
    win_before: float,
    win_after: float,
    clock: float | None = 120.0,
    spent: float | None = 5.0,
    tags: list[str] | None = None,
) -> dict:
    return {
        "ply": ply,
        "move_number": (ply + 1) // 2,
        "color": color,
        "san": san,
        "uci": "e2e4",
        "fen_before": "rnbqkbnr/pppppppp/8/8/8/8/PPPPPPPP/RNBQKBNR w KQkq - 0 1",
        "fen_after": "rnbqkbnr/pppppppp/8/8/4P3/8/PPPP1PPP/RNBQKBNR b KQkq - 0 1",
        "clock_seconds": clock,
        "time_spent_seconds": spent,
        "eval_before_cp": eval_after_cp,
        "mate_before": None,
        "eval_after_cp": eval_after_cp,
        "mate_after": None,
        "win_pct_before": win_before,
        "win_pct_after": win_after,
        "win_loss": max(0.0, win_before - win_after),
        "move_accuracy": 95.0 if cls == "best" else 20.0,
        "classification": cls,
        "headline": f"{cls} on {san}",
        "explanation": "details",
        "tactical_tags": tags or [],
    }


def test_diagnostics_aggregates_openings_time_trouble_blown_wins_and_themes() -> None:
    bundle = {
        "game": {
            "id": 42,
            "white_player": "PALACI0S",
            "black_player": "Rival",
            "result": "0-1",
            "eco": "C20",
            "opening_name": "King's Pawn Game",
            "played_at": "2026-12-29T18:00:00Z",
        },
        "review": {
            "id": 1,
            "book_ply": 2,
            "eco": "C20",
            "opening_name": "King's Pawn Game",
            "white_accuracy": 74.0,
            "black_accuracy": 88.0,
            "white_acpl": 45.0,
            "black_acpl": 22.0,
        },
        "moves": [
            _mk_move(1, "white", "e4", "book", 20, 52.0, 52.0, clock=299.0, spent=1.0),
            _mk_move(2, "black", "e5", "book", 20, 48.0, 48.0, clock=298.0, spent=2.0),
            _mk_move(3, "white", "Qh5", "best", 350, 84.0, 84.0, clock=200.0, spent=5.0),
            _mk_move(4, "black", "Nc6", "mistake", 350, 16.0, 16.0, clock=190.0, spent=10.0, tags=["hanging_piece"]),
            _mk_move(
                5,
                "white",
                "g4",
                "blunder",
                -400,
                84.0,
                18.0,
                clock=22.0,
                spent=2.0,
                tags=["hanging_piece", "fork"],
            ),
        ],
    }

    res = compute_diagnostics(total_games=3, bundles=[bundle], player="palaci0s")
    assert res["overview"]["total_games"] == 3
    assert res["overview"]["reviewed_games"] == 1
    assert res["overview"]["unreviewed_games"] == 2
    assert res["overview"]["losses"] == 1

    assert len(res["opening_bleed"]) == 1
    assert res["opening_bleed"][0]["eco"] == "C20"
    assert res["opening_bleed"][0]["avg_eval_cp_at_exit"] == -400.0

    lt30 = next(b for b in res["time_trouble"]["clock_buckets"] if b["key"] == "lt_30s")
    assert lt30["moves"] == 1
    assert lt30["blunders"] == 1
    assert lt30["blunder_rate_pct"] == 100.0
    assert res["time_trouble"]["worst_moves"][0]["san"] == "g4"

    assert len(res["blown_wins"]) == 1
    assert res["blown_wins"][0]["slip_san"] == "g4"
    assert res["blown_wins"][0]["peak_win_pct"] == 84.0

    tags = {t["tag"]: t["count"] for t in res["tactical_themes"]}
    assert tags["hanging_piece"] == 1
    assert tags["fork"] == 1
