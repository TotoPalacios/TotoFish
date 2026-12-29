from __future__ import annotations

import json
from datetime import datetime, timezone
from typing import Any

import httpx

from totofish.importers.pgn import parse_pgn_game

USER_AGENT = "TotoFish/0.1 (https://github.com/TotoPalacios/TotoFish)"


async def fetch_lichess_games(
    username: str,
    limit: int = 20,
    timeout: float = 30.0,
) -> list[dict[str, Any]]:
    handle = username.strip()
    if not handle:
        raise ValueError("Lichess username is required.")

    headers = {
        "User-Agent": USER_AGENT,
        "Accept": "application/x-ndjson",
    }
    params = {
        "max": str(max(1, min(200, limit))),
        "clocks": "true",
        "opening": "true",
        "pgnInJson": "true",
    }
    collected: list[dict[str, Any]] = []

    async with httpx.AsyncClient(headers=headers, timeout=timeout, follow_redirects=True) as client:
        resp = await client.get(f"https://lichess.org/api/games/user/{handle}", params=params)
        if resp.status_code == 404:
            raise ValueError(f"Lichess user '{username}' was not found.")
        if resp.status_code == 429:
            raise RuntimeError("Lichess rate limit reached. Try again in a moment.")
        resp.raise_for_status()

        for line in resp.text.splitlines():
            if not line.strip():
                continue
            item = json.loads(line)
            if item.get("variant") != "standard":
                continue
            pgn_text = item.get("pgn") or ""
            if not pgn_text.strip():
                continue
            game_id = item.get("id")
            created_ms = item.get("createdAt")
            played_at = None
            if isinstance(created_ms, (int, float)):
                played_at = (
                    datetime.fromtimestamp(created_ms / 1000.0, tz=timezone.utc)
                    .isoformat(timespec="seconds")
                    .replace("+00:00", "Z")
                )
            opening = item.get("opening") or {}
            parsed = parse_pgn_game(
                pgn_text,
                source="lichess",
                overrides={
                    "external_id": game_id,
                    "url": f"https://lichess.org/{game_id}" if game_id else None,
                    "played_at": played_at,
                    "time_class": item.get("speed"),
                    "rated": bool(item.get("rated", True)),
                    "eco": opening.get("eco"),
                    "opening_name": opening.get("name"),
                },
            )
            if parsed:
                collected.append(parsed)
    return collected
