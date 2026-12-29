from __future__ import annotations

from dataclasses import dataclass, field
from typing import Protocol

import chess

PIECE_VALUES: dict[chess.PieceType, int] = {
    chess.PAWN: 1,
    chess.KNIGHT: 3,
    chess.BISHOP: 3,
    chess.ROOK: 5,
    chess.QUEEN: 9,
    chess.KING: 0,
}

PIECE_NAMES: dict[chess.PieceType, str] = {
    chess.PAWN: "pawn",
    chess.KNIGHT: "knight",
    chess.BISHOP: "bishop",
    chess.ROOK: "rook",
    chess.QUEEN: "queen",
    chess.KING: "king",
}


@dataclass(frozen=True)
class MoveExplanation:
    headline: str
    detail: str
    tags: list[str] = field(default_factory=list)


class MoveExplainer(Protocol):
    def explain(
        self,
        *,
        board_before: chess.Board,
        played_move: chess.Move,
        best_move: chess.Move | None,
        best_pv: list[str],
        played_pv: list[str],
        classification: str,
        eval_before_cp: int | None,
        mate_before: int | None,
        eval_after_cp: int | None,
        mate_after: int | None,
        win_loss: float,
        pv_gap_win: float,
        opening_name: str | None = None,
        is_sacrifice: bool = False,
    ) -> MoveExplanation: ...


def _material_balance(board: chess.Board, color: chess.Color) -> int:
    own = sum(len(board.pieces(pt, color)) * val for pt, val in PIECE_VALUES.items())
    opp = sum(len(board.pieces(pt, not color)) * val for pt, val in PIECE_VALUES.items())
    return own - opp


def _pv_to_san(board: chess.Board, pv_uci: list[str], max_plies: int = 4) -> list[str]:
    sim = board.copy(stack=False)
    out: list[str] = []
    for uci in pv_uci[:max_plies]:
        try:
            move = chess.Move.from_uci(uci)
        except ValueError:
            break
        if move not in sim.legal_moves:
            break
        out.append(sim.san(move))
        sim.push(move)
    return out


def _material_delta_over_pv(board: chess.Board, pv_uci: list[str], perspective: chess.Color, plies: int = 6) -> int:
    sim = board.copy(stack=False)
    start_bal = _material_balance(sim, perspective)
    for uci in pv_uci[:plies]:
        try:
            move = chess.Move.from_uci(uci)
        except ValueError:
            break
        if move not in sim.legal_moves:
            break
        sim.push(move)
    return _material_balance(sim, perspective) - start_bal


def _material_phrase(delta: int) -> str:
    mag = abs(delta)
    if mag >= 8:
        return "a queen"
    if mag >= 5:
        return "a rook"
    if mag == 4:
        return "a rook and pawn"
    if mag == 3:
        return "a minor piece"
    if mag == 2:
        return "the exchange"
    if mag == 1:
        return "a pawn"
    return "material"


def _detect_fork(board_after_move: chess.Board, moved_to: chess.Square, attacker_color: chess.Color) -> list[str]:
    piece = board_after_move.piece_at(moved_to)
    if not piece or piece.color != attacker_color:
        return []
    targets: list[str] = []
    attacker_val = PIECE_VALUES[piece.piece_type]
    for sq in board_after_move.attacks(moved_to):
        target = board_after_move.piece_at(sq)
        if not target or target.color == attacker_color or target.piece_type == chess.PAWN:
            continue
        defenders = board_after_move.attackers(target.color, sq)
        if target.piece_type == chess.KING or PIECE_VALUES[target.piece_type] > attacker_val or not defenders:
            targets.append(PIECE_NAMES[target.piece_type])
    return targets


def _detect_hanging_piece(board_after: chess.Board, color: chess.Color) -> str | None:
    best_pt: chess.PieceType | None = None
    best_val = 0
    for pt in (chess.QUEEN, chess.ROOK, chess.BISHOP, chess.KNIGHT):
        for sq in board_after.pieces(pt, color):
            attackers = board_after.attackers(not color, sq)
            if not attackers:
                continue
            defenders = board_after.attackers(color, sq)
            min_attacker = min(
                PIECE_VALUES[board_after.piece_at(a).piece_type]
                for a in attackers
                if board_after.piece_at(a)
            )
            if (not defenders or min_attacker < PIECE_VALUES[pt]) and PIECE_VALUES[pt] > best_val:
                best_pt = pt
                best_val = PIECE_VALUES[pt]
    return PIECE_NAMES[best_pt] if best_pt else None


