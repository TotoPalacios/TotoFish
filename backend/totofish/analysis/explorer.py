from __future__ import annotations

from collections import OrderedDict
from typing import Any

import httpx

from totofish.db.store import Store, normalize_fen_key

USER_AGENT = "TotoFish/0.3 (https://github.com/TotoPalacios/TotoFish)"
MAX_CACHE_ENTRIES = 512

_cache: OrderedDict[str, dict[str, Any]] = OrderedDict()


def _cache_get(key: str) -> dict[str, Any] | None:
    hit = _cache.get(key)
    if hit is not None:
        _cache.move_to_end(key)
    return hit


def _cache_set(key: str, value: dict[str, Any]) -> None:
    _cache[key] = value
    _cache.move_to_end(key)
    while len(_cache) > MAX_CACHE_ENTRIES:
        _cache.popitem(last=False)


def count_pieces(fen: str) -> int:
    board_part = fen.split(" ", 1)[0]
    return sum(1 for ch in board_part if ch.isalpha())


def lookup_tablebase(
    fen: str,
    timeout: float = 5.0,
    transport: httpx.BaseTransport | None = None,
) -> dict[str, Any] | None:
    """Query public 7-piece tablebase endpoint, degrading gracefully when offline."""
    if count_pieces(fen) > 7:
        return None
    cache_key = f"tb:{normalize_fen_key(fen)}"
    if transport is None:
        cached = _cache_get(cache_key)
        if cached is not None:
            return cached

    url = "https://tablebase.lichess.ovh/standard"
    try:
        with httpx.Client(headers={"User-Agent": USER_AGENT}, timeout=timeout, transport=transport) as client:
            resp = client.get(url, params={"fen": fen.replace(" ", "_")})
            if resp.status_code != 200:
                return {"available": False, "category": None, "dtm": None, "dtz": None, "moves": [], "error": f"HTTP {resp.status_code}"}
            raw = resp.json()
    except Exception as exc:
        return {"available": False, "category": None, "dtm": None, "dtz": None, "moves": [], "error": str(exc)}

    moves = [
        {
            "uci": m.get("uci"),
            "san": m.get("san"),
            "category": m.get("category"),
            "dtz": m.get("dtz"),
            "dtm": m.get("dtm"),
        }
        for m in (raw.get("moves") or [])[:10]
        if m.get("uci") and m.get("san")
    ]
    result = {
        "available": True,
        "category": raw.get("category"),
        "dtm": raw.get("dtm"),
        "dtz": raw.get("dtz"),
        "moves": moves,
        "error": None,
    }
    if transport is None:
        _cache_set(cache_key, result)
    return result


def lookup_opening_explorer(
    fen: str,
    source: str = "masters",
    timeout: float = 6.0,
    transport: httpx.BaseTransport | None = None,
) -> dict[str, Any]:
    """Query reference masters or club games for a position, degrading gracefully offline."""
    norm_source = "lichess" if source == "lichess" else "masters"
    cache_key = f"exp:{norm_source}:{normalize_fen_key(fen)}"
    if transport is None:
        cached = _cache_get(cache_key)
        if cached is not None:
            return cached

    url = f"https://explorer.lichess.ovh/{norm_source}"
    try:
        with httpx.Client(headers={"User-Agent": USER_AGENT}, timeout=timeout, transport=transport) as client:
            resp = client.get(url, params={"fen": fen, "moves": "10"})
            if resp.status_code != 200:
                return {
                    "available": False,
                    "source": norm_source,
                    "white": 0,
                    "draws": 0,
                    "black": 0,
                    "opening": None,
                    "moves": [],
                    "recent_games": [],
                    "error": f"Explorer returned HTTP {resp.status_code}",
                }
            raw = resp.json()
    except Exception as exc:
        return {
            "available": False,
            "source": norm_source,
            "white": 0,
            "draws": 0,
            "black": 0,
            "opening": None,
            "moves": [],
            "recent_games": [],
            "error": str(exc),
        }

    moves = []
    for m in raw.get("moves") or []:
        w = int(m.get("white") or 0)
        d = int(m.get("draws") or 0)
        b = int(m.get("black") or 0)
        moves.append({
            "uci": m.get("uci"),
            "san": m.get("san"),
            "white": w,
            "draws": d,
            "black": b,
            "total": w + d + b,
            "average_rating": m.get("averageRating"),
        })

    opening = raw.get("opening") or None
    result = {
        "available": True,
        "source": norm_source,
        "white": int(raw.get("white") or 0),
        "draws": int(raw.get("draws") or 0),
        "black": int(raw.get("black") or 0),
        "opening": {"eco": opening.get("eco"), "name": opening.get("name")} if opening else None,
        "moves": moves,
        "recent_games": [],
        "error": None,
    }
    if transport is None:
        _cache_set(cache_key, result)
    return result


def query_personal_explorer(store: Store, fen: str, player: str | None = None) -> dict[str, Any]:
    fen_key = normalize_fen_key(fen)
    raw = store.search_personal_position(fen_key, player=player)
    return {
        "available": True,
        "source": "personal",
        "white": raw["white"],
        "draws": raw["draws"],
        "black": raw["black"],
        "opening": None,
        "moves": raw["moves"],
        "recent_games": raw["recent_games"],
        "error": None,
    }
