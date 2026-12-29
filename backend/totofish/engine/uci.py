from __future__ import annotations

import threading
import time
from dataclasses import dataclass, field
from pathlib import Path
from typing import Any, Callable

import chess
import chess.engine

from totofish.config import EngineSettings
from totofish.engine.installer import detect_stockfish


@dataclass(frozen=True)
class EngineLine:
    multipv: int
    cp: int | None
    mate: int | None
    depth: int
    seldepth: int
    nodes: int
    nps: int
    pv: list[str]
    san_pv: list[str]

    def to_dict(self) -> dict[str, Any]:
        return {
            "multipv": self.multipv,
            "cp": self.cp,
            "mate": self.mate,
            "depth": self.depth,
            "seldepth": self.seldepth,
            "nodes": self.nodes,
            "nps": self.nps,
            "pv": self.pv,
            "san_pv": self.san_pv,
        }


@dataclass(frozen=True)
class DeepDiveSnapshot:
    fen: str
    engine_name: str
    depth: int
    nodes: int
    nps: int
    time_ms: int
    lines: list[EngineLine] = field(default_factory=list)

    def to_dict(self) -> dict[str, Any]:
        return {
            "fen": self.fen,
            "engine_name": self.engine_name,
            "depth": self.depth,
            "nodes": self.nodes,
            "nps": self.nps,
            "time_ms": self.time_ms,
            "lines": [line.to_dict() for line in self.lines],
        }


def _score_to_white_cp_mate(score: chess.engine.PovScore) -> tuple[int | None, int | None]:
    white = score.white()
    if white.is_mate():
        return None, white.mate()
    return white.score(), None


def terminal_score(board: chess.Board) -> tuple[int | None, int | None]:
    """Return White-perspective (cp, mate) for a finished board position."""
    outcome = board.outcome()
    if outcome is None or outcome.winner is None:
        return 0, None
    # mate distance 1/-1 encodes winner cleanly when the game already ended
    return (None, 1) if outcome.winner == chess.WHITE else (None, -1)


def _info_to_line(board: chess.Board, info: dict[str, Any], rank: int) -> EngineLine:
    cp, mate = (None, None)
    if "score" in info:
        cp, mate = _score_to_white_cp_mate(info["score"])
    pv_moves: list[chess.Move] = list(info.get("pv") or [])
    pv_uci: list[str] = []
    san_pv: list[str] = []
    sim = board.copy(stack=False)
    for move in pv_moves[:10]:
        if move not in sim.legal_moves:
            break
        san_pv.append(sim.san(move))
        pv_uci.append(move.uci())
        sim.push(move)
    return EngineLine(
        multipv=int(info.get("multipv", rank)),
        cp=cp,
        mate=mate,
        depth=int(info.get("depth", 0)),
        seldepth=int(info.get("seldepth", 0)),
        nodes=int(info.get("nodes", 0)),
        nps=int(info.get("nps", 0)),
        pv=pv_uci,
        san_pv=san_pv,
    )


