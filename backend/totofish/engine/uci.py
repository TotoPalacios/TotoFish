from __future__ import annotations

import os
import queue
import shlex
import subprocess
import threading
import time
from concurrent.futures import ThreadPoolExecutor
from dataclasses import dataclass, field
from pathlib import Path
from typing import Any, Callable

import chess
import chess.engine

from totofish.config import EngineSettings
from totofish.engine.installer import detect_stockfish


def _popen_kwargs() -> dict[str, Any]:
    if os.name == "nt":
        return {"creationflags": getattr(subprocess, "CREATE_NO_WINDOW", 0)}
    return {}


def split_engine_cmd(cmd: str, is_windows: bool | None = None) -> list[str]:
    """Parse a custom UCI command safely on both POSIX and Windows."""
    win = (os.name == "nt") if is_windows is None else is_windows
    raw = shlex.split(cmd.strip(), posix=not win)
    cleaned: list[str] = []
    for token in raw:
        if len(token) >= 2 and token[0] == token[-1] and token[0] in ('"', "'"):
            token = token[1:-1]
        elif win and "=" in token:
            key, val = token.split("=", 1)
            if len(val) >= 2 and val[0] == val[-1] and val[0] in ('"', "'"):
                token = f"{key}={val[1:-1]}"
        if token:
            cleaned.append(token)
    return cleaned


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
    """Thread-safe UCI wrapper with a warm worker pool for reviews plus isolated deep dive and sparring engines."""

    def __init__(self, settings: EngineSettings, bin_dir: Path) -> None:
        self._settings = settings
        self._bin_dir = bin_dir
        self._review_lock = threading.Lock()
        self._deep_lock = threading.Lock()
        self._sparring_lock = threading.Lock()
        self._pool_lock = threading.Lock()
        self._pool_exec_lock = threading.Lock()
        self._closed = threading.Event()
        self._review_engine: chess.engine.SimpleEngine | None = None
        self._deep_engine: chess.engine.SimpleEngine | None = None
        self._sparring_engine: chess.engine.SimpleEngine | None = None
        self._pool: list[chess.engine.SimpleEngine] = []
        self._sparring_cmd_key: str = ""
        self._engine_name: str = ""
        self._binary_path: Path | None = detect_stockfish(settings.stockfish_path, bin_dir)

    @property
    def binary_path(self) -> Path | None:
        return self._binary_path

    @property
    def engine_name(self) -> str:
        return self._engine_name or (self._binary_path.name if self._binary_path else "")

    @property
    def review_workers(self) -> int:
        return max(1, int(self._settings.review_workers or 1))

    def refresh_detection(self) -> Path | None:
        self._binary_path = detect_stockfish(self._settings.stockfish_path, self._bin_dir)
        return self._binary_path

    def reconfigure(self, settings: EngineSettings) -> None:
        self._settings = settings
        new_binary = detect_stockfish(settings.stockfish_path, self._bin_dir)
        self.close()
        self._binary_path = new_binary
        self._closed.clear()

    def _spawn(self, *, threads: int | None = None, hash_mb: int | None = None) -> chess.engine.SimpleEngine:
        binary = self._binary_path or self.refresh_detection()
        if binary is None:
            raise RuntimeError("Stockfish binary not found. Install it or set its path in Settings.")
        # use synchronous popen_uci in worker threads to avoid Windows SelectorEventLoop errors
        engine = chess.engine.SimpleEngine.popen_uci(str(binary), **_popen_kwargs())
        cfg: dict[str, Any] = {}
        if "Threads" in engine.options:
            cfg["Threads"] = max(1, threads if threads is not None else self._settings.threads)
        if "Hash" in engine.options:
            cfg["Hash"] = max(16, hash_mb if hash_mb is not None else self._settings.hash_mb)
        if self._settings.syzygy_path and "SyzygyPath" in engine.options:
            cfg["SyzygyPath"] = self._settings.syzygy_path
        if cfg:
            engine.configure(cfg)
        self._engine_name = engine.id.get("name", binary.name)
        return engine

    def _spawn_worker(self, hash_mb: int = 64) -> chess.engine.SimpleEngine:
        return self._spawn(threads=1, hash_mb=hash_mb)

    def _ensure_pool(self, target_workers: int | None = None) -> list[chess.engine.SimpleEngine]:
        cap = self.review_workers
        desired = max(1, min(target_workers or cap, cap))
        with self._pool_lock:
            if self._closed.is_set():
                raise RuntimeError("StockfishService is closed.")
            missing = desired - len(self._pool)
            if missing > 0:
                if missing == 1:
                    created = [self._spawn_worker(hash_mb=64)]
                else:
                    with ThreadPoolExecutor(max_workers=missing) as ex:
                        created = list(ex.map(lambda _: self._spawn_worker(hash_mb=64), range(missing)))
                if self._closed.is_set():
                    for eng in created:
                        try:
                            eng.quit()
                        except Exception:
                            pass
                    raise RuntimeError("StockfishService is closed.")
                self._pool.extend(created)
            return list(self._pool[:desired])

    def warm_pool_async(self) -> None:
        if self._closed.is_set():
            return
        if not (self._binary_path or self.refresh_detection()):
            return

        def _warm() -> None:
            try:
                self._ensure_pool()
            except Exception:
                # startup prewarm is best-effort; explicit reviews surface real errors
                pass

        threading.Thread(target=_warm, daemon=True, name="totofish-pool-warm").start()

    def _get_review_engine(self) -> chess.engine.SimpleEngine:
        if self._review_engine is None:
            self._review_engine = self._spawn()
        return self._review_engine

    def _get_deep_engine(self) -> chess.engine.SimpleEngine:
        if self._deep_engine is None:
            self._deep_engine = self._spawn()
        return self._deep_engine

    def _get_sparring_engine(self, custom_cmd: str | None) -> chess.engine.SimpleEngine:
        cmd_key = (custom_cmd or "").strip()
        if self._sparring_engine is not None and self._sparring_cmd_key != cmd_key:
            try:
                self._sparring_engine.quit()
            except Exception:
                pass
            self._sparring_engine = None

        if self._sparring_engine is None:
            if cmd_key:
                argv = split_engine_cmd(cmd_key)
                if not argv:
                    raise RuntimeError("Custom sparring engine command is empty.")
                self._sparring_engine = chess.engine.SimpleEngine.popen_uci(argv, **_popen_kwargs())
            else:
                # keep sparring on its own instance so UCI_LimitStrength never affects reviews
                self._sparring_engine = self._spawn()
            self._sparring_cmd_key = cmd_key
        return self._sparring_engine

    def close(self) -> None:
        self._closed.set()
        with self._pool_lock:
            pool_copy = list(self._pool)
            self._pool.clear()
        for eng in pool_copy:
            try:
                eng.quit()
            except Exception:
                pass
        for lock, attr in (
            (self._review_lock, "_review_engine"),
            (self._deep_lock, "_deep_engine"),
            (self._sparring_lock, "_sparring_engine"),
        ):
            with lock:
                engine = getattr(self, attr)
                if engine is not None:
                    try:
                        engine.quit()
                    except Exception:
                        pass
                    setattr(self, attr, None)
        self._sparring_cmd_key = ""

    def analyze_position(
        self,
        fen: str,
        depth: int,
        multipv: int = 2,
        node_limit: int | None = None,
    ) -> list[EngineLine]:
        board = chess.Board(fen)
        if board.is_game_over():
            cp, mate = terminal_score(board)
            return [EngineLine(multipv=1, cp=cp, mate=mate, depth=0, seldepth=0, nodes=0, nps=0, pv=[], san_pv=[])]

        legal_count = board.legal_moves.count()
        effective_mpv = max(1, min(multipv, legal_count))
        limit = chess.engine.Limit(depth=depth, nodes=node_limit)
        with self._review_lock:
            engine = self._get_review_engine()
            raw = engine.analyse(board, limit, multipv=effective_mpv)
            infos = raw if isinstance(raw, list) else [raw]
            return [_info_to_line(board, info, idx + 1) for idx, info in enumerate(infos)]

    def analyze_batch(
        self,
        batches: list[list[tuple[Any, str, int, int, int | None]]],
        *,
        on_item: Callable[[Any, list[EngineLine]], None] | None = None,
        cancel_event: threading.Event | None = None,
    ) -> dict[Any, list[EngineLine]]:
        non_empty = [b for b in batches if b]
        if not non_empty:
            return {}

        results: dict[Any, list[EngineLine]] = {}
        results_lock = threading.Lock()
        work_q: queue.Queue[list[tuple[Any, str, int, int, int | None]]] = queue.Queue()
        for batch in non_empty:
            work_q.put(batch)

        with self._pool_exec_lock:
            workers = self._ensure_pool(self.review_workers)
            active = workers[: max(1, min(len(workers), len(non_empty)))]

            def _run_worker(eng: chess.engine.SimpleEngine) -> None:
                while True:
                    if cancel_event is not None and cancel_event.is_set():
                        return
                    try:
                        batch = work_q.get_nowait()
                    except queue.Empty:
                        return
                    for key, fen, depth, multipv, node_limit in batch:
                        if cancel_event is not None and cancel_event.is_set():
                            return
                        board = chess.Board(fen)
                        if board.is_game_over():
                            cp, mate = terminal_score(board)
                            lines = [
                                EngineLine(multipv=1, cp=cp, mate=mate, depth=0, seldepth=0, nodes=0, nps=0, pv=[], san_pv=[])
                            ]
                        else:
                            legal_count = board.legal_moves.count()
                            effective_mpv = max(1, min(multipv, legal_count))
                            lim = chess.engine.Limit(depth=depth, nodes=node_limit)
                            raw = eng.analyse(board, lim, multipv=effective_mpv)
                            infos = raw if isinstance(raw, list) else [raw]
                            lines = [_info_to_line(board, info, idx + 1) for idx, info in enumerate(infos)]
                        with results_lock:
                            results[key] = lines
                        if on_item is not None:
                            on_item(key, lines)

            if len(active) == 1:
                _run_worker(active[0])
            else:
                with ThreadPoolExecutor(max_workers=len(active)) as ex:
                    list(ex.map(_run_worker, active))

        return results

    def play_sparring_move(
        self,
        fen: str,
        elo: int = 1600,
        full_strength: bool = False,
        movetime_ms: int = 350,
        custom_engine_cmd: str | None = None,
    ) -> dict[str, Any]:
        board = chess.Board(fen)
        if board.is_game_over():
            cp, mate = terminal_score(board)
            outcome = board.outcome()
            return {
                "uci": None,
                "san": None,
                "fen_after": board.fen(),
                "game_over": True,
                "outcome": outcome.termination.name if outcome else None,
                "winner": "white" if outcome and outcome.winner is True else ("black" if outcome and outcome.winner is False else "draw"),
                "eval_cp": cp,
                "eval_mate": mate,
                "engine_name": self.engine_name,
            }

        clamped_elo = max(1320, min(3190, int(elo)))
        with self._sparring_lock:
            engine = self._get_sparring_engine(custom_engine_cmd)
            if not custom_engine_cmd:
                cfg: dict[str, Any] = {}
                if "UCI_LimitStrength" in engine.options:
                    cfg["UCI_LimitStrength"] = not full_strength
                if not full_strength and "UCI_Elo" in engine.options:
                    cfg["UCI_Elo"] = clamped_elo
                if cfg:
                    engine.configure(cfg)
            limit = chess.engine.Limit(time=max(0.08, movetime_ms / 1000.0))
            played = engine.play(board, limit)
            move = played.move
            if move is None or move not in board.legal_moves:
                raise RuntimeError("Sparring engine did not return a legal move.")
            san = board.san(move)
            board.push(move)
            engine_label = engine.id.get("name", "Stockfish")

        # evaluate the resulting board at full strength on the review engine for an honest eval bar
        eval_cp: int | None = None
        eval_mate: int | None = None
        if board.is_game_over():
            eval_cp, eval_mate = terminal_score(board)
        else:
            try:
                lines = self.analyze_position(board.fen(), depth=10, multipv=1)
                if lines:
                    eval_cp, eval_mate = lines[0].cp, lines[0].mate
            except Exception:
                pass

        outcome = board.outcome() if board.is_game_over() else None
        winner = None
        if outcome is not None:
            winner = "white" if outcome.winner is True else ("black" if outcome.winner is False else "draw")

        return {
            "uci": move.uci(),
            "san": san,
            "fen_after": board.fen(),
            "game_over": board.is_game_over(),
            "outcome": outcome.termination.name if outcome else None,
            "winner": winner,
            "eval_cp": eval_cp,
            "eval_mate": eval_mate,
            "engine_name": engine_label,
        }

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
