from __future__ import annotations

import threading
import time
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
from totofish.config import REVIEW_MODE_PRESETS
from totofish.db.store import normalize_fen_key
from totofish.engine.uci import EngineLine, terminal_score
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

BOOK_SANITY_NODES = 8_000
MICRO_BATCH_SIZE = 4
PASS2_BATCH_SIZE = 2


class ReviewCancelledError(Exception):
    """Raised when a caller cancels an in-flight game review."""


class PositionAnalyzer(Protocol):
    engine_name: str

    def analyze_position(self, fen: str, depth: int, multipv: int = 2) -> list[EngineLine]: ...


def resolve_review_profile(
    mode: str | None,
    depth: int | None,
    node_limit: int | None,
) -> dict[str, Any]:
    if mode is not None and mode in REVIEW_MODE_PRESETS:
        preset = REVIEW_MODE_PRESETS[mode]
        target_depth = int(depth) if depth is not None else int(preset["depth"] or 18)
        if mode == "exact":
            target_nodes = node_limit
            pass2_depth = min(target_depth, 18)
            pass2_nodes = node_limit if node_limit is not None else 120_000
        else:
            target_nodes = node_limit if node_limit is not None else preset["node_limit"]
            pass2_depth = min(target_depth, int(preset["pass2_depth"] or 16))
            pass2_nodes = int(preset["pass2_nodes"] or 30_000)
        return {
            "mode": mode,
            "depth": target_depth,
            "node_limit": target_nodes,
            "pass2_depth": pass2_depth,
            "pass2_nodes": pass2_nodes,
        }

    # direct depth-only callers stay in exact mode for backwards compatibility
    exact_depth = int(depth) if depth is not None else 18
    return {
        "mode": "exact",
        "depth": exact_depth,
        "node_limit": node_limit,
        "pass2_depth": min(exact_depth, 16),
        "pass2_nodes": node_limit if node_limit is not None else 80_000,
    }


def _lines_from_cache(entry: dict[str, Any]) -> list[EngineLine]:
    out: list[EngineLine] = []
    for idx, raw in enumerate(entry.get("lines") or [], start=1):
        out.append(
            EngineLine(
                multipv=int(raw.get("multipv", idx)),
                cp=raw.get("cp"),
                mate=raw.get("mate"),
                depth=int(raw.get("depth", entry.get("depth", 0))),
                seldepth=int(raw.get("seldepth", 0)),
                nodes=int(raw.get("nodes", entry.get("nodes", 0))),
                nps=int(raw.get("nps", 0)),
                pv=list(raw.get("pv") or []),
                san_pv=list(raw.get("san_pv") or []),
            )
        )
    return out


def _cache_satisfies(
    entry: dict[str, Any],
    *,
    depth: int,
    multipv: int,
    node_limit: int | None,
) -> bool:
    if not entry.get("lines"):
        return False
    if int(entry.get("multipv") or 1) < multipv:
        return False
    cached_depth = int(entry.get("depth") or 0)
    cached_nodes = int(entry.get("nodes") or 0)
    if node_limit is not None:
        return cached_depth >= depth or cached_nodes >= int(node_limit * 0.85)
    return cached_depth >= depth


def _merge_pass2_lines(pass1: list[EngineLine], pass2: list[EngineLine]) -> list[EngineLine]:
    if not pass2:
        return pass1
    if not pass1:
        return pass2
    p1_top = pass1[0]
    p2_top = pass2[0]
    keep_p1 = (p1_top.depth > p2_top.depth) or (
        p1_top.depth == p2_top.depth and p1_top.nodes >= p2_top.nodes
    )
    top = p1_top if keep_p1 else p2_top
    top_move = top.pv[0] if top.pv else None
    merged = [top]
    for candidate in pass2:
        c_move = candidate.pv[0] if candidate.pv else None
        if c_move and c_move != top_move:
            merged.append(candidate)
            break
    if len(merged) == 1 and len(pass1) > 1:
        merged.append(pass1[1])
    return merged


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


def _chunk_items(items: list[Any], size: int) -> list[list[Any]]:
    return [items[i : i + size] for i in range(0, len(items), size)]


def _run_jobs(
    engine: PositionAnalyzer,
    batches: list[list[tuple[Any, str, int, int, int | None]]],
    *,
    on_item: Callable[[Any, list[EngineLine]], None] | None = None,
    cancel_event: threading.Event | None = None,
) -> dict[Any, list[EngineLine]]:
    if hasattr(engine, "analyze_batch"):
        return engine.analyze_batch(batches, on_item=on_item, cancel_event=cancel_event)

    # fallback for simple mock analyzers in tests
    out: dict[Any, list[EngineLine]] = {}
    for batch in batches:
        for key, fen, depth, multipv, _node_limit in batch:
            if cancel_event is not None and cancel_event.is_set():
                return out
            lines = engine.analyze_position(fen, depth=depth, multipv=multipv)
            out[key] = lines
            if on_item is not None:
                on_item(key, lines)
    return out