def _detect_back_rank(board: chess.Board, pv_uci: list[str], victim_color: chess.Color) -> bool:
    back_rank = 0 if victim_color == chess.WHITE else 7
    king_sq = board.king(victim_color)
    if king_sq is None or chess.square_rank(king_sq) != back_rank:
        return False
    sim = board.copy(stack=False)
    for uci in pv_uci[:4]:
        try:
            move = chess.Move.from_uci(uci)
        except ValueError:
            break
        if move not in sim.legal_moves:
            break
        sim.push(move)
        if sim.is_checkmate():
            victim_k = sim.king(victim_color)
            if victim_k is not None and chess.square_rank(victim_k) == back_rank:
                return True
    return False


def _detect_pin_created(board_before: chess.Board, board_after: chess.Board, opp_color: chess.Color) -> bool:
    for pt in (chess.QUEEN, chess.ROOK, chess.BISHOP, chess.KNIGHT):
        for sq in board_after.pieces(pt, opp_color):
            if board_after.is_pinned(opp_color, sq) and not board_before.is_pinned(opp_color, sq):
                return True
    return False


def is_piece_sacrifice(board_before: chess.Board, move: chess.Move, pv_uci: list[str]) -> bool:
    """Return true when a move gives up at least a minor piece and stays sound."""
    piece = board_before.piece_at(move.from_square)
    if not piece or piece.piece_type not in (chess.KNIGHT, chess.BISHOP, chess.ROOK, chess.QUEEN):
        return False
    mover = board_before.turn
    after_move = board_before.copy(stack=False)
    after_move.push(move)
    if not after_move.is_attacked_by(not mover, move.to_square):
        return False
    captured = board_before.piece_at(move.to_square)
    captured_val = PIECE_VALUES[captured.piece_type] if captured else 0
    if PIECE_VALUES[piece.piece_type] <= captured_val + 1:
        return False
    # confirm the opponent actually captures on the next ply in the engine line or leaves it worse
    if len(pv_uci) >= 2:
        try:
            reply = chess.Move.from_uci(pv_uci[1])
            if reply in after_move.legal_moves and reply.to_square == move.to_square:
                return True
        except ValueError:
            pass
    defenders = after_move.attackers(mover, move.to_square)
    return not defenders


def _format_cp(cp: int | None, mate: int | None) -> str:
    if mate is not None:
        return f"M{abs(mate)}"
    if cp is None:
        return "0.00"
    return f"{cp / 100:+.2f}"


