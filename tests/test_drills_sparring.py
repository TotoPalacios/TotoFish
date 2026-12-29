from datetime import datetime, timezone

import chess

from totofish.analysis.drills import compute_sm2, extract_drills_from_review


def test_extract_drills_requires_multipv_gap_and_legal_best_move() -> None:
    board = chess.Board()
    board.push_san("f3")
    board.push_san("e5")
    fen_before = board.fen()

    game = {"id": 7, "white_player": "PALACI0S", "black_player": "Rival"}
    review = {
        "moves": [
            {
                "ply": 3,
                "color": "white",
                "san": "g4",
                "uci": "g2g4",
                "fen_before": fen_before,
                "win_pct_before": 48.0,
                "second_best_win_pct": 30.0,
                "best_uci": "e2e4",
                "best_san": "e4",
                "best_pv": ["e2e4", "d7d5"],
                "classification": "blunder",
                "headline": "Allows mate in 1",
                "tactical_tags": ["mate_allowed"],
            },
            {
                # small gap between 1st and 2nd best -> skipped
                "ply": 5,
                "color": "white",
                "san": "a3",
                "uci": "a2a3",
                "fen_before": fen_before,
                "win_pct_before": 48.0,
                "second_best_win_pct": 44.0,
                "best_uci": "e2e4",
                "best_san": "e4",
                "best_pv": ["e2e4"],
                "classification": "mistake",
                "headline": "Mistake",
                "tactical_tags": ["positional"],
            },
        ]
    }

    drills = extract_drills_from_review(game, review, player="palaci0s", min_pv_gap_win=12.0)
    assert len(drills) == 1
    assert drills[0]["solution_uci"] == "e2e4"
    assert drills[0]["pv_gap_win"] == 18.0
    assert drills[0]["player_color"] == "white"


def test_compute_sm2_advances_and_resets_on_failure() -> None:
    now = datetime(2026, 12, 29, 12, 0, tzinfo=timezone.utc)
    s1 = compute_sm2(reps=0, interval_days=0, ease_factor=2.5, lapses=0, solved=True, elapsed_ms=8000, now=now)
    assert s1["reps"] == 1
    assert s1["interval_days"] == 1.0
    assert s1["due_at"] == "2026-12-30T12:00:00Z"

    s2 = compute_sm2(
        reps=s1["reps"],
        interval_days=s1["interval_days"],
        ease_factor=s1["ease_factor"],
        lapses=s1["lapses"],
        solved=True,
        elapsed_ms=20000,
        now=now,
    )
    assert s2["reps"] == 2
    assert s2["interval_days"] == 6.0

    miss = compute_sm2(
        reps=s2["reps"],
        interval_days=s2["interval_days"],
        ease_factor=s2["ease_factor"],
        lapses=s2["lapses"],
        solved=False,
        elapsed_ms=5000,
        now=now,
    )
    assert miss["reps"] == 0
    assert miss["interval_days"] == 0.0
    assert miss["lapses"] == 1
    assert miss["due_at"] == "2026-12-29T16:00:00Z"
