from __future__ import annotations

import asyncio
import json
import platform
import threading
from contextlib import asynccontextmanager
from pathlib import Path
from typing import Any, AsyncIterator

import chess
from fastapi import FastAPI, File, HTTPException, Query, Request, UploadFile
from fastapi.middleware.cors import CORSMiddleware
from fastapi.responses import FileResponse, JSONResponse, PlainTextResponse, StreamingResponse
from fastapi.staticfiles import StaticFiles
from pydantic import BaseModel, Field

from totofish import __version__
from totofish.analysis.batch import BatchReviewManager
from totofish.analysis.diagnostics import compute_diagnostics, summarize_woodpecker_groups
from totofish.analysis.drills import compute_sm2, extract_drills_from_review
from totofish.analysis.explainer import RuleBasedExplainer
from totofish.analysis.explorer import lookup_opening_explorer, lookup_tablebase, query_personal_explorer
from totofish.analysis.llm_explainer import LlmMoveNarrator, check_llm_connection
from totofish.analysis.openings import OpeningBook
from totofish.analysis.repertoire import (
    add_repertoire_move,
    compute_repertoire_srs,
    export_repertoire_pgn,
    import_repertoire_pgn,
)
from totofish.analysis.reviewer import (
    ReviewCancelledError,
    deep_review_key_moments,
    export_annotated_pgn,
    review_game,
)
from totofish.config import AppPaths, EngineSettings
from totofish.db.store import Store
from totofish.engine.installer import detect_stockfish, install_stockfish, verify_stockfish
from totofish.engine.uci import DeepDiveSnapshot, StockfishService
from totofish.importers.chesscom import fetch_chesscom_games
from totofish.importers.lichess import fetch_lichess_games
from totofish.importers.pgn import parse_pgn_games

DEFAULT_FRONTEND_DIST = Path(__file__).resolve().parents[3] / "frontend" / "dist"


class SettingsUpdate(BaseModel):
    stockfish_path: str | None = None
    threads: int | None = Field(default=None, ge=1, le=128)
    review_workers: int | None = Field(default=None, ge=0, le=32)
    review_mode: str | None = None
    hash_mb: int | None = Field(default=None, ge=16, le=65536)
    review_depth: int | None = Field(default=None, ge=6, le=36)
    deep_depth: int | None = Field(default=None, ge=10, le=50)
    deep_multipv: int | None = Field(default=None, ge=1, le=5)
    syzygy_path: str | None = None
    default_chesscom_user: str | None = None
    default_lichess_user: str | None = None
    llm_enabled: bool | None = None
    llm_provider: str | None = None
    llm_base_url: str | None = None
    llm_model: str | None = None
    llm_api_key: str | None = None
    llm_auto_key_moments: bool | None = None
    sparring_elo: int | None = Field(default=None, ge=1320, le=3190)
    sparring_engine_cmd: str | None = None


class PgnImportRequest(BaseModel):
    pgn: str


class ChessComImportRequest(BaseModel):
    username: str
    limit: int = Field(default=15, ge=1, le=100)
    months: int | None = Field(default=None, ge=1, le=24)


class LichessImportRequest(BaseModel):
    username: str
    limit: int = Field(default=15, ge=1, le=100)


class ReviewRequest(BaseModel):
    depth: int | None = Field(default=None, ge=6, le=36)
    mode: str | None = None
    node_limit: int | None = Field(default=None, ge=5000, le=50_000_000)


class DeepReviewRequest(BaseModel):
    depth: int | None = Field(default=None, ge=12, le=42)
    multipv: int | None = Field(default=None, ge=1, le=5)
    max_positions: int = Field(default=10, ge=1, le=25)


class BatchReviewStartRequest(BaseModel):
    depth: int | None = Field(default=None, ge=6, le=36)
    mode: str | None = None
    limit: int = Field(default=50, ge=1, le=500)
    source: str | None = None
    player: str | None = None
    auto_drills: bool = True


class DrillGenerateRequest(BaseModel):
    player: str | None = None
    min_pv_gap_win: float = Field(default=8.0, ge=3.0, le=60.0)


class DrillAttemptRequest(BaseModel):
    solved: bool
    elapsed_ms: int = Field(default=0, ge=0, le=3_600_000)
    mode: str = "srs"
    cycle_id: int | None = None


class WoodpeckerCreateRequest(BaseModel):
    name: str = "Woodpecker Set"
    size: int = Field(default=20, ge=1, le=200)
    player: str | None = None
    tag: str | None = None
    color: str | None = None
    min_pv_gap_win: float | None = Field(default=None, ge=0.0, le=60.0)
    drill_ids: list[int] | None = None


class RepertoireCreateRequest(BaseModel):
    name: str
    color: str = "white"
    root_fen: str | None = None


class RepertoireMoveRequest(BaseModel):
    fen: str
    move_uci: str
    comment: str = ""


