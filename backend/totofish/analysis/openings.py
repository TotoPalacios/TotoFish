from __future__ import annotations

import csv
import io
import threading
from dataclasses import dataclass
from pathlib import Path

import chess
import chess.pgn

OPENINGS_DIR = Path(__file__).resolve().parent.parent / "data" / "openings"


@dataclass(frozen=True)
class OpeningMatch:
    eco: str
    name: str
    book_ply: int


def _epd_key(board: chess.Board) -> str:
    return " ".join(board.fen().split()[:4])


class OpeningBook:
    """ECO opening lookup indexed by 4-field EPD so transpositions match."""

    _default_instance: OpeningBook | None = None
    _lock = threading.Lock()

    def __init__(self, openings_dir: Path = OPENINGS_DIR) -> None:
        self._by_epd: dict[str, tuple[str, str]] = {}
        self._load_dir(openings_dir)

    @classmethod
    def default(cls) -> OpeningBook:
        with cls._lock:
            if cls._default_instance is None:
                cls._default_instance = cls()
            return cls._default_instance

    def _load_dir(self, openings_dir: Path) -> None:
        if not openings_dir.exists():
            return
        for letter in ("a", "b", "c", "d", "e"):
            path = openings_dir / f"{letter}.tsv"
            if not path.exists():
                continue
            with path.open("r", encoding="utf-8", newline="") as handle:
                reader = csv.DictReader(handle, delimiter="\t")
                for row in reader:
                    eco = (row.get("eco") or "").strip()
                    name = (row.get("name") or "").strip()
                    pgn_text = (row.get("pgn") or "").strip()
                    if not eco or not name or not pgn_text:
                        continue
                    game = chess.pgn.read_game(io.StringIO(pgn_text))
                    if game is None:
                        continue
                    board = game.board()
                    for move in game.mainline_moves():
                        board.push(move)
                    key = _epd_key(board)
                    # keep the first shorter/canonical line name on exact EPD collision
                    if key not in self._by_epd:
                        self._by_epd[key] = (eco, name)

    def detect_opening(self, moves_uci: list[str], max_ply: int = 30) -> OpeningMatch:
        board = chess.Board()
        best = OpeningMatch(eco="", name="", book_ply=0)
        for ply, uci in enumerate(moves_uci[:max_ply], start=1):
            try:
                move = chess.Move.from_uci(uci)
            except ValueError:
                break
            if move not in board.legal_moves:
                break
            board.push(move)
            hit = self._by_epd.get(_epd_key(board))
            if hit:
                best = OpeningMatch(eco=hit[0], name=hit[1], book_ply=ply)
        return best
