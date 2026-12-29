from __future__ import annotations

import threading
from collections import Counter
from typing import Any, Callable, Protocol

import chess
import chess.pgn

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

NAG_BY_GRADE: dict[str, int] = {
    "brilliant": chess.pgn.NAG_BRILLIANT_MOVE,
    "great": chess.pgn.NAG_GOOD_MOVE,
    "inaccuracy": chess.pgn.NAG_DUBIOUS_MOVE,
    "mistake": chess.pgn.NAG_MISTAKE,
    "missed_win": chess.pgn.NAG_MISTAKE,
    "blunder": chess.pgn.NAG_BLUNDER,
}


class ReviewCancelledError(Exception):
    """Raised when a caller cancels an in-flight game review."""


class PositionAnalyzer(Protocol):
    engine_name: str

    def analyze_position(self, fen: str, depth: int, multipv: int = 2) -> list[EngineLine]: ...


def _mover_mate(mate_white: int | None, is_white: bool) -> int | None:
    if mate_white is None:
        return None
    return mate_white if is_white else -mate_white


def _count_non_king_pieces(fen: str) -> int:
    board_part = fen.split(" ", 1)[0]
    return sum(1 for ch in board_part if ch.isalpha() and ch.lower() not in ("k", "p"))


def _move_phase(move: dict[str, Any], book_ply: int) -> str:
    ply = int(move.get("ply") or 0)
    if ply <= max(book_ply, 20):
        return "opening"
    non_king = _count_non_king_pieces(move["fen_before"])
    if non_king <= 6 or ply > 60:
        return "endgame"
    return "middlegame"


def _estimate_perf_elo(accuracy: float, opp_elo: int | None) -> int:
    if opp_elo and opp_elo > 0:
        # anchor near opponent rating when rated game metadata is present
        offset = (accuracy - 75.0) * 18.0
        return int(max(400, min(3200, round(opp_elo + offset, -1))))
    # fallback monotonic curve from accuracy when game is unrated
    est = 400.0 + (max(0.0, min(100.0, accuracy)) / 100.0) ** 1.65 * 2400.0
    return int(max(400, min(2800, round(est, -1))))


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
    # named blunder lines appear in ECO TSVs, so never excuse forced mates or big drops as book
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


def summarize_moves(
    move_reviews: list[dict[str, Any]],
    *,
    book_ply: int = 0,
    white_elo: int | None = None,
    black_elo: int | None = None,
) -> tuple[float, float, float, float, dict[str, Any]]:
    sides: dict[str, dict[str, Any]] = {
        "white": {
            "wins": [],
            "accs": [],
            "cp_losses": [],
            "counts": Counter(),
            "phases": {"opening": [], "middlegame": [], "endgame": []},
        },
        "black": {
            "wins": [],
            "accs": [],
            "cp_losses": [],
            "counts": Counter(),
            "phases": {"opening": [], "middlegame": [], "endgame": []},
        },
    }
    for m in move_reviews:
        side = sides[m["color"]]
        side["counts"][m["classification"]] += 1
        if m["classification"] == "book":
            continue
        side["wins"].append(m["win_pct_before"])
        side["accs"].append(m["move_accuracy"])
        side["phases"][_move_phase(m, book_ply)].append(m["move_accuracy"])
        is_white = m["color"] == "white"
        before_cp = clamp_cp_for_acpl(m["eval_before_cp"], m["mate_before"])
        after_cp = clamp_cp_for_acpl(m["eval_after_cp"], m["mate_after"])
        loss = (before_cp - after_cp) if is_white else (after_cp - before_cp)
        side["cp_losses"].append(max(0, loss))

    white_acc = game_accuracy(sides["white"]["wins"], sides["white"]["accs"]) if sides["white"]["accs"] else 100.0
    black_acc = game_accuracy(sides["black"]["wins"], sides["black"]["accs"]) if sides["black"]["accs"] else 100.0
    white_acpl = compute_acpl(sides["white"]["cp_losses"])
    black_acpl = compute_acpl(sides["black"]["cp_losses"])

    def _phase_avg(vals: list[float]) -> float | None:
        return round(sum(vals) / len(vals), 1) if vals else None

    phase_accuracy = {
        "white": {k: _phase_avg(v) for k, v in sides["white"]["phases"].items()},
        "black": {k: _phase_avg(v) for k, v in sides["black"]["phases"].items()},
    }
    estimated_elo = {
        "white": _estimate_perf_elo(white_acc, black_elo),
        "black": _estimate_perf_elo(black_acc, white_elo),
    }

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
        "phase_accuracy": phase_accuracy,
        "estimated_elo": estimated_elo,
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

    # evaluate backward from the final position so Stockfish reuses hash entries along the game
    positions: dict[int, list[EngineLine]] = {}
    needed_indices = list(range(total, -1, -1))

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

    white_acc, black_acc, white_acpl, black_acpl, summary = summarize_moves(
        move_reviews,
        book_ply=opening.book_ply,
        white_elo=game.get("white_elo"),
        black_elo=game.get("black_elo"),
    )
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
    white_acc, black_acc, white_acpl, black_acpl, summary = summarize_moves(
        all_moves,
        book_ply=int(review.get("book_ply") or 0),
    )
    return updated_moves, cached_evals, white_acc, black_acc, white_acpl, black_acpl, summary