class RepertoireImportPgnRequest(BaseModel):
    pgn: str


class RepertoireReviewRequest(BaseModel):
    rating: int = Field(ge=1, le=4)


class SparringMoveRequest(BaseModel):
    fen: str
    elo: int | None = Field(default=None, ge=1320, le=3190)
    full_strength: bool = False
    movetime_ms: int = Field(default=350, ge=100, le=3000)
    use_custom_engine: bool = False


class LlmTestRequest(BaseModel):
    llm_provider: str | None = None
    llm_base_url: str | None = None
    llm_model: str | None = None
    llm_api_key: str | None = None


def _sse(event: str, payload: dict[str, Any]) -> str:
    return f"event: {event}\ndata: {json.dumps(payload)}\n\n"


def _load_engine_settings(store: Store) -> EngineSettings:
    return EngineSettings.from_dict(store.get_settings())


def _public_settings(raw: dict[str, Any]) -> dict[str, Any]:
    current = EngineSettings.from_dict(raw)
    data = current.to_dict()
    has_key = bool(data.pop("llm_api_key", None))
    data["llm_api_key_set"] = has_key
    data["default_chesscom_user"] = raw.get("default_chesscom_user", "palaci0s")
    data["default_lichess_user"] = raw.get("default_lichess_user", "")
    return data


def _engine_status(engine: StockfishService, settings: EngineSettings, bin_dir: Path) -> dict[str, Any]:
    binary = detect_stockfish(settings.stockfish_path, bin_dir)
    if binary is None:
        return {
            "available": False,
            "path": None,
            "name": None,
            "author": None,
            "error": "Stockfish not found. Download it or set a binary path in Settings.",
        }
    try:
        info = verify_stockfish(binary, timeout=5.0)
        return {
            "available": True,
            "path": info.path,
            "name": info.name,
            "author": info.author,
            "error": None,
        }
    except Exception as exc:
        return {
            "available": False,
            "path": str(binary),
            "name": engine.engine_name or None,
            "author": None,
            "error": str(exc),
        }