class StockfishService:
    """Thread-safe UCI wrapper keeping separate engines for game review and live deep dive."""

    def __init__(self, settings: EngineSettings, bin_dir: Path) -> None:
        self._settings = settings
        self._bin_dir = bin_dir
        self._review_lock = threading.Lock()
        self._deep_lock = threading.Lock()
        self._review_engine: chess.engine.SimpleEngine | None = None
        self._deep_engine: chess.engine.SimpleEngine | None = None
        self._engine_name: str = ""
        self._binary_path: Path | None = detect_stockfish(settings.stockfish_path, bin_dir)

    @property
    def binary_path(self) -> Path | None:
        return self._binary_path

    @property
    def engine_name(self) -> str:
        return self._engine_name or (self._binary_path.name if self._binary_path else "")

    def refresh_detection(self) -> Path | None:
        self._binary_path = detect_stockfish(self._settings.stockfish_path, self._bin_dir)
        return self._binary_path

    def reconfigure(self, settings: EngineSettings) -> None:
        self._settings = settings
        new_binary = detect_stockfish(settings.stockfish_path, self._bin_dir)
        self.close()
        self._binary_path = new_binary

    def _spawn(self) -> chess.engine.SimpleEngine:
        binary = self._binary_path or self.refresh_detection()
        if binary is None:
            raise RuntimeError("Stockfish binary not found. Install it or set its path in Settings.")
        # use synchronous popen_uci in worker threads to avoid Windows SelectorEventLoop errors
        engine = chess.engine.SimpleEngine.popen_uci(str(binary))
        cfg: dict[str, Any] = {}
        if "Threads" in engine.options:
            cfg["Threads"] = self._settings.threads
        if "Hash" in engine.options:
            cfg["Hash"] = self._settings.hash_mb
        if self._settings.syzygy_path and "SyzygyPath" in engine.options:
            cfg["SyzygyPath"] = self._settings.syzygy_path
        if cfg:
            engine.configure(cfg)
        self._engine_name = engine.id.get("name", binary.name)
        return engine

    def _get_review_engine(self) -> chess.engine.SimpleEngine:
        if self._review_engine is None:
            self._review_engine = self._spawn()
        return self._review_engine

    def _get_deep_engine(self) -> chess.engine.SimpleEngine:
        if self._deep_engine is None:
            self._deep_engine = self._spawn()
        return self._deep_engine

    def close(self) -> None:
        for lock, attr in ((self._review_lock, "_review_engine"), (self._deep_lock, "_deep_engine")):
            with lock:
                engine = getattr(self, attr)
                if engine is not None:
                    try:
                        engine.quit()
                    except Exception:
                        pass
                    setattr(self, attr, None)

    def analyze_position(self, fen: str, depth: int, multipv: int = 2) -> list[EngineLine]:
        board = chess.Board(fen)
        if board.is_game_over():
            cp, mate = terminal_score(board)
            return [EngineLine(multipv=1, cp=cp, mate=mate, depth=0, seldepth=0, nodes=0, nps=0, pv=[], san_pv=[])]

        legal_count = board.legal_moves.count()
        effective_mpv = max(1, min(multipv, legal_count))
        with self._review_lock:
            engine = self._get_review_engine()
            raw = engine.analyse(board, chess.engine.Limit(depth=depth), multipv=effective_mpv)
            infos = raw if isinstance(raw, list) else [raw]
            return [_info_to_line(board, info, idx + 1) for idx, info in enumerate(infos)]

    def stream_deep_dive(
        self,
        fen: str,
        depth: int | None,
        multipv: int,
        stop_event: threading.Event,
        on_update: Callable[[DeepDiveSnapshot], None],
        throttle_ms: int = 120,
    ) -> DeepDiveSnapshot:
        board = chess.Board(fen)
        if board.is_game_over():
            cp, mate = terminal_score(board)
            snap = DeepDiveSnapshot(
                fen=fen,
                engine_name=self.engine_name or "Stockfish",
                depth=0,
                nodes=0,
                nps=0,
                time_ms=0,
                lines=[EngineLine(multipv=1, cp=cp, mate=mate, depth=0, seldepth=0, nodes=0, nps=0, pv=[], san_pv=[])],
            )
            on_update(snap)
            return snap

        legal_count = board.legal_moves.count()
        effective_mpv = max(1, min(multipv, legal_count))
        limit = chess.engine.Limit(depth=depth) if depth else None
        started = time.monotonic()
        last_emit = 0.0
        by_mpv: dict[int, EngineLine] = {}
        latest = DeepDiveSnapshot(
            fen=fen,
            engine_name=self.engine_name or "Stockfish",
            depth=0,
            nodes=0,
            nps=0,
            time_ms=0,
            lines=[],
        )

        with self._deep_lock:
            engine = self._get_deep_engine()
            with engine.analysis(board, limit, multipv=effective_mpv) as analysis:
                for info in analysis:
                    if stop_event.is_set():
                        analysis.stop()
                        break
                    if "pv" not in info and "score" not in info:
                        continue
                    rank = int(info.get("multipv", 1))
                    line = _info_to_line(board, info, rank)
                    by_mpv[rank] = line
                    now = time.monotonic()
                    if (now - last_emit) * 1000.0 >= throttle_ms:
                        ordered = [by_mpv[k] for k in sorted(by_mpv)]
                        top = ordered[0]
                        latest = DeepDiveSnapshot(
                            fen=fen,
                            engine_name=self.engine_name,
                            depth=max(l.depth for l in ordered),
                            nodes=max(l.nodes for l in ordered),
                            nps=max(l.nps for l in ordered),
                            time_ms=int((now - started) * 1000.0),
                            lines=ordered,
                        )
                        if top.depth > 0:
                            on_update(latest)
                            last_emit = now

            if by_mpv:
                ordered = [by_mpv[k] for k in sorted(by_mpv)]
                latest = DeepDiveSnapshot(
                    fen=fen,
                    engine_name=self.engine_name,
                    depth=max(l.depth for l in ordered),
                    nodes=max(l.nodes for l in ordered),
                    nps=max(l.nps for l in ordered),
                    time_ms=int((time.monotonic() - started) * 1000.0),
                    lines=ordered,
                )
                on_update(latest)
        return latest