class RuleBasedExplainer:
    """Deterministic tactical move explainer grounded in Stockfish PVs."""

    def explain(
        self,
        *,
        board_before: chess.Board,
        played_move: chess.Move,
        best_move: chess.Move | None,
        best_pv: list[str],
        played_pv: list[str],
        classification: str,
        eval_before_cp: int | None,
        mate_before: int | None,
        eval_after_cp: int | None,
        mate_after: int | None,
        win_loss: float,
        pv_gap_win: float,
        opening_name: str | None = None,
        is_sacrifice: bool = False,
    ) -> MoveExplanation:
        mover = board_before.turn
        played_san = board_before.san(played_move)
        best_san = board_before.san(best_move) if best_move and best_move in board_before.legal_moves else None
        board_after = board_before.copy(stack=False)
        board_after.push(played_move)

        if classification == "book":
            detail = f"Follows theory in the {opening_name}." if opening_name else "Standard opening theory."
            return MoveExplanation(headline="Book move", detail=detail, tags=["opening"])

        tags: list[str] = []
        played_san_pv = _pv_to_san(board_before, played_pv, 4)
        best_san_pv = _pv_to_san(board_before, best_pv, 4)

        # check forced mates first because they override material motifs
        if mate_after is not None and mate_after < 0 and (mate_before is None or mate_before >= 0):
            tags.append("mate_allowed")
            reply = played_san_pv[1] if len(played_san_pv) > 1 else ""
            if _detect_back_rank(board_after, played_pv[1:], mover):
                tags.append("back_rank")
            n = abs(mate_after)
            seq = f" after {reply}" if reply else ""
            alt = f" {best_san} stayed safe." if best_san and best_san != played_san else ""
            return MoveExplanation(
                headline=f"Allows mate in {n}",
                detail=f"{played_san} walks into forced mate in {n}{seq}.{alt}",
                tags=tags,
            )

        if mate_before is not None and mate_before > 0 and (mate_after is None or mate_after <= 0):
            tags.append("mate_missed")
            alt = f" {best_san} forced mate in {mate_before}." if best_san else ""
            return MoveExplanation(
                headline=f"Missed mate in {mate_before}",
                detail=f"{played_san} gave up a forced checkmate.{alt}",
                tags=tags,
            )

        if classification == "brilliant":
            tags.append("sacrifice")
            if _detect_fork(board_after, played_move.to_square, mover):
                tags.append("fork")
            line = " ".join(best_san_pv[:3])
            detail = f"{played_san} sacrifices material for a decisive advantage"
            detail += f" ({line})." if line else "."
            return MoveExplanation(headline="Brilliant sacrifice", detail=detail, tags=tags)

        if classification == "great":
            tags.append("only_move")
            detail = f"{played_san} is the clear best choice, ahead of the next option by {pv_gap_win:.0f} win%."
            return MoveExplanation(headline="Critical find", detail=detail, tags=tags)

        if classification in ("best", "excellent", "good"):
            if _detect_pin_created(board_before, board_after, not mover):
                tags.append("pin")
            fork_targets = _detect_fork(board_after, played_move.to_square, mover)
            if len(fork_targets) >= 2:
                tags.append("fork")
            if classification == "best":
                detail = f"{played_san} matches the engine's top choice ({_format_cp(eval_after_cp, mate_after)})."
                if "fork" in tags:
                    detail = f"{played_san} is best and forks the {fork_targets[0]} and {fork_targets[1]}."
                elif "pin" in tags:
                    detail = f"{played_san} is best and introduces a pin."
                return MoveExplanation(headline="Best move", detail=detail, tags=tags)
            if classification == "excellent":
                return MoveExplanation(
                    headline="Strong move",
                    detail=f"{played_san} keeps nearly all the value of {best_san or 'the top move'} ({win_loss:.1f}% drop).",
                    tags=tags,
                )
            return MoveExplanation(
                headline="Solid move",
                detail=f"{played_san} is playable; {best_san or 'another move'} edged it slightly ({win_loss:.1f}% drop).",
                tags=tags,
            )

        # negative classifications: inaccuracy, mistake, missed_win, blunder
        label_map = {
            "inaccuracy": "Inaccuracy",
            "mistake": "Mistake",
            "missed_win": "Missed win",
            "blunder": "Blunder",
        }
        headline = label_map.get(classification, "Mistake")
        details: list[str] = []

        # check if opponent's reply creates a fork
        opp_fork_targets: list[str] = []
        if len(played_pv) >= 2:
            try:
                opp_reply = chess.Move.from_uci(played_pv[1])
                if opp_reply in board_after.legal_moves:
                    after_reply = board_after.copy(stack=False)
                    after_reply.push(opp_reply)
                    opp_fork_targets = _detect_fork(after_reply, opp_reply.to_square, not mover)
            except ValueError:
                pass

        if len(opp_fork_targets) >= 2:
            tags.append("fork")
            reply_san = played_san_pv[1] if len(played_san_pv) > 1 else "the reply"
            details.append(
                f"{played_san} allows a fork with {reply_san}, hitting the {opp_fork_targets[0]} and {opp_fork_targets[1]}."
            )

        if _detect_back_rank(board_after, played_pv[1:], mover):
            tags.append("back_rank")
            details.append("It leaves the back rank vulnerable.")

        played_delta = _material_delta_over_pv(board_before, played_pv, mover, plies=6)
        best_delta = _material_delta_over_pv(board_before, best_pv, mover, plies=6) if best_pv else 0

        hanging = _detect_hanging_piece(board_after, mover)
        if hanging and not details:
            tags.append("hanging_piece")
            details.append(f"{played_san} leaves a {hanging} hanging or poorly defended.")
        elif played_delta <= -1 and not details:
            tags.append("material_loss")
            details.append(f"{played_san} drops {_material_phrase(played_delta)} along the main line.")
        elif best_delta >= 1 and played_delta < best_delta and best_san and not details:
            tags.append("missed_tactic")
            details.append(f"{played_san} misses {best_san}, which wins {_material_phrase(best_delta)}.")

        if not details:
            if classification == "missed_win":
                tags.append("missed_win")
                details.append(f"{played_san} gives up a winning edge ({win_loss:.1f}% drop).")
            else:
                tags.append("positional")
                details.append(
                    f"{played_san} shifts the eval from {_format_cp(eval_before_cp, mate_before)} to {_format_cp(eval_after_cp, mate_after)} ({win_loss:.1f}% drop)."
                )

        if best_san and best_san != played_san:
            pv_hint = f" ({' '.join(best_san_pv[:3])})" if len(best_san_pv) > 1 else ""
            details.append(f"Best was {best_san}{pv_hint}.")

        if "fork" in tags:
            headline = f"{headline} - allows fork"
        elif "hanging_piece" in tags:
            headline = f"{headline} - hangs piece"
        elif "material_loss" in tags:
            headline = f"{headline} - drops {_material_phrase(played_delta)}"
        elif "missed_tactic" in tags:
            headline = f"{headline} - missed tactic"

        return MoveExplanation(headline=headline, detail=" ".join(details), tags=tags)
