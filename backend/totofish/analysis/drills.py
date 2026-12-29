from __future__ import annotations

from datetime import datetime, timedelta, timezone
from typing import Any

import chess

DRILL_GRADES = ("blunder", "mistake", "missed_win")


def extract_drills_from_review(
    game: dict[str, Any],
    review: dict[str, Any],
    player: str | None = None,
    min_pv_gap_win: float = 8.0,
) -> list[dict[str, Any]]:
    """Build MultiPV-2 verified puzzles from blunders/mistakes where one move clearly wins."""
    handle = player.strip().lower() if player else None
    moves: list[dict[str, Any]] = review.get("moves") or []
    drills: list[dict[str, Any]] = []

    for m in moves:
        if m.get("classification") not in DRILL_GRADES:
            continue
        side = m.get("color")
        if handle:
            side_player = game["white_player"] if side == "white" else game["black_player"]
            if side_player.lower() != handle:
                continue

        best_uci = m.get("best_uci")
        second_win = m.get("second_best_win_pct")
        if not best_uci or best_uci == m.get("uci") or second_win is None:
            continue

        pv_gap = float(m["win_pct_before"]) - float(second_win)
        if pv_gap < min_pv_gap_win:
            continue

        try:
            board = chess.Board(m["fen_before"])
            best_move = chess.Move.from_uci(best_uci)
        except ValueError:
            continue
        if best_move not in board.legal_moves:
            continue

        solution_pv = list(m.get("best_pv") or [best_uci])[:6]
        if solution_pv[0] != best_uci:
            solution_pv = [best_uci]

        drills.append({
            "game_id": game["id"],
            "ply": m["ply"],
            "fen": m["fen_before"],
            "solution_uci": best_uci,
            "solution_pv": solution_pv,
            "pv_gap_win": round(pv_gap, 1),
            "tactical_tags": list(m.get("tactical_tags") or []),
            "player_color": side,
            "played_uci": m.get("uci"),
            "played_san": m.get("san"),
            "best_san": m.get("best_san") or board.san(best_move),
            "classification": m.get("classification"),
            "headline": m.get("headline") or "",
        })
    return drills


def compute_sm2(
    *,
    reps: int,
    interval_days: float,
    ease_factor: float,
    lapses: int,
    solved: bool,
    elapsed_ms: int = 0,
    now: datetime | None = None,
) -> dict[str, Any]:
    """Update SM-2 spaced repetition state after a drill attempt."""
    ts = now or datetime.now(timezone.utc)
    ef = max(1.3, float(ease_factor or 2.5))
    reps_i = int(reps or 0)
    lapses_i = int(lapses or 0)
    interval = float(interval_days or 0.0)

    if solved:
        # reward fast clean solves slightly more than slow solves
        quality = 5 if elapsed_ms and elapsed_ms <= 15000 else 4
        if reps_i == 0:
            next_interval = 1.0
        elif reps_i == 1:
            next_interval = 6.0
        else:
            next_interval = round(max(1.0, interval * ef), 2)
        next_reps = reps_i + 1
        next_ef = round(max(1.3, ef + (0.1 - (5 - quality) * (0.08 + (5 - quality) * 0.02))), 2)
        next_lapses = lapses_i
        due_dt = ts + timedelta(days=next_interval)
    else:
        next_reps = 0
        next_interval = 0.0
        next_ef = round(max(1.3, ef - 0.2), 2)
        next_lapses = lapses_i + 1
        due_dt = ts + timedelta(hours=4)

    return {
        "reps": next_reps,
        "interval_days": next_interval,
        "ease_factor": next_ef,
        "lapses": next_lapses,
        "due_at": due_dt.isoformat(timespec="seconds").replace("+00:00", "Z"),
    }
