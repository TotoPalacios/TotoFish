from __future__ import annotations

import threading
from typing import Any

from totofish.analysis.drills import extract_drills_from_review
from totofish.analysis.explainer import MoveExplainer
from totofish.analysis.openings import OpeningBook
from totofish.analysis.reviewer import ReviewCancelledError, review_game
from totofish.db.store import Store


class BatchReviewManager:
    """Runs sequential background reviews for unreviewed games in SQLite."""

    def __init__(
        self,
        store: Store,
        engine: Any,
        openings: OpeningBook,
        explainer: MoveExplainer,
    ) -> None:
        self._store = store
        self._engine = engine
        self._openings = openings
        self._explainer = explainer
        self._lock = threading.Lock()
        self._cancel_event = threading.Event()
        self._thread: threading.Thread | None = None
        self._state: dict[str, Any] = {
            "running": False,
            "done": 0,
            "total": 0,
            "current_game_id": None,
            "current_label": None,
            "current_ply_pct": 0.0,
            "drills_created": 0,
            "errors": [],
            "cancelled": False,
            "depth": 18,
            "mode": "fast",
        }

    def status(self) -> dict[str, Any]:
        with self._lock:
            return {**self._state, "errors": list(self._state["errors"])}

    def cancel(self) -> dict[str, Any]:
        with self._lock:
            if self._state["running"]:
                self._cancel_event.set()
                self._state["cancelled"] = True
            return {**self._state, "errors": list(self._state["errors"])}

    def start(
        self,
        *,
        depth: int = 18,
        mode: str | None = "fast",
        limit: int = 50,
        source: str | None = None,
        player: str | None = None,
        auto_drills: bool = True,
    ) -> dict[str, Any]:
        with self._lock:
            if self._state["running"]:
                return {**self._state, "errors": list(self._state["errors"])}
            games = self._store.list_unreviewed_games(limit=limit, source=source, player=player)
            if not games:
                self._state = {
                    "running": False,
                    "done": 0,
                    "total": 0,
                    "current_game_id": None,
                    "current_label": None,
                    "current_ply_pct": 0.0,
                    "drills_created": 0,
                    "errors": [],
                    "cancelled": False,
                    "depth": depth,
                    "mode": mode or "exact",
                }
                return {**self._state}

            self._cancel_event = threading.Event()
            self._state = {
                "running": True,
                "done": 0,
                "total": len(games),
                "current_game_id": games[0]["id"],
                "current_label": f"{games[0]['white_player']} vs {games[0]['black_player']}",
                "current_ply_pct": 0.0,
                "drills_created": 0,
                "errors": [],
                "cancelled": False,
                "depth": depth,
                "mode": mode or "exact",
            }
            worker = threading.Thread(
                target=self._run_batch,
                args=(games, depth, mode, player, auto_drills),
                daemon=True,
            )
            self._thread = worker
            worker.start()
            return {**self._state}

    def _run_batch(
        self,
        games: list[dict[str, Any]],
        depth: int,
        mode: str | None,
        player: str | None,
        auto_drills: bool,
    ) -> None:
        try:
            for idx, game in enumerate(games):
                if self._cancel_event.is_set():
                    break
                label = f"{game['white_player']} vs {game['black_player']}"
                with self._lock:
                    self._state["current_game_id"] = game["id"]
                    self._state["current_label"] = label
                    self._state["current_ply_pct"] = 0.0

                def on_prog(done: int, total: int, _: Any) -> None:
                    with self._lock:
                        self._state["current_ply_pct"] = round(done / max(1, total) * 100.0, 1)

                try:
                    review_meta, move_reviews = review_game(
                        game,
                        self._engine,
                        self._openings,
                        self._explainer,
                        depth=depth if mode in (None, "exact") else None,
                        on_progress=on_prog,
                        cancel_event=self._cancel_event,
                        mode=mode,
                        eval_cache=self._store,
                    )
                    self._store.save_review(game["id"], review_meta, move_reviews)
                    created = 0
                    if auto_drills:
                        saved_review = self._store.get_latest_review(game["id"])
                        if saved_review:
                            for d in extract_drills_from_review(game, saved_review, player=player):
                                _, is_new = self._store.upsert_drill(d)
                                if is_new:
                                    created += 1
                    with self._lock:
                        self._state["done"] = idx + 1
                        self._state["drills_created"] += created
                        self._state["current_ply_pct"] = 100.0
                except ReviewCancelledError:
                    with self._lock:
                        self._state["cancelled"] = True
                    break
                except Exception as exc:
                    with self._lock:
                        self._state["errors"].append({"game_id": game["id"], "error": str(exc)})
                        self._state["done"] = idx + 1
        finally:
            with self._lock:
                self._state["running"] = False
                self._state["current_game_id"] = None
                self._state["current_label"] = None
