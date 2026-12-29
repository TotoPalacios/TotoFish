from __future__ import annotations

from collections import Counter
import threading
from typing import Any, Callable, Protocol

import chess

from totofish.analysis.explainer import MoveExplainer, is_piece_sacrifice
from totofish.analysis.openings import OpeningBook
from totofish.analysis.scoring import (
    clamp_cp_for_acpl,
    classify_move,
    compute_acpl,
    eval_to_win_pct,
    game_accuracy,
    move_accuracy,
    mover_win_pct,
)
from totofish.engine.uci import EngineLine
from totofish.importers.pgn import parse_pgn_game

KEY_GRADES = ("brilliant", "great", "blunder", "missed_win", "mistake")


class ReviewCancelledError(Exception):
    """Raised when a caller cancels an in-flight game review."""


class PositionAnalyzer(Protocol):
    engine_name: str

    def analyze_position(self, fen: str, depth: int, multipv: int = 2) -> list[EngineLine]: ...


def _mover_mate(mate_white: int | None, is_white: bool) -> int | None:
    if mate_white is None:
        return None
    return mate_white if is_white else -mate_white


def _build_move_record(
    *,
    move_meta: dict[str, Any],
    lines_before: list[EngineLine],
    lines_after: list[EngineLine],
    is_book: bool,
    opening_name: str,
    explainer: MoveExplainer,
    analyzed_depth: int,
) -> dict[str, Any]:
    is_white = move_meta["color"] == "white"
    board_before = chess.Board(move_meta["fen_before"])
    played_move = chess.Move.from_uci(move_meta["uci"])

    top_before = lines_before[0] if lines_before else None
    second_before = lines_before[1] if len(lines_before) > 1 else None
    top_after = lines_after[0] if lines_after else None

    eval_before_cp = top_before.cp if top_before else None
    mate_before = top_before.mate if top_before else None
    eval_after_cp = top_after.cp if top_after else None
    mate_after = top_after.mate if top_after else None

    white_win_before = eval_to_win_pct(eval_before_cp, mate_before)
    white_win_after = eval_to_win_pct(eval_after_cp, mate_after)
    win_before = mover_win_pct(white_win_before, is_white)
    win_after = mover_win_pct(white_win_after, is_white)
    win_loss = max(0.0, win_before - win_after)
    acc = move_accuracy(win_before, win_after)

    best_uci = top_before.pv[0] if top_before and top_before.pv else None
    best_san = None
    best_move_obj = None
    if best_uci:
        try:
            candidate = chess.Move.from_uci(best_uci)
            if candidate in board_before.legal_moves:
                best_move_obj = candidate
                best_san = board_before.san(candidate)
        except ValueError:
            pass

    second_uci = second_before.pv[0] if second_before and second_before.pv else None
    second_win = (
        mover_win_pct(eval_to_win_pct(second_before.cp, second_before.mate), is_white)
        if second_before
        else None
    )
    pv_gap = max(0.0, win_before - second_win) if second_win is not None else 0.0

    mate_before_m = _mover_mate(mate_before, is_white)
    mate_after_m = _mover_mate(mate_after, is_white)
    allows_mate = mate_after_m is not None and mate_after_m < 0 and (mate_before_m is None or mate_before_m >= 0)
    # named blunder lines like Fool's Mate appear in ECO TSVs, so never excuse forced mates or big drops as book
    effective_book = is_book and not allows_mate and win_loss <= 10.0

    best_pv = list(top_before.pv) if top_before else []
    played_pv = [move_meta["uci"]] + (list(top_after.pv) if top_after else [])
    sacrifice = (not effective_book) and is_piece_sacrifice(board_before, played_move, played_pv)

    classification = classify_move(
        played_uci=move_meta["uci"],
        best_uci=best_uci,
        mover_win_before=win_before,
        mover_win_after=win_after,
        mate_before=mate_before_m,
        mate_after=mate_after_m,
        pv_gap_win=pv_gap,
        is_book=effective_book,
        is_sacrifice=sacrifice,
    )

    exp = explainer.explain(
        board_before=board_before,
        played_move=played_move,
        best_move=best_move_obj,
        best_pv=best_pv,
        played_pv=played_pv,
        classification=classification,
        eval_before_cp=eval_before_cp,
        mate_before=mate_before_m,
        eval_after_cp=eval_after_cp,
        mate_after=mate_after_m,
        win_loss=win_loss,
        pv_gap_win=pv_gap,
        opening_name=opening_name or None,
        is_sacrifice=sacrifice,
    )

    return {
        **move_meta,
        "eval_before_cp": eval_before_cp,
        "mate_before": mate_before,
        "eval_after_cp": eval_after_cp,
        "mate_after": mate_after,
        "win_pct_before": round(win_before, 2),
        "win_pct_after": round(win_after, 2),
        "win_loss": round(win_loss, 2),
        "move_accuracy": round(acc, 1),
        "best_uci": best_uci,
        "best_san": best_san,
        "second_best_uci": second_uci,
        "second_best_win_pct": round(second_win, 2) if second_win is not None else None,
        "best_pv": best_pv,
        "played_pv": played_pv,
        "classification": classification,
        "headline": exp.headline,
        "explanation": exp.detail,
        "tactical_tags": exp.tags,
        "analyzed_depth": analyzed_depth,
    }