def _fmt_pgn_eval(cp: int | None, mate: int | None) -> str | None:
    if mate is not None:
        return f"#{mate}"
    if cp is not None:
        return f"{cp / 100:.2f}"
    return None


def _fmt_pgn_clk(seconds: float | None) -> str | None:
    if seconds is None:
        return None
    total = max(0, int(round(seconds)))
    h = total // 3600
    m = (total % 3600) // 60
    s = total % 60
    return f"{h}:{m:02d}:{s:02d}"


def export_annotated_pgn(game: dict[str, Any], review: dict[str, Any]) -> str:
    """Export a game with [%eval], [%clk], NAG glyphs, notes, and best-line variations."""
    pgn_game = chess.pgn.Game()
    pgn_game.headers["Event"] = "TotoFish Review"
    pgn_game.headers["Site"] = game.get("url") or game.get("source") or "Local"
    if game.get("played_at"):
        pgn_game.headers["Date"] = game["played_at"][:10].replace("-", ".")
    pgn_game.headers["White"] = game["white_player"]
    pgn_game.headers["Black"] = game["black_player"]
    if game.get("white_elo"):
        pgn_game.headers["WhiteElo"] = str(game["white_elo"])
    if game.get("black_elo"):
        pgn_game.headers["BlackElo"] = str(game["black_elo"])
    if game.get("time_control"):
        pgn_game.headers["TimeControl"] = str(game["time_control"])
    if review.get("eco") or game.get("eco"):
        pgn_game.headers["ECO"] = str(review.get("eco") or game.get("eco"))
    if review.get("opening_name") or game.get("opening_name"):
        pgn_game.headers["Opening"] = str(review.get("opening_name") or game.get("opening_name"))
    pgn_game.headers["Result"] = game["result"]
    pgn_game.headers["Annotator"] = f"TotoFish ({review.get('engine_name', 'Stockfish')} d{review.get('depth', 0)})"

    node: chess.pgn.GameNode = pgn_game
    for m in review.get("moves") or []:
        board_before = chess.Board(m["fen_before"])
        move = chess.Move.from_uci(m["uci"])
        if move not in board_before.legal_moves:
            break

        comments: list[str] = []
        ev = _fmt_pgn_eval(m.get("eval_after_cp"), m.get("mate_after"))
        if ev is not None:
            comments.append(f"[%eval {ev}]")
        clk = _fmt_pgn_clk(m.get("clock_seconds"))
        if clk is not None:
            comments.append(f"[%clk {clk}]")
        cls = m.get("classification")
        if cls in ("brilliant", "great", "inaccuracy", "mistake", "missed_win", "blunder"):
            note = f"{m.get('headline')}. {m.get('explanation')}".strip()
            if note:
                comments.append(note)

        prev_node = node
        node = node.add_main_variation(move, comment=" ".join(comments))
        if cls in NAG_BY_GRADE:
            node.nags.add(NAG_BY_GRADE[cls])

        best_pv = m.get("best_pv") or []
        if (
            cls in ("inaccuracy", "mistake", "missed_win", "blunder")
            and best_pv
            and best_pv[0] != m["uci"]
        ):
            sim = board_before.copy(stack=False)
            var_node: chess.pgn.GameNode = prev_node
            for uci in best_pv[:6]:
                try:
                    bm = chess.Move.from_uci(uci)
                except ValueError:
                    break
                if bm not in sim.legal_moves:
                    break
                var_node = var_node.add_variation(bm)
                sim.push(bm)

    exporter = chess.pgn.StringExporter(headers=True, variations=True, comments=True)
    return pgn_game.accept(exporter)
