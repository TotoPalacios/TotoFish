from __future__ import annotations

import io
from datetime import datetime, timedelta, timezone
from typing import Any

import chess
import chess.pgn

from totofish.db.store import Store, normalize_fen_key


def add_repertoire_move(
    store: Store,
    rep_id: int,
    fen: str,
    move_uci: str,
    comment: str = "",
) -> tuple[dict[str, Any], bool]:
    board = chess.Board(fen)
    move = chess.Move.from_uci(move_uci.strip())
    if move not in board.legal_moves:
        raise ValueError(f"Illegal move {move_uci} for position.")
    san = board.san(move)
    board.push(move)
    return store.upsert_repertoire_node(
        repertoire_id=rep_id,
        fen=fen,
        move_uci=move.uci(),
        move_san=san,
        next_fen=board.fen(),
        comment=comment.strip(),
    )


def import_repertoire_pgn(store: Store, rep_id: int, pgn_text: str) -> dict[str, int]:
    """Recursively import mainlines and side variations into transposition-keyed nodes."""
    stream = io.StringIO(pgn_text.strip())
    games_parsed = 0
    added = 0
    seen = 0

    def walk(node: chess.pgn.GameNode, board: chess.Board) -> None:
        nonlocal added, seen
        for child in node.variations:
            move = child.move
            if move not in board.legal_moves:
                continue
            fen_before = board.fen()
            san = board.san(move)
            board.push(move)
            _, created = store.upsert_repertoire_node(
                repertoire_id=rep_id,
                fen=fen_before,
                move_uci=move.uci(),
                move_san=san,
                next_fen=board.fen(),
                comment=(child.comment or "").strip(),
            )
            seen += 1
            if created:
                added += 1
            walk(child, board)
            board.pop()

    while True:
        game = chess.pgn.read_game(stream)
        if game is None:
            break
        games_parsed += 1
        walk(game, game.board())

    return {"games": games_parsed, "seen": seen, "added": added}


def export_repertoire_pgn(store: Store, rep_id: int, max_depth: int = 40) -> str:
    rep = store.get_repertoire(rep_id)
    if not rep:
        raise ValueError("Repertoire not found.")
    nodes = store.list_repertoire_nodes(rep_id)
    by_fen: dict[str, list[dict[str, Any]]] = {}
    for n in nodes:
        by_fen.setdefault(n["fen_key"], []).append(n)

    game = chess.pgn.Game()
    game.headers["Event"] = rep["name"]
    game.headers["Site"] = "TotoFish Repertoire"
    game.headers["White"] = rep["name"] if rep["color"] == "white" else "?"
    game.headers["Black"] = rep["name"] if rep["color"] == "black" else "?"
    game.headers["Result"] = "*"
    if rep["root_fen"] != chess.STARTING_FEN:
        game.setup(chess.Board(rep["root_fen"]))

    def build(parent: chess.pgn.GameNode, fen: str, depth: int, path_keys: set[str]) -> None:
        if depth >= max_depth:
            return
        fk = normalize_fen_key(fen)
        if fk in path_keys:
            return
        children = by_fen.get(fk) or []
        if not children:
            return
        next_path = path_keys | {fk}
        for child in children:
            try:
                move = chess.Move.from_uci(child["move_uci"])
            except ValueError:
                continue
            board = chess.Board(fen)
            if move not in board.legal_moves:
                continue
            var = parent.add_variation(move, comment=child.get("comment") or "")
            build(var, child["next_fen"], depth + 1, next_path)

    build(game, rep["root_fen"], 0, set())
    exporter = chess.pgn.StringExporter(headers=True, variations=True, comments=True)
    return game.accept(exporter)


def compute_repertoire_srs(
    *,
    reps: int,
    interval_days: float,
    ease_factor: float,
    lapses: int,
    rating: int,
    now: datetime | None = None,
) -> dict[str, Any]:
    """Schedule next review using 1=Again, 2=Hard, 3=Good, 4=Easy recall ratings."""
    ts = now or datetime.now(timezone.utc)
    ef = max(1.3, float(ease_factor or 2.5))
    r = int(reps or 0)
    lp = int(lapses or 0)
    iv = float(interval_days or 0.0)
    score = max(1, min(4, int(rating)))

    if score == 1:
        next_reps = 0
        next_interval = 0.0
        next_ef = round(max(1.3, ef - 0.2), 2)
        next_lapses = lp + 1
        due_dt = ts + timedelta(minutes=10)
    elif score == 2:
        next_reps = max(1, r)
        next_interval = round(max(0.5, iv * 1.2 if iv > 0 else 0.5), 2)
        next_ef = round(max(1.3, ef - 0.12), 2)
        next_lapses = lp
        due_dt = ts + timedelta(days=next_interval)
    elif score == 3:
        if r == 0:
            next_interval = 1.0
        elif r == 1:
            next_interval = 6.0
        else:
            next_interval = round(max(1.0, iv * ef), 2)
        next_reps = r + 1
        next_ef = round(ef, 2)
        next_lapses = lp
        due_dt = ts + timedelta(days=next_interval)
    else:
        if r == 0:
            next_interval = 4.0
        else:
            next_interval = round(max(4.0, iv * ef * 1.3), 2)
        next_reps = r + 1
        next_ef = round(min(3.5, ef + 0.15), 2)
        next_lapses = lp
        due_dt = ts + timedelta(days=next_interval)

    return {
        "reps": next_reps,
        "interval_days": next_interval,
        "ease_factor": next_ef,
        "lapses": next_lapses,
        "due_at": due_dt.isoformat(timespec="seconds").replace("+00:00", "Z"),
    }