def summarize_moves(move_reviews: list[dict[str, Any]]) -> tuple[float, float, float, float, dict[str, Any]]:
    sides: dict[str, dict[str, Any]] = {
        "white": {"wins": [], "accs": [], "cp_losses": [], "counts": Counter()},
        "black": {"wins": [], "accs": [], "cp_losses": [], "counts": Counter()},
    }
    for m in move_reviews:
        side = sides[m["color"]]
        side["counts"][m["classification"]] += 1
        if m["classification"] == "book":
            continue
        side["wins"].append(m["win_pct_before"])
        side["accs"].append(m["move_accuracy"])
        is_white = m["color"] == "white"
        before_cp = clamp_cp_for_acpl(m["eval_before_cp"], m["mate_before"])
        after_cp = clamp_cp_for_acpl(m["eval_after_cp"], m["mate_after"])
        loss = (before_cp - after_cp) if is_white else (after_cp - before_cp)
        side["cp_losses"].append(max(0, loss))

    white_acc = game_accuracy(sides["white"]["wins"], sides["white"]["accs"]) if sides["white"]["accs"] else 100.0
    black_acc = game_accuracy(sides["black"]["wins"], sides["black"]["accs"]) if sides["black"]["accs"] else 100.0
    white_acpl = compute_acpl(sides["white"]["cp_losses"])
    black_acpl = compute_acpl(sides["black"]["cp_losses"])

    key_moments = sorted(
        [m for m in move_reviews if m["classification"] in KEY_GRADES],
        key=lambda m: (
            0 if m["classification"] in ("brilliant", "blunder") else 1,
            -m["win_loss"],
        ),
    )[:8]
    summary = {
        "white": dict(sides["white"]["counts"]),
        "black": dict(sides["black"]["counts"]),
        "key_moments": [
            {
                "ply": m["ply"],
                "move_number": m["move_number"],
                "color": m["color"],
                "san": m["san"],
                "classification": m["classification"],
                "win_loss": m["win_loss"],
                "headline": m["headline"],
            }
            for m in key_moments
        ],
    }
    return white_acc, black_acc, white_acpl, black_acpl, summary


