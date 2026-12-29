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
from fastapi.responses import FileResponse, JSONResponse, StreamingResponse
from fastapi.staticfiles import StaticFiles
from pydantic import BaseModel, Field

from totofish import __version__
from totofish.analysis.explainer import RuleBasedExplainer
from totofish.analysis.openings import OpeningBook
from totofish.analysis.reviewer import deep_review_key_moments, review_game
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
    hash_mb: int | None = Field(default=None, ge=16, le=65536)
    review_depth: int | None = Field(default=None, ge=6, le=36)
    deep_depth: int | None = Field(default=None, ge=10, le=50)
    deep_multipv: int | None = Field(default=None, ge=1, le=5)
    syzygy_path: str | None = None
    default_chesscom_user: str | None = None
    default_lichess_user: str | None = None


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


class DeepReviewRequest(BaseModel):
    depth: int | None = Field(default=None, ge=12, le=42)
    multipv: int | None = Field(default=None, ge=1, le=5)
    max_positions: int = Field(default=10, ge=1, le=25)


def _sse(event: str, payload: dict[str, Any]) -> str:
    return f"event: {event}\ndata: {json.dumps(payload)}\n\n"


def _load_engine_settings(store: Store) -> EngineSettings:
    raw = store.get_settings()
    return EngineSettings.from_dict(raw)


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
) -> FastAPI:
    app_paths = paths or AppPaths.default()
    app_paths.ensure_dirs()
    store = Store(app_paths.db_path)
    settings = _load_engine_settings(store)
    engine = StockfishService(settings, app_paths.bin_dir)
    explainer = RuleBasedExplainer()
    openings = OpeningBook.default()
    dist_dir = frontend_dist if frontend_dist is not None else DEFAULT_FRONTEND_DIST

    @asynccontextmanager
    async def lifespan(_: FastAPI) -> AsyncIterator[None]:
        try:
            yield
        finally:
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
        raw = store.get_settings()
        current = EngineSettings.from_dict(raw)
        data = current.to_dict()
        data["default_chesscom_user"] = raw.get("default_chesscom_user", "palaci0s")
        data["default_lichess_user"] = raw.get("default_lichess_user", "")
        return data

    @app.put("/api/settings")
    async def put_settings(body: SettingsUpdate) -> dict[str, Any]:
        raw = store.get_settings()
        updates = body.model_dump(exclude_unset=True)
        merged = {**raw, **updates}
        # allow clearing optional paths via empty string
        for key in ("stockfish_path", "syzygy_path"):
            if key in updates and not updates[key]:
                merged[key] = None
        new_engine_settings = EngineSettings.from_dict(merged)
        persist = new_engine_settings.to_dict()
        persist["default_chesscom_user"] = merged.get("default_chesscom_user", "palaci0s")
        persist["default_lichess_user"] = merged.get("default_lichess_user", "")
        store.update_settings(persist)
        await asyncio.to_thread(engine.reconfigure, new_engine_settings)
        return persist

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
        body: ReviewRequest | None = None,
        stream: bool = Query(default=True),
    ) -> Any:
        game = store.get_game(game_id)
        if not game:
            raise HTTPException(status_code=404, detail="Game not found.")
        current = _load_engine_settings(store)
        depth = body.depth if body and body.depth else current.review_depth

        if not stream:
            try:
                review_meta, move_reviews = await asyncio.to_thread(
                    review_game, game, engine, openings, explainer, depth
                )
            except Exception as exc:
                raise HTTPException(status_code=500, detail=str(exc)) from exc
            store.save_review(game_id, review_meta, move_reviews)
            return {"review": store.get_latest_review(game_id)}

        loop = asyncio.get_running_loop()
        queue: asyncio.Queue[tuple[str, dict[str, Any]] | None] = asyncio.Queue()

        def emit(event: str, payload: dict[str, Any]) -> None:
            loop.call_soon_threadsafe(queue.put_nowait, (event, payload))

        def worker() -> None:
            try:
                review_meta, move_reviews = review_game(
                    game,
                    engine,
                    openings,
                    explainer,
                    depth=depth,
                    on_progress=lambda done, total, _: emit(
                        "progress",
                        {"done": done, "total": total, "percent": round(done / max(1, total) * 100, 1)},
                    ),
                )
                store.save_review(game_id, review_meta, move_reviews)
                emit("done", {"review": store.get_latest_review(game_id)})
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
                emit("done", {"review": store.get_latest_review(game_id)})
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
