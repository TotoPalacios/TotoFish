from __future__ import annotations

import hashlib
import io
import re
from typing import Any

import chess
import chess.pgn

CLK_RE = re.compile(r"\[%clk\s+(\d+):(\d+):(\d+(?:\.\d+)?)\]")


def parse_clock_comment(comment: str | None) -> float | None:
    if not comment:
        return None
    match = CLK_RE.search(comment)
    if not match:
        return None
    hours, minutes, seconds = match.groups()
    return int(hours) * 3600.0 + int(minutes) * 60.0 + float(seconds)


def parse_time_control(raw: str | None) -> tuple[float | None, float]:
    """Return (base_seconds, increment_seconds) from standard PGN TimeControl."""
    if not raw or raw in ("-", "?"):
        return None, 0.0
    if raw.startswith("1/"):
        return None, 0.0
    parts = raw.split("+", 1)
    try:
        base = float(parts[0])
        inc = float(parts[1]) if len(parts) == 2 else 0.0
        return base, inc
    except ValueError:
        return None, 0.0


def infer_time_class(time_control: str | None) -> str | None:
    if not time_control:
        return None
    if time_control.startswith("1/"):
        return "daily"
    base, inc = parse_time_control(time_control)
    if base is None:
        return None
    estimated = base + 40.0 * inc
    if estimated < 180:
        return "bullet"
    if estimated < 600:
        return "blitz"
    if estimated < 3600:
        return "rapid"
    return "classical"


def _parse_int(value: str | None) -> int | None:
    if not value:
        return None
    try:
        return int(value)
    except ValueError:
        return None


def _build_played_at(headers: chess.pgn.Headers) -> str | None:
    date = headers.get("UTCDate") or headers.get("Date")
    if not date or "?" in date:
        return None
    norm_date = date.replace(".", "-")
    time = headers.get("UTCTime") or headers.get("StartTime")
    if time and "?" not in time:
        return f"{norm_date}T{time}Z"
    return f"{norm_date}T00:00:00Z"


def compute_pgn_hash(
    moves_uci: list[str],
    white_player: str,
    black_player: str,
    stamp: str,
) -> str:
    payload = "|".join([
        " ".join(moves_uci),
        white_player.strip().lower(),
        black_player.strip().lower(),
        stamp.strip(),
    ])
    return hashlib.sha256(payload.encode("utf-8")).hexdigest()


def parse_pgn_game(pgn_text: str, source: str = "pgn", overrides: dict[str, Any] | None = None) -> dict[str, Any] | None:
    games = parse_pgn_games(pgn_text, source=source)
    if not games:
        return None
    game = games[0]
    if overrides:
        for key, value in overrides.items():
            if value is not None:
                game[key] = value
    return game


def parse_pgn_games(pgn_text: str, source: str = "pgn") -> list[dict[str, Any]]:
    stream = io.StringIO(pgn_text.strip())
    parsed: list[dict[str, Any]] = []
    while True:
        game = chess.pgn.read_game(stream)
        if game is None:
            break
        headers = game.headers
        time_control = headers.get("TimeControl")
        base_sec, inc_sec = parse_time_control(time_control)

        board = game.board()
        moves: list[dict[str, Any]] = []
        moves_uci: list[str] = []
        last_clock: dict[str, float | None] = {"white": base_sec, "black": base_sec}

        node = game
        ply = 0
        while node.variations:
            next_node = node.variation(0)
            move = next_node.move
            ply += 1
            color = "white" if board.turn == chess.WHITE else "black"
            san = board.san(move)
            uci = move.uci()
            fen_before = board.fen()
            board.push(move)
            fen_after = board.fen()

            clock = parse_clock_comment(next_node.comment)
            time_spent: float | None = None
            prev_clock = last_clock[color]
            if clock is not None:
                if prev_clock is not None:
                    raw_spent = prev_clock + inc_sec - clock
                    # first move on Chess.com sometimes leaves clock unchanged before decrement
                    if ply <= 2 and raw_spent < 0:
                        raw_spent = 0.0
                    time_spent = round(max(0.0, raw_spent), 1)
                last_clock[color] = clock

            moves.append({
                "ply": ply,
                "move_number": (ply + 1) // 2,
                "color": color,
                "san": san,
                "uci": uci,
                "fen_before": fen_before,
                "fen_after": fen_after,
                "clock_seconds": clock,
                "time_spent_seconds": time_spent,
            })
            moves_uci.append(uci)
            node = next_node

        if not moves:
            continue

        white = headers.get("White", "White")
        black = headers.get("Black", "Black")
        played_at = _build_played_at(headers)
        stamp = played_at or f"{headers.get('Event', '')}:{headers.get('Round', '')}"

        exporter = chess.pgn.StringExporter(headers=True, variations=False, comments=True)
        clean_pgn = game.accept(exporter)

        parsed.append({
            "source": source,
            "external_id": headers.get("Link") or headers.get("Site") if source != "pgn" else None,
            "pgn_hash": compute_pgn_hash(moves_uci, white, black, stamp),
            "url": headers.get("Link") if headers.get("Link", "").startswith("http") else None,
            "played_at": played_at,
            "white_player": white,
            "black_player": black,
            "white_elo": _parse_int(headers.get("WhiteElo")),
            "black_elo": _parse_int(headers.get("BlackElo")),
            "result": headers.get("Result", "*"),
            "termination": headers.get("Termination"),
            "time_control": time_control,
            "time_class": infer_time_class(time_control),
            "rated": True,
            "eco": headers.get("ECO"),
            "opening_name": headers.get("Opening"),
            "pgn": clean_pgn,
            "ply_count": len(moves),
            "moves": moves,
        })
    return parsed