def review_game(
    game: dict[str, Any],
    engine: PositionAnalyzer,
    openings: OpeningBook,
    explainer: MoveExplainer,
    depth: int = 18,
    on_progress: Callable[[int, int, dict[str, Any] | None], None] | None = None,
    cancel_event: threading.Event | None = None,
    llm_narrator: Any | None = None,
) -> tuple[dict[str, Any], list[dict[str, Any]]]:
    parsed = parse_pgn_game(game["pgn"], source=game.get("source", "pgn"))
    if parsed is None or not parsed["moves"]:
        raise ValueError("Game PGN contains no playable moves.")

    moves_meta: list[dict[str, Any]] = parsed["moves"]
    moves_uci = [m["uci"] for m in moves_meta]
    opening = openings.detect_opening(moves_uci)
    total = len(moves_meta)

    # evaluate each unique position once so adjacent plies share evals and the chart has no flat gaps
    positions: dict[int, list[EngineLine]] = {}
    needed_indices = list(range(0, total + 1))

    for step, pos_idx in enumerate(needed_indices, start=1):
        if cancel_event is not None and cancel_event.is_set():
            raise ReviewCancelledError("Review cancelled.")
        fen = moves_meta[pos_idx]["fen_before"] if pos_idx < total else moves_meta[total - 1]["fen_after"]
        positions[pos_idx] = engine.analyze_position(fen, depth=depth, multipv=2)
        if on_progress:
            on_progress(step, len(needed_indices), None)

    move_reviews: list[dict[str, Any]] = []
    for idx, meta in enumerate(moves_meta):
        is_book = meta["ply"] <= opening.book_ply
        rec = _build_move_record(
            move_meta=meta,
            lines_before=positions[idx],
            lines_after=positions[idx + 1],
            is_book=is_book,
            opening_name=opening.name,
            explainer=explainer,
            analyzed_depth=depth,
        )
        move_reviews.append(rec)

    if llm_narrator is not None:
        key_targets = sorted(
            [m for m in move_reviews if m["classification"] in KEY_GRADES],
            key=lambda m: -float(m.get("win_loss") or 0.0),
        )[:5]
        for move in key_targets:
            if cancel_event is not None and cancel_event.is_set():
                break
            headline, detail = llm_narrator.narrate_move_record(move, opening_name=opening.name or None)
            move["headline"] = headline
            move["explanation"] = detail

    white_acc, black_acc, white_acpl, black_acpl, summary = summarize_moves(move_reviews)
    review_meta = {
        "engine_name": engine.engine_name or "Stockfish",
        "depth": depth,
        "multipv": 2,
        "book_ply": opening.book_ply,
        "eco": opening.eco or game.get("eco") or "",
        "opening_name": opening.name or game.get("opening_name") or "",
        "white_accuracy": white_acc,
        "black_accuracy": black_acc,
        "white_acpl": white_acpl,
        "black_acpl": black_acpl,
        "summary": summary,
        "deep_reviewed": False,
    }
    return review_meta, move_reviews


def deep_review_key_moments(
    review: dict[str, Any],
    move_reviews: list[dict[str, Any]],
    engine: PositionAnalyzer,
    explainer: MoveExplainer,
    depth: int = 26,
    multipv: int = 3,
    max_positions: int = 10,
    on_progress: Callable[[int, int, dict[str, Any] | None], None] | None = None,
) -> tuple[list[dict[str, Any]], dict[str, dict[str, Any]], float, float, float, float, dict[str, Any]]:
    """Re-analyze highest-impact turning points at deeper depth and MultiPV."""
    candidates = [
        m for m in move_reviews
        if m["classification"] in KEY_GRADES and m["classification"] != "book"
    ]
    candidates.sort(
        key=lambda m: (
            0 if m["classification"] in ("blunder", "missed_win", "brilliant") else 1,
            -m["win_loss"],
        )
    )
    selected = candidates[:max_positions]
    if not selected:
        # fall back to the biggest eval drops so the user always sees deeper verification
        non_book = [m for m in move_reviews if m["classification"] != "book"]
        selected = sorted(non_book, key=lambda m: -m["win_loss"])[: min(4, len(non_book))]

    total = len(selected)
    updated_moves: list[dict[str, Any]] = []
    cached_evals: dict[str, dict[str, Any]] = {}
    by_ply = {m["ply"]: dict(m) for m in move_reviews}
    opening_name = review.get("opening_name") or ""

    for idx, move in enumerate(selected, start=1):
        lines_before = engine.analyze_position(move["fen_before"], depth=depth, multipv=multipv)
        lines_after = engine.analyze_position(move["fen_after"], depth=depth, multipv=multipv)
        cached_evals[move["fen_before"]] = {
            "engine_name": engine.engine_name or "Stockfish",
            "depth": depth,
            "multipv": multipv,
            "lines": [l.to_dict() for l in lines_before],
        }
        cached_evals[move["fen_after"]] = {
            "engine_name": engine.engine_name or "Stockfish",
            "depth": depth,
            "multipv": multipv,
            "lines": [l.to_dict() for l in lines_after],
        }

        meta = {
            k: move[k]
            for k in (
                "ply", "move_number", "color", "san", "uci",
                "fen_before", "fen_after", "clock_seconds", "time_spent_seconds",
            )
        }
        rebuilt = _build_move_record(
            move_meta=meta,
            lines_before=lines_before,
            lines_after=lines_after,
            is_book=False,
            opening_name=opening_name,
            explainer=explainer,
            analyzed_depth=depth,
        )
        updated_moves.append(rebuilt)
        by_ply[rebuilt["ply"]] = rebuilt
        if on_progress:
            on_progress(idx, total, rebuilt)

    all_moves = [by_ply[k] for k in sorted(by_ply)]
    white_acc, black_acc, white_acpl, black_acpl, summary = summarize_moves(all_moves)
    return updated_moves, cached_evals, white_acc, black_acc, white_acpl, black_acpl, summary
