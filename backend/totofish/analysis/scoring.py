from __future__ import annotations

import math
from typing import Literal

Classification = Literal[
    "book",
    "brilliant",
    "great",
    "best",
    "excellent",
    "good",
    "inaccuracy",
    "mistake",
    "missed_win",
    "blunder",
]

CP_CLAMP_WIN_PCT = 4000
CP_CLAMP_ACPL = 1000


def eval_to_win_pct(cp: int | None, mate: int | None) -> float:
    """Convert White-perspective centipawn or mate score into Lichess win% [0, 100]."""
    if mate is not None:
        if mate > 0:
            return 100.0
        if mate < 0:
            return 0.0
        return 50.0
    if cp is None:
        return 50.0
    clamped = max(-CP_CLAMP_WIN_PCT, min(CP_CLAMP_WIN_PCT, cp))
    return 50.0 + 50.0 * (2.0 / (1.0 + math.exp(-0.00368208 * clamped)) - 1.0)


def mover_win_pct(white_win_pct: float, is_white: bool) -> float:
    return white_win_pct if is_white else 100.0 - white_win_pct


def move_accuracy(win_before: float, win_after: float) -> float:
    """Lichess per-move accuracy curve based on mover win-probability drop."""
    delta = win_before - win_after
    if delta <= 1e-6:
        return 100.0
    raw = 103.1668 * math.exp(-0.04354 * delta) - 3.1669
    return max(0.0, min(100.0, raw))


def _window_volatility(win_pcts: list[float], index: int, radius: int = 2) -> float:
    lo = max(0, index - radius)
    hi = min(len(win_pcts), index + radius + 1)
    window = win_pcts[lo:hi]
    if len(window) <= 1:
        return 2.0
    mean = sum(window) / len(window)
    variance = sum((v - mean) ** 2 for v in window) / len(window)
    return max(0.5, min(12.0, math.sqrt(variance)))


def game_accuracy(win_pcts: list[float], move_accuracies: list[float]) -> float:
    """Blend volatility-weighted mean and guarded harmonic mean (Lichess style)."""
    if not move_accuracies:
        return 0.0
    total_w = 0.0
    weighted_sum = 0.0
    harmonic_denom = 0.0
    for i, acc in enumerate(move_accuracies):
        w = _window_volatility(win_pcts, i)
        total_w += w
        weighted_sum += w * acc
        # clamp floor at 1.0 so one 0% blunder doesn't collapse the whole harmonic mean
        harmonic_denom += 1.0 / max(acc, 1.0)
    weighted_mean = weighted_sum / total_w if total_w > 0 else 0.0
    harmonic_mean = len(move_accuracies) / harmonic_denom if harmonic_denom > 0 else 0.0
    return round(max(0.0, min(100.0, 0.5 * (weighted_mean + harmonic_mean))), 1)


def clamp_cp_for_acpl(cp: int | None, mate: int | None) -> int:
    if mate is not None:
        if mate > 0:
            return CP_CLAMP_ACPL
        if mate < 0:
            return -CP_CLAMP_ACPL
        return 0
    if cp is None:
        return 0
    return max(-CP_CLAMP_ACPL, min(CP_CLAMP_ACPL, cp))


def compute_acpl(cp_losses: list[int]) -> float:
    if not cp_losses:
        return 0.0
    capped = [max(0, min(CP_CLAMP_ACPL, loss)) for loss in cp_losses]
    return round(sum(capped) / len(capped), 1)


def classify_move(
    *,
    played_uci: str,
    best_uci: str | None,
    mover_win_before: float,
    mover_win_after: float,
    mate_before: int | None,
    mate_after: int | None,
    pv_gap_win: float = 0.0,
    is_book: bool = False,
    is_sacrifice: bool = False,
) -> Classification:
    """Assign a move grade using mover win-probability loss and tactical flags."""
    if is_book:
        return "book"

    win_loss = max(0.0, mover_win_before - mover_win_after)
    is_top = best_uci is not None and played_uci == best_uci

    if (is_top or win_loss <= 1.5) and is_sacrifice and mover_win_before < 85.0 and mover_win_after >= 55.0:
        if pv_gap_win >= 5.0:
            return "brilliant"

    if (is_top or win_loss <= 1.5) and pv_gap_win >= 12.0 and mover_win_before < 90.0:
        return "great"

    # trust Stockfish's own top choice even if depth horizon noise shifted eval slightly
    if is_top:
        return "best"

    # allowing a forced mate when none existed before is always a blunder
    if mate_after is not None and mate_after < 0 and (mate_before is None or mate_before >= 0):
        return "blunder"

    if mover_win_before >= 75.0 and 35.0 <= mover_win_after < 58.0 and win_loss >= 15.0:
        return "missed_win"

    if win_loss > 20.0:
        return "blunder"
    if win_loss > 10.0:
        return "mistake"
    if win_loss > 5.0:
        return "inaccuracy"
    if win_loss > 2.5:
        return "good"
    if win_loss > 0.5:
        return "excellent"
    return "best"