def review_game(
    game: dict[str, Any],
    engine: PositionAnalyzer,
    openings: OpeningBook,
    explainer: MoveExplainer,
    depth: int = 18,
    on_progress: Callable[[int, int, dict[str, Any] | None], None] | None = None,
    cancel_event: threading.Event | None = None,
    llm_narrator: Any | None = None,
    *,
    mode: str | None = None,
    node_limit: int | None = None,
    eval_cache: Any | None = None,
) -> tuple[dict[str, Any], list[dict[str, Any]]]:
    t0 = time.perf_counter()
    parsed = parse_pgn_game(game["pgn"], source=game.get("source", "pgn"))
    if parsed is None or not parsed["moves"]:
        raise ValueError("Game PGN contains no playable moves.")

    profile = resolve_review_profile(mode, depth, node_limit)
    target_depth: int = profile["depth"]
    target_nodes: int | None = profile["node_limit"]
    pass2_depth: int = profile["pass2_depth"]
    pass2_nodes: int | None = profile["pass2_nodes"]

    moves_meta: list[dict[str, Any]] = parsed["moves"]
    moves_uci = [m["uci"] for m in moves_meta]
    opening = openings.detect_opening(moves_uci)
    total = len(moves_meta)

    fens = [m["fen_before"] for m in moves_meta] + [moves_meta[total - 1]["fen_after"]]
    fen_keys = [normalize_fen_key(f) for f in fens]

    # pre-classify terminal positions, forced single-move positions, and duplicate transpositions
    terminal_lines: dict[int, list[EngineLine]] = {}
    forced_moves: dict[int, tuple[str, str]] = {}
    key_to_indices: dict[str, list[int]] = {}
    legal_counts: dict[str, int] = {}

    for idx, fen in enumerate(fens):
        board = chess.Board(fen)
        if board.is_game_over():
            cp, mate = terminal_score(board)
            terminal_lines[idx] = [
                EngineLine(multipv=1, cp=cp, mate=mate, depth=0, seldepth=0, nodes=0, nps=0, pv=[], san_pv=[])
            ]
            continue
        lc = board.legal_moves.count()
        fk = fen_keys[idx]
        legal_counts[fk] = lc
        if idx < total and lc == 1:
            only_move = next(iter(board.legal_moves))
            forced_moves[idx] = (only_move.uci(), board.san(only_move))
            continue
        key_to_indices.setdefault(fk, []).append(idx)

    cached_rows: dict[str, dict[str, Any]] = {}
    if eval_cache is not None and key_to_indices:
        cached_rows = eval_cache.get_position_evals_batch(list(key_to_indices.keys()))

    lines_by_key: dict[str, list[EngineLine]] = {}
    book_only_keys: set[str] = set()
    uncached_keys: list[str] = []
    cache_hits = 0

    for fk, indices in key_to_indices.items():
        all_book = opening.book_ply > 0 and all(i < opening.book_ply for i in indices)
        if all_book:
            book_only_keys.add(fk)
            req_d = min(target_depth, 10)
            req_n = 6_000
        else:
            req_d = target_depth
            req_n = target_nodes

        entry = cached_rows.get(fk)
        if entry is not None and _cache_satisfies(entry, depth=req_d, multipv=1, node_limit=req_n):
            lines_by_key[fk] = _lines_from_cache(entry)
            cache_hits += 1
        else:
            uncached_keys.append(fk)

    # sort backward by latest occurrence so consecutive moves stay in one worker's TT
    uncached_keys.sort(key=lambda fk: max(key_to_indices[fk]), reverse=True)

    progress_lock = threading.Lock()
    done_steps = cache_hits + len(terminal_lines) + len(forced_moves)
    total_steps = max(1, len(key_to_indices) + len(terminal_lines) + len(forced_moves))

    def _emit_step() -> None:
        nonlocal done_steps
        with progress_lock:
            done_steps += 1
            cur = done_steps
            tot = total_steps
        if on_progress:
            on_progress(min(cur, tot), tot, None)

    if on_progress and done_steps > 0:
        on_progress(min(done_steps, total_steps), total_steps, None)

    # pass 1: fast MultiPV=1 across uncached unique positions in 4-ply backward micro-batches
    evaluated_keys: set[str] = set()
    if uncached_keys:
        if cancel_event is not None and cancel_event.is_set():
            raise ReviewCancelledError("Review cancelled.")
        pass1_items: list[tuple[str, str, int, int, int | None]] = []
        for fk in uncached_keys:
            rep_fen = fens[key_to_indices[fk][0]]
            if fk in book_only_keys:
                pass1_items.append((fk, rep_fen, min(target_depth, 12), 1, BOOK_SANITY_NODES))
            else:
                pass1_items.append((fk, rep_fen, target_depth, 1, target_nodes))

        pass1_res = _run_jobs(
            engine,
            _chunk_items(pass1_items, MICRO_BATCH_SIZE),
            on_item=lambda _k, _l: _emit_step(),
            cancel_event=cancel_event,
        )
        if cancel_event is not None and cancel_event.is_set():
            raise ReviewCancelledError("Review cancelled.")
        for fk, lines in pass1_res.items():
            lines_by_key[fk] = lines
            evaluated_keys.add(fk)

    positions: dict[int, list[EngineLine]] = {}
    for idx in range(total + 1):
        if idx in terminal_lines:
            positions[idx] = terminal_lines[idx]
        elif idx not in forced_moves:
            positions[idx] = lines_by_key.get(fen_keys[idx], [])

    # propagate forced single-legal-move evals backward from the child position
    for idx in range(total - 1, -1, -1):
        if idx not in forced_moves:
            continue
        forced_uci, forced_san = forced_moves[idx]
        child = positions.get(idx + 1) or []
        if child:
            ctop = child[0]
            positions[idx] = [
                EngineLine(
                    multipv=1,
                    cp=ctop.cp,
                    mate=ctop.mate,
                    depth=ctop.depth,
                    seldepth=ctop.seldepth,
                    nodes=ctop.nodes,
                    nps=ctop.nps,
                    pv=[forced_uci] + list(ctop.pv[:9]),
                    san_pv=[forced_san] + list(ctop.san_pv[:9]),
                )
            ]
        else:
            positions[idx] = []

    # pass 2: selective MultiPV=2 only where second-best gap matters (drills, brilliant, great)
    pass2_keys: list[str] = []
    seen_pass2: set[str] = set()
    prev_win_loss = 0.0

    for idx, meta in enumerate(moves_meta):
        fk = fen_keys[idx]
        if idx in forced_moves or idx in terminal_lines or legal_counts.get(fk, 0) < 2:
            prev_win_loss = 0.0
            continue
        cur_lines = positions.get(idx) or []
        if len(cur_lines) >= 2:
            # already have a second line from cache
            next_lines = positions.get(idx + 1) or []
            if cur_lines and next_lines:
                is_w = meta["color"] == "white"
                wb = mover_win_pct(eval_to_win_pct(cur_lines[0].cp, cur_lines[0].mate), is_w)
                wa = mover_win_pct(eval_to_win_pct(next_lines[0].cp, next_lines[0].mate), is_w)
                prev_win_loss = max(0.0, wb - wa)
            continue
        if fk in seen_pass2:
            continue

        top_before = cur_lines[0] if cur_lines else None
        after_lines = positions.get(idx + 1) or []
        top_after = after_lines[0] if after_lines else None
        if not top_before or not top_after:
            continue

        is_white = meta["color"] == "white"
        win_before = mover_win_pct(eval_to_win_pct(top_before.cp, top_before.mate), is_white)
        win_after = mover_win_pct(eval_to_win_pct(top_after.cp, top_after.mate), is_white)
        win_loss = max(0.0, win_before - win_after)
        mate_before_m = _mover_mate(top_before.mate, is_white)
        mate_after_m = _mover_mate(top_after.mate, is_white)
        allows_mate = mate_after_m is not None and mate_after_m < 0 and (mate_before_m is None or mate_before_m >= 0)
        is_book = meta["ply"] <= opening.book_ply
        best_uci = top_before.pv[0] if top_before.pv else None
        is_top = best_uci is not None and meta["uci"] == best_uci

        need_mpv2 = False
        if win_loss >= 8.0 or allows_mate:
            need_mpv2 = True
        elif (not is_book) and (is_top or win_loss <= 1.5):
            board_before = chess.Board(meta["fen_before"])
            played_move = chess.Move.from_uci(meta["uci"])
            played_pv = [meta["uci"]] + list(top_after.pv)
            if win_before < 85.0 and win_after >= 55.0 and is_piece_sacrifice(board_before, played_move, played_pv):
                need_mpv2 = True
            elif is_top and win_before < 90.0 and (
                board_before.is_capture(played_move)
                or board_before.gives_check(played_move)
                or prev_win_loss >= 8.0
            ):
                need_mpv2 = True

        prev_win_loss = win_loss
        if not need_mpv2:
            continue

        cached_entry = cached_rows.get(fk)
        if cached_entry is not None and _cache_satisfies(
            cached_entry, depth=pass2_depth, multipv=2, node_limit=pass2_nodes
        ):
            merged = _merge_pass2_lines(lines_by_key.get(fk, []), _lines_from_cache(cached_entry))
            lines_by_key[fk] = merged
            for occ in key_to_indices[fk]:
                positions[occ] = merged
            seen_pass2.add(fk)
            continue

        seen_pass2.add(fk)
        pass2_keys.append(fk)

    if pass2_keys:
        if cancel_event is not None and cancel_event.is_set():
            raise ReviewCancelledError("Review cancelled.")
        total_steps += len(pass2_keys)
        pass2_items = [
            (fk, fens[key_to_indices[fk][0]], pass2_depth, 2, pass2_nodes)
            for fk in pass2_keys
        ]
        pass2_res = _run_jobs(
            engine,
            _chunk_items(pass2_items, PASS2_BATCH_SIZE),
            on_item=lambda _k, _l: _emit_step(),
            cancel_event=cancel_event,
        )
        if cancel_event is not None and cancel_event.is_set():
            raise ReviewCancelledError("Review cancelled.")
        for fk, p2_lines in pass2_res.items():
            merged = _merge_pass2_lines(lines_by_key.get(fk, []), p2_lines)
            lines_by_key[fk] = merged
            evaluated_keys.add(fk)
            for occ in key_to_indices[fk]:
                positions[occ] = merged

    move_reviews: list[dict[str, Any]] = []
    for idx, meta in enumerate(moves_meta):
        is_book = meta["ply"] <= opening.book_ply
        lb = positions.get(idx) or []
        la = positions.get(idx + 1) or []
        actual_depth = lb[0].depth if lb and lb[0].depth > 0 else target_depth
        rec = _build_move_record(
            move_meta=meta,
            lines_before=lb,
            lines_after=la,
            is_book=is_book,
            opening_name=opening.name,
            explainer=explainer,
            analyzed_depth=actual_depth,
        )
        move_reviews.append(rec)

    if eval_cache is not None and evaluated_keys:
        cache_entries = []
        eng_name = engine.engine_name or "Stockfish"
        for fk in evaluated_keys:
            lines = lines_by_key.get(fk) or []
            if not lines:
                continue
            top = lines[0]
            if top.depth <= 0 and not top.pv:
                continue
            cache_entries.append(
                {
                    "fen_key": fk,
                    "engine_name": eng_name,
                    "depth": int(top.depth),
                    "nodes": int(max(l.nodes for l in lines)),
                    "multipv": len(lines),
                    "lines": [l.to_dict() for l in lines],
                }
            )
        eval_cache.save_position_evals_batch(cache_entries)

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

    depths = [int(m["analyzed_depth"]) for m in move_reviews if int(m.get("analyzed_depth") or 0) > 0]
    avg_depth = sum(depths) / len(depths) if depths else float(target_depth)
    summary["timing"] = {
        "elapsed_ms": int(round((time.perf_counter() - t0) * 1000)),
        "mode": profile["mode"],
        "target_depth": target_depth,
        "node_limit": target_nodes,
        "avg_depth": round(avg_depth, 1),
        "cache_hits": cache_hits,
        "forced_skips": len(forced_moves),
        "pass2_positions": len(pass2_keys),
        "workers": int(getattr(engine, "review_workers", 1)),
    }

    review_meta = {
        "engine_name": engine.engine_name or "Stockfish",
        "depth": target_depth,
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
    """Re-analyze highest-impact turning points at deeper depth and MultiPV across the worker pool."""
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

    # deduplicate unique FENs across selected key moments and analyze in parallel
    unique_fens: list[str] = []
    seen_fens: set[str] = set()
    for move in selected:
        for fen in (move["fen_before"], move["fen_after"]):
            if fen not in seen_fens:
                seen_fens.add(fen)
                unique_fens.append(fen)

    jobs = [(fen, fen, depth, multipv, None) for fen in unique_fens]
    evals_by_fen = _run_jobs(engine, _chunk_items(jobs, PASS2_BATCH_SIZE))

    eng_name = engine.engine_name or "Stockfish"
    for idx, move in enumerate(selected, start=1):
        lines_before = evals_by_fen.get(move["fen_before"], [])
        lines_after = evals_by_fen.get(move["fen_after"], [])
        cached_evals[move["fen_before"]] = {
            "engine_name": eng_name,
            "depth": depth,
            "multipv": multipv,
            "lines": [l.to_dict() for l in lines_before],
        }
        cached_evals[move["fen_after"]] = {
            "engine_name": eng_name,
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
    prev_timing = (review.get("summary") or {}).get("timing")
    if prev_timing:
        summary["timing"] = prev_timing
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