def create_app(
    paths: AppPaths | None = None,
    frontend_dist: Path | None = None,
    prewarm: bool = True,
) -> FastAPI:
    app_paths = paths or AppPaths.default()
    app_paths.ensure_dirs()
    store = Store(app_paths.db_path)
    settings = _load_engine_settings(store)
    engine = StockfishService(settings, app_paths.bin_dir)
    explainer = RuleBasedExplainer()
    openings = OpeningBook.default()
    batch = BatchReviewManager(store, engine, openings, explainer)
    dist_dir = frontend_dist if frontend_dist is not None else DEFAULT_FRONTEND_DIST

    @asynccontextmanager
    async def lifespan(_: FastAPI) -> AsyncIterator[None]:
        if prewarm:
            engine.warm_pool_async()
        try:
            yield
        finally:
            batch.cancel()
            engine.close()
            store.close()

    app = FastAPI(title="TotoFish", version=__version__, lifespan=lifespan)
    app.state.paths = app_paths
    app.state.store = store
    app.state.engine = engine

    app.add_middleware(
        CORSMiddleware,
        allow_origins=["http://localhost:5173", "http://127.0.0.1:5173"],
        allow_credentials=True,
        allow_methods=["*"],
        allow_headers=["*"],
    )

    def _auto_extract_drills(game: dict[str, Any], saved_review: dict[str, Any] | None) -> int:
        if not saved_review:
            return 0
        count = 0
        for d in extract_drills_from_review(game, saved_review):
            _, created = store.upsert_drill(d)
            if created:
                count += 1
        return count

    @app.get("/api/health")
    async def health() -> dict[str, Any]:
        current = _load_engine_settings(store)
        status = await asyncio.to_thread(_engine_status, engine, current, app_paths.bin_dir)
        return {
            "ok": True,
            "version": __version__,
            "platform": platform.system(),
            "machine": platform.machine(),
            "db_path": str(app_paths.db_path),
            "engine": status,
        }

    @app.get("/api/settings")
    async def get_settings() -> dict[str, Any]:
        return _public_settings(store.get_settings())

    @app.put("/api/settings")
    async def put_settings(body: SettingsUpdate) -> dict[str, Any]:
        raw = store.get_settings()
        updates = body.model_dump(exclude_unset=True)
        merged = {**raw, **updates}
        # allow clearing optional paths via empty string while preserving saved key when omitted
        for key in ("stockfish_path", "syzygy_path", "sparring_engine_cmd"):
            if key in updates and not updates[key]:
                merged[key] = None
        if "llm_api_key" in updates and updates["llm_api_key"] == "":
            merged["llm_api_key"] = None
        new_engine_settings = EngineSettings.from_dict(merged)
        persist = new_engine_settings.to_dict()
        persist["default_chesscom_user"] = merged.get("default_chesscom_user", "palaci0s")
        persist["default_lichess_user"] = merged.get("default_lichess_user", "")
        store.update_settings(persist)
        await asyncio.to_thread(engine.reconfigure, new_engine_settings)
        if prewarm:
            engine.warm_pool_async()
        return _public_settings(persist)

    @app.post("/api/settings/test-llm")
    async def api_test_llm(body: LlmTestRequest | None = None) -> dict[str, Any]:
        raw = store.get_settings()
        if body:
            overrides = body.model_dump(exclude_unset=True, exclude_none=True)
            if overrides.get("llm_api_key") == "":
                overrides.pop("llm_api_key", None)
            raw = {**raw, **overrides}
        cfg = EngineSettings.from_dict(raw)
        try:
            return await asyncio.to_thread(check_llm_connection, cfg)
        except Exception as exc:
            raise HTTPException(status_code=502, detail=f"LLM test failed: {exc}") from exc

    @app.post("/api/engine/install")
    async def api_install_engine() -> dict[str, Any]:
        try:
            info = await asyncio.to_thread(install_stockfish, app_paths.bin_dir)
        except Exception as exc:
            raise HTTPException(status_code=500, detail=f"Failed to install Stockfish: {exc}") from exc

        raw = store.get_settings()
        raw["stockfish_path"] = info.path
        new_settings = EngineSettings.from_dict(raw)
        store.update_settings(new_settings.to_dict())
        await asyncio.to_thread(engine.reconfigure, new_settings)
        return {
            "available": True,
            "path": info.path,
            "name": info.name,
            "author": info.author,
            "error": None,
        }

    @app.get("/api/games")
    async def list_games(
        source: str | None = Query(default=None),
        q: str | None = Query(default=None),
        limit: int = Query(default=100, ge=1, le=500),
        offset: int = Query(default=0, ge=0),
    ) -> dict[str, Any]:
        games = store.list_games(source=source, q=q, limit=limit, offset=offset)
        return {"games": games}

    @app.get("/api/games/{game_id}")
    async def get_game(game_id: int) -> dict[str, Any]:
        game = store.get_game(game_id)
        if not game:
            raise HTTPException(status_code=404, detail="Game not found.")
        review = store.get_latest_review(game_id)
        parsed = parse_pgn_games(game["pgn"], source=game["source"])
        moves = parsed[0]["moves"] if parsed else []
        return {"game": game, "moves": moves, "review": review}

    @app.delete("/api/games/{game_id}")
    async def delete_game(game_id: int) -> dict[str, Any]:
        deleted = store.delete_game(game_id)
        if not deleted:
            raise HTTPException(status_code=404, detail="Game not found.")
        return {"deleted": True}

    def _save_imported(games: list[dict[str, Any]]) -> dict[str, Any]:
        imported = 0
        skipped = 0
        saved: list[dict[str, Any]] = []
        for item in games:
            record, created = store.upsert_game(item)
            if created:
                imported += 1
            else:
                skipped += 1
            saved.append(record)
        return {"imported": imported, "skipped": skipped, "games": saved}

    @app.post("/api/import/pgn")
    async def import_pgn(body: PgnImportRequest) -> dict[str, Any]:
        if not body.pgn.strip():
            raise HTTPException(status_code=400, detail="PGN text is empty.")
        parsed = parse_pgn_games(body.pgn, source="pgn")
        if not parsed:
            raise HTTPException(status_code=400, detail="No valid chess games found in PGN.")
        return _save_imported(parsed)

    @app.post("/api/import/pgn-file")
    async def import_pgn_file(file: UploadFile = File(...)) -> dict[str, Any]:
        content = (await file.read()).decode("utf-8", errors="replace")
        parsed = parse_pgn_games(content, source="pgn")
        if not parsed:
            raise HTTPException(status_code=400, detail="No valid chess games found in uploaded file.")
        return _save_imported(parsed)

    @app.post("/api/import/chesscom")
    async def import_chesscom(body: ChessComImportRequest) -> dict[str, Any]:
        try:
            games = await fetch_chesscom_games(body.username, limit=body.limit, months=body.months)
        except ValueError as exc:
            raise HTTPException(status_code=404, detail=str(exc)) from exc
        except RuntimeError as exc:
            raise HTTPException(status_code=429, detail=str(exc)) from exc
        except Exception as exc:
            raise HTTPException(status_code=502, detail=f"Chess.com fetch failed: {exc}") from exc
        store.update_settings({"default_chesscom_user": body.username.strip()})
        return _save_imported(games)

    @app.post("/api/import/lichess")
    async def import_lichess(body: LichessImportRequest) -> dict[str, Any]:
        try:
            games = await fetch_lichess_games(body.username, limit=body.limit)
        except ValueError as exc:
            raise HTTPException(status_code=404, detail=str(exc)) from exc
        except RuntimeError as exc:
            raise HTTPException(status_code=429, detail=str(exc)) from exc
        except Exception as exc:
            raise HTTPException(status_code=502, detail=f"Lichess fetch failed: {exc}") from exc
        store.update_settings({"default_lichess_user": body.username.strip()})
        return _save_imported(games)

    @app.post("/api/games/{game_id}/review")
    async def run_review(
        game_id: int,
        request: Request,
        body: ReviewRequest | None = None,
        stream: bool = Query(default=True),
    ) -> Any:
        game = store.get_game(game_id)
        if not game:
            raise HTTPException(status_code=404, detail="Game not found.")
        current = _load_engine_settings(store)
        if body and body.mode:
            req_mode: str | None = body.mode
        elif body and body.depth is not None:
            req_mode = None
        else:
            req_mode = current.review_mode
        req_depth = (
            body.depth
            if (body and body.depth is not None)
            else (current.review_depth if req_mode in (None, "exact") else None)
        )
        req_nodes = body.node_limit if body else None
        narrator = LlmMoveNarrator(current) if (current.llm_enabled and current.llm_auto_key_moments) else None

        if not stream:
            try:
                review_meta, move_reviews = await asyncio.to_thread(
                    lambda: review_game(
                        game,
                        engine,
                        openings,
                        explainer,
                        depth=req_depth,
                        llm_narrator=narrator,
                        mode=req_mode,
                        node_limit=req_nodes,
                        eval_cache=store,
                    )
                )
            except Exception as exc:
                raise HTTPException(status_code=500, detail=str(exc)) from exc
            store.save_review(game_id, review_meta, move_reviews)
            saved = store.get_latest_review(game_id)
            _auto_extract_drills(game, saved)
            return {"review": saved}

        loop = asyncio.get_running_loop()
        queue: asyncio.Queue[tuple[str, dict[str, Any]] | None] = asyncio.Queue()
        cancel_event = threading.Event()

        def emit(event: str, payload: dict[str, Any]) -> None:
            loop.call_soon_threadsafe(queue.put_nowait, (event, payload))

        def worker() -> None:
            try:
                review_meta, move_reviews = review_game(
                    game,
                    engine,
                    openings,
                    explainer,
                    depth=req_depth,
                    on_progress=lambda done, total, _: emit(
                        "progress",
                        {"done": done, "total": total, "percent": round(done / max(1, total) * 100, 1)},
                    ),
                    cancel_event=cancel_event,
                    llm_narrator=narrator,
                    mode=req_mode,
                    node_limit=req_nodes,
                    eval_cache=store,
                )
                store.save_review(game_id, review_meta, move_reviews)
                saved = store.get_latest_review(game_id)
                _auto_extract_drills(game, saved)
                emit("done", {"review": saved})
            except ReviewCancelledError:
                pass
            except Exception as exc:
                emit("error", {"message": str(exc)})
            finally:
                loop.call_soon_threadsafe(queue.put_nowait, None)

        threading.Thread(target=worker, daemon=True).start()

        async def event_stream() -> AsyncIterator[str]:
            try:
                while True:
                    if await request.is_disconnected():
                        cancel_event.set()
                        break
                    try:
                        item = await asyncio.wait_for(queue.get(), timeout=0.4)
                    except asyncio.TimeoutError:
                        continue
                    if item is None:
                        break
                    event, payload = item
                    yield _sse(event, payload)
            finally:
                cancel_event.set()

        return StreamingResponse(
            event_stream(),
            media_type="text/event-stream",
            headers={"Cache-Control": "no-cache", "X-Accel-Buffering": "no"},
        )

    @app.post("/api/games/{game_id}/moves/{ply}/narrate")
    async def narrate_move(game_id: int, ply: int) -> dict[str, Any]:
        review = store.get_latest_review(game_id)
        if not review:
            raise HTTPException(status_code=404, detail="Review not found for game.")
        target = next((m for m in review["moves"] if m["ply"] == ply), None)
        if not target:
            raise HTTPException(status_code=404, detail="Move ply not found.")
        current = _load_engine_settings(store)
        if not current.llm_enabled:
            raise HTTPException(status_code=400, detail="Enable Coach LLM in Settings first.")
        narrator = LlmMoveNarrator(current)
        try:
            headline, detail = await asyncio.to_thread(
                narrator.narrate_move_record,
                target,
                review.get("opening_name") or None,
                True,
            )
        except Exception as exc:
            raise HTTPException(status_code=502, detail=f"LLM narration failed: {exc}") from exc
        store.update_move_explanation(review["id"], ply, headline, detail)
        return {"ply": ply, "headline": headline, "explanation": detail}

    @app.post("/api/games/{game_id}/deep-review")
    async def run_deep_review(
        game_id: int,
        body: DeepReviewRequest | None = None,
    ) -> StreamingResponse:
        game = store.get_game(game_id)
        if not game:
            raise HTTPException(status_code=404, detail="Game not found.")
        review = store.get_latest_review(game_id)
        if not review:
            raise HTTPException(status_code=400, detail="Run a full game review first.")

        current = _load_engine_settings(store)
        depth = body.depth if body and body.depth else current.deep_depth
        multipv = body.multipv if body and body.multipv else current.deep_multipv
        max_positions = body.max_positions if body else 10

        loop = asyncio.get_running_loop()
        queue: asyncio.Queue[tuple[str, dict[str, Any]] | None] = asyncio.Queue()

        def emit(event: str, payload: dict[str, Any]) -> None:
            loop.call_soon_threadsafe(queue.put_nowait, (event, payload))

        def worker() -> None:
            try:
                updated, cached, w_acc, b_acc, w_acpl, b_acpl, summary = deep_review_key_moments(
                    review,
                    review["moves"],
                    engine,
                    explainer,
                    depth=depth,
                    multipv=multipv,
                    max_positions=max_positions,
                    on_progress=lambda done, total, latest: emit(
                        "progress",
                        {
                            "done": done,
                            "total": total,
                            "percent": round(done / max(1, total) * 100, 1),
                            "ply": latest["ply"] if latest else None,
                            "san": latest["san"] if latest else None,
                        },
                    ),
                )
                for fen, entry in cached.items():
                    store.save_deep_eval(
                        fen, entry["engine_name"], entry["depth"], entry["multipv"], entry["lines"]
                    )
                store.update_move_reviews(
                    review["id"], updated, summary, w_acc, b_acc, w_acpl, b_acpl, deep_reviewed=True
                )
                saved = store.get_latest_review(game_id)
                _auto_extract_drills(game, saved)
                emit("done", {"review": saved})
            except Exception as exc:
                emit("error", {"message": str(exc)})
            finally:
                loop.call_soon_threadsafe(queue.put_nowait, None)

        threading.Thread(target=worker, daemon=True).start()

        async def event_stream() -> AsyncIterator[str]:
            while True:
                item = await queue.get()
                if item is None:
                    break
                event, payload = item
                yield _sse(event, payload)

        return StreamingResponse(
            event_stream(),
            media_type="text/event-stream",
            headers={"Cache-Control": "no-cache", "X-Accel-Buffering": "no"},
        )

    @app.get("/api/deep-dive/stream")
    async def deep_dive_stream(
        request: Request,
        fen: str = Query(...),
        depth: int | None = Query(default=26, ge=0, le=50),
        multipv: int = Query(default=3, ge=1, le=5),
        force: bool = Query(default=False),
    ) -> StreamingResponse:
        try:
            chess.Board(fen)
        except ValueError as exc:
            raise HTTPException(status_code=400, detail=f"Invalid FEN: {exc}") from exc

        target_depth = None if (depth is None or depth == 0) else depth

        if target_depth is not None and not force:
            cached = store.get_deep_eval(fen, min_depth=target_depth, multipv=multipv)
            if cached:
                async def cached_stream() -> AsyncIterator[str]:
                    payload = {
                        "fen": fen,
                        "engine_name": cached["engine_name"],
                        "depth": cached["depth"],
                        "nodes": sum(line.get("nodes", 0) for line in cached["lines"][:1]),
                        "nps": sum(line.get("nps", 0) for line in cached["lines"][:1]),
                        "time_ms": 0,
                        "lines": cached["lines"],
                        "cached": True,
                    }
                    yield _sse("update", payload)
                    yield _sse("done", payload)

                return StreamingResponse(
                    cached_stream(),
                    media_type="text/event-stream",
                    headers={"Cache-Control": "no-cache", "X-Accel-Buffering": "no"},
                )

        loop = asyncio.get_running_loop()
        queue: asyncio.Queue[tuple[str, dict[str, Any]] | None] = asyncio.Queue()
        stop_event = threading.Event()

        def emit(event: str, payload: dict[str, Any]) -> None:
            loop.call_soon_threadsafe(queue.put_nowait, (event, payload))

        def on_update(snap: DeepDiveSnapshot) -> None:
            emit("update", {**snap.to_dict(), "cached": False})

        def worker() -> None:
            try:
                final = engine.stream_deep_dive(
                    fen=fen,
                    depth=target_depth,
                    multipv=multipv,
                    stop_event=stop_event,
                    on_update=on_update,
                )
                if final.lines and final.depth > 0:
                    store.save_deep_eval(
                        fen,
                        final.engine_name or "Stockfish",
                        final.depth,
                        multipv,
                        [l.to_dict() for l in final.lines],
                    )
                emit("done", {**final.to_dict(), "cached": False})
            except Exception as exc:
                emit("error", {"message": str(exc)})
            finally:
                loop.call_soon_threadsafe(queue.put_nowait, None)

        threading.Thread(target=worker, daemon=True).start()

        async def event_stream() -> AsyncIterator[str]:
            try:
                while True:
                    if await request.is_disconnected():
                        stop_event.set()
                        break
                    try:
                        item = await asyncio.wait_for(queue.get(), timeout=0.4)
                    except asyncio.TimeoutError:
                        continue
                    if item is None:
                        break
                    event, payload = item
                    yield _sse(event, payload)
            finally:
                stop_event.set()

        return StreamingResponse(
            event_stream(),
            media_type="text/event-stream",
            headers={"Cache-Control": "no-cache", "X-Accel-Buffering": "no"},
        )

    @app.get("/api/games/{game_id}/annotated-pgn")
    async def api_annotated_pgn(game_id: int) -> PlainTextResponse:
        game = store.get_game(game_id)
        if not game:
            raise HTTPException(status_code=404, detail="Game not found.")
        review = store.get_latest_review(game_id)
        if not review:
            raise HTTPException(status_code=400, detail="Run a game review before exporting annotated PGN.")
        pgn_text = export_annotated_pgn(game, review)
        return PlainTextResponse(
            content=pgn_text,
            media_type="application/x-chess-pgn",
            headers={"Content-Disposition": f'attachment; filename="totofish-game-{game_id}.pgn"'},
        )

    @app.get("/api/explorer")
    async def api_explorer(
        fen: str = Query(...),
        source: str = Query(default="personal"),
        player: str | None = Query(default=None),
    ) -> dict[str, Any]:
        try:
            chess.Board(fen)
        except ValueError as exc:
            raise HTTPException(status_code=400, detail=f"Invalid FEN: {exc}") from exc
        if source == "personal":
            return query_personal_explorer(store, fen, player=player or None)
        return await asyncio.to_thread(lookup_opening_explorer, fen, source)

    @app.get("/api/tablebase")
    async def api_tablebase(fen: str = Query(...)) -> dict[str, Any]:
        try:
            chess.Board(fen)
        except ValueError as exc:
            raise HTTPException(status_code=400, detail=f"Invalid FEN: {exc}") from exc
        res = await asyncio.to_thread(lookup_tablebase, fen)
        if res is None:
            return {"available": False, "eligible": False, "category": None, "dtm": None, "dtz": None, "moves": []}
        return {**res, "eligible": True}

    # opening repertoire builder & SRS trainer
    @app.get("/api/repertoires")
    async def api_list_repertoires() -> dict[str, Any]:
        return {"repertoires": store.list_repertoires()}

    @app.post("/api/repertoires")
    async def api_create_repertoire(body: RepertoireCreateRequest) -> dict[str, Any]:
        root_fen = (body.root_fen or chess.STARTING_FEN).strip()
        try:
            chess.Board(root_fen)
        except ValueError as exc:
            raise HTTPException(status_code=400, detail=f"Invalid root FEN: {exc}") from exc
        rep = store.create_repertoire(body.name, body.color, root_fen)
        return {"repertoire": rep}

    @app.get("/api/repertoires/{rep_id}")
    async def api_get_repertoire(rep_id: int) -> dict[str, Any]:
        rep = store.get_repertoire(rep_id)
        if not rep:
            raise HTTPException(status_code=404, detail="Repertoire not found.")
        return {"repertoire": rep, "nodes": store.list_repertoire_nodes(rep_id)}

    @app.delete("/api/repertoires/{rep_id}")
    async def api_delete_repertoire(rep_id: int) -> dict[str, Any]:
        if not store.delete_repertoire(rep_id):
            raise HTTPException(status_code=404, detail="Repertoire not found.")
        return {"deleted": True}

    @app.post("/api/repertoires/{rep_id}/moves")
    async def api_add_repertoire_move(rep_id: int, body: RepertoireMoveRequest) -> dict[str, Any]:
        if not store.get_repertoire(rep_id):
            raise HTTPException(status_code=404, detail="Repertoire not found.")
        try:
            node, created = add_repertoire_move(store, rep_id, body.fen, body.move_uci, body.comment)
        except ValueError as exc:
            raise HTTPException(status_code=400, detail=str(exc)) from exc
        return {"node": node, "created": created, "repertoire": store.get_repertoire(rep_id)}

    @app.delete("/api/repertoires/{rep_id}/moves/{node_id}")
    async def api_delete_repertoire_move(rep_id: int, node_id: int) -> dict[str, Any]:
        if not store.delete_repertoire_node(rep_id, node_id):
            raise HTTPException(status_code=404, detail="Repertoire move not found.")
        return {"deleted": True, "repertoire": store.get_repertoire(rep_id)}

    @app.post("/api/repertoires/{rep_id}/import-pgn")
    async def api_import_repertoire_pgn(rep_id: int, body: RepertoireImportPgnRequest) -> dict[str, Any]:
        if not store.get_repertoire(rep_id):
            raise HTTPException(status_code=404, detail="Repertoire not found.")
        if not body.pgn.strip():
            raise HTTPException(status_code=400, detail="PGN text is empty.")
        stats = import_repertoire_pgn(store, rep_id, body.pgn)
        return {**stats, "repertoire": store.get_repertoire(rep_id)}

    @app.get("/api/repertoires/{rep_id}/export-pgn")
    async def api_export_repertoire_pgn(rep_id: int) -> PlainTextResponse:
        if not store.get_repertoire(rep_id):
            raise HTTPException(status_code=404, detail="Repertoire not found.")
        text = export_repertoire_pgn(store, rep_id)
        return PlainTextResponse(
            content=text,
            media_type="application/x-chess-pgn",
            headers={"Content-Disposition": f'attachment; filename="totofish-repertoire-{rep_id}.pgn"'},
        )

    @app.get("/api/repertoires/{rep_id}/due")
    async def api_repertoire_due(rep_id: int, limit: int = Query(default=100, ge=1, le=500)) -> dict[str, Any]:
        rep = store.get_repertoire(rep_id)
        if not rep:
            raise HTTPException(status_code=404, detail="Repertoire not found.")
        return {"repertoire": rep, "nodes": store.list_due_repertoire_nodes(rep_id, limit=limit)}

    @app.post("/api/repertoires/{rep_id}/nodes/{node_id}/review")
    async def api_review_repertoire_node(
        rep_id: int,
        node_id: int,
        body: RepertoireReviewRequest,
    ) -> dict[str, Any]:
        node = store.get_repertoire_node(rep_id, node_id)
        if not node:
            raise HTTPException(status_code=404, detail="Repertoire move not found.")
        srs = compute_repertoire_srs(
            reps=node["reps"],
            interval_days=node["interval_days"],
            ease_factor=node["ease_factor"],
            lapses=node["lapses"],
            rating=body.rating,
        )
        updated = store.update_repertoire_node_srs(node_id, srs)
        return {"node": updated, "repertoire": store.get_repertoire(rep_id)}

    # pillar 3: diagnostics & background batch review
    @app.get("/api/diagnostics")
    async def api_diagnostics(
        player: str | None = Query(default=None),
        time_class: str | None = Query(default=None),
        color: str | None = Query(default=None),
    ) -> dict[str, Any]:
        total_games, bundles = store.get_reviewed_games_and_moves(
            player=player or None,
            time_class=time_class or None,
            color=color if color in ("white", "black") else None,
        )
        data = compute_diagnostics(
            total_games=total_games,
            bundles=bundles,
            player=player or None,
            color_filter=color if color in ("white", "black") else None,
        )
        data["players"] = store.list_players(limit=25)
        data["batch"] = batch.status()
        data["activity"] = store.get_activity_summary()
        return data

    @app.post("/api/batch-review/start")
    async def api_batch_start(body: BatchReviewStartRequest | None = None) -> dict[str, Any]:
        current = _load_engine_settings(store)
        if body and body.mode:
            req_mode: str | None = body.mode
        elif body and body.depth is not None:
            req_mode = None
        else:
            req_mode = current.review_mode
        depth = body.depth if (body and body.depth is not None) else current.review_depth
        return batch.start(
            depth=depth,
            mode=req_mode,
            limit=body.limit if body else 50,
            source=body.source if body else None,
            player=body.player if body else None,
            auto_drills=body.auto_drills if body else True,
        )

    @app.get("/api/batch-review/status")
    async def api_batch_status() -> dict[str, Any]:
        return batch.status()

    @app.post("/api/batch-review/cancel")
    async def api_batch_cancel() -> dict[str, Any]:
        return batch.cancel()

    # pillar 4: drills, woodpecker cycles & conversion sparring
    @app.post("/api/drills/generate")
    async def api_generate_drills(body: DrillGenerateRequest | None = None) -> dict[str, Any]:
        player = body.player if body else None
        min_gap = body.min_pv_gap_win if body else 8.0
        _, bundles = store.get_reviewed_games_and_moves(player=player or None)
        created = 0
        scanned = 0
        for bundle in bundles:
            scanned += 1
            review_with_moves = {**bundle["review"], "moves": bundle["moves"]}
            for drill in extract_drills_from_review(
                bundle["game"], review_with_moves, player=player or None, min_pv_gap_win=min_gap
            ):
                _, is_new = store.upsert_drill(drill)
                if is_new:
                    created += 1
        return {"scanned_games": scanned, "created": created, "total_drills": len(store.list_drills(limit=500))}

    @app.get("/api/drills")
    async def api_list_drills(
        player: str | None = Query(default=None),
        due_only: bool = Query(default=False),
        tag: str | None = Query(default=None),
        limit: int = Query(default=200, ge=1, le=500),
    ) -> dict[str, Any]:
        drills = store.list_drills(player=player or None, due_only=due_only, tag=tag or None, limit=limit)
        tags = sorted({t for d in drills for t in (d.get("tactical_tags") or [])})
        return {"drills": drills, "tags": tags}

    @app.post("/api/drills/{drill_id}/attempt")
    async def api_drill_attempt(drill_id: int, body: DrillAttemptRequest) -> dict[str, Any]:
        drill = store.get_drill(drill_id)
        if not drill:
            raise HTTPException(status_code=404, detail="Drill not found.")
        srs_fields = None
        if body.mode == "srs":
            srs_fields = compute_sm2(
                reps=drill["reps"],
                interval_days=drill["interval_days"],
                ease_factor=drill["ease_factor"],
                lapses=drill["lapses"],
                solved=body.solved,
                elapsed_ms=body.elapsed_ms,
            )
        updated = store.record_drill_attempt(
            drill_id,
            solved=body.solved,
            elapsed_ms=body.elapsed_ms,
            mode=body.mode,
            cycle_id=body.cycle_id,
            srs_fields=srs_fields,
        )
        cycle = None
        if body.cycle_id is not None:
            cycle = store.record_woodpecker_step(body.cycle_id, solved=body.solved, elapsed_ms=body.elapsed_ms)
        return {"drill": updated, "cycle": cycle}

    @app.get("/api/woodpecker")
    async def api_list_woodpecker() -> dict[str, Any]:
        cycles = store.list_woodpecker_cycles()
        return {"cycles": cycles, "groups": summarize_woodpecker_groups(cycles)}

    @app.post("/api/woodpecker")
    async def api_create_woodpecker(body: WoodpeckerCreateRequest) -> dict[str, Any]:
        if body.drill_ids:
            ids = body.drill_ids
        else:
            drills = store.list_drills(
                player=body.player or None,
                tag=body.tag or None,
                color=body.color if body.color in ("white", "black") else None,
                min_pv_gap=body.min_pv_gap_win,
                limit=body.size,
            )
            ids = [d["id"] for d in drills]
        if not ids:
            raise HTTPException(status_code=400, detail="No matching drills available for that Woodpecker filter.")
        cycle = store.create_woodpecker_cycle(
            body.name,
            ids,
            theme_tag=body.tag or None,
            color_filter=body.color if body.color in ("white", "black") else None,
            min_pv_gap=body.min_pv_gap_win,
        )
        return {"cycle": cycle}

    @app.get("/api/woodpecker/{cycle_id}")
    async def api_get_woodpecker(cycle_id: int) -> dict[str, Any]:
        cycle = store.get_woodpecker_cycle(cycle_id)
        if not cycle:
            raise HTTPException(status_code=404, detail="Woodpecker cycle not found.")
        drills = [d for did in cycle["drill_ids"] if (d := store.get_drill(did)) is not None]
        return {"cycle": cycle, "drills": drills}

    @app.post("/api/woodpecker/{cycle_id}/next-cycle")
    async def api_next_woodpecker(cycle_id: int) -> dict[str, Any]:
        nxt = store.start_next_woodpecker_cycle(cycle_id)
        if not nxt:
            raise HTTPException(status_code=404, detail="Woodpecker cycle not found.")
        return {"cycle": nxt}

    @app.delete("/api/woodpecker/{cycle_id}")
    async def api_delete_woodpecker(cycle_id: int) -> dict[str, Any]:
        if not store.delete_woodpecker_cycle(cycle_id):
            raise HTTPException(status_code=404, detail="Woodpecker cycle not found.")
        return {"deleted": True}

    @app.post("/api/sparring/move")
    async def api_sparring_move(body: SparringMoveRequest) -> dict[str, Any]:
        try:
            chess.Board(body.fen)
        except ValueError as exc:
            raise HTTPException(status_code=400, detail=f"Invalid FEN: {exc}") from exc
        current = _load_engine_settings(store)
        custom_cmd = current.sparring_engine_cmd if body.use_custom_engine else None
        if body.use_custom_engine and not custom_cmd:
            raise HTTPException(status_code=400, detail="No custom UCI engine command configured in Settings.")
        elo = body.elo if body.elo is not None else current.sparring_elo
        try:
            return await asyncio.to_thread(
                engine.play_sparring_move,
                body.fen,
                elo,
                body.full_strength,
                body.movetime_ms,
                custom_cmd,
            )
        except Exception as exc:
            raise HTTPException(status_code=500, detail=f"Sparring engine failed: {exc}") from exc

    if dist_dir.exists() and (dist_dir / "index.html").is_file():
        assets_dir = dist_dir / "assets"
        if assets_dir.exists():
            app.mount("/assets", StaticFiles(directory=str(assets_dir)), name="assets")

        @app.get("/{full_path:path}", include_in_schema=False)
        async def spa_fallback(full_path: str) -> Any:
            if full_path.startswith("api/"):
                return JSONResponse({"detail": "Not found"}, status_code=404)
            candidate = (dist_dir / full_path).resolve()
            if dist_dir.resolve() in candidate.parents and candidate.is_file():
                return FileResponse(str(candidate))
            return FileResponse(str(dist_dir / "index.html"))

    return app
