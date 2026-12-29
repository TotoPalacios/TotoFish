from __future__ import annotations

from typing import Any

import httpx

from totofish.importers.pgn import parse_pgn_game

USER_AGENT = "TotoFish/0.1 (https://github.com/TotoPalacios/TotoFish)"


async def fetch_chesscom_games(
    username: str,
    limit: int = 20,
    months: int | None = None,
    timeout: float = 20.0,
) -> list[dict[str, Any]]:
    handle = username.strip().lower()
    if not handle:
        raise ValueError("Chess.com username is required.")

    headers = {"User-Agent": USER_AGENT, "Accept": "application/json"}
    collected: list[dict[str, Any]] = []

    async with httpx.AsyncClient(headers=headers, timeout=timeout, follow_redirects=True) as client:
        archives_resp = await client.get(f"https://api.chess.com/pub/player/{handle}/games/archives")
        if archives_resp.status_code == 404:
            raise ValueError(f"Chess.com user '{username}' was not found.")
        if archives_resp.status_code == 429:
            raise RuntimeError("Chess.com rate limit reached. Try again in a few seconds.")
        archives_resp.raise_for_status()

        archives: list[str] = archives_resp.json().get("archives") or []
        if months is not None and months > 0:
            archives = archives[-months:]

        for archive_url in reversed(archives):
            if len(collected) >= limit:
                break
            resp = await client.get(archive_url)
            if resp.status_code == 429:
                raise RuntimeError("Chess.com rate limit reached. Try again in a few seconds.")
            if resp.status_code != 200:
                continue
            games_raw = resp.json().get("games") or []
            for item in reversed(games_raw):
                if len(collected) >= limit:
                    break
                if item.get("rules") != "chess":
                    continue
                pgn_text = item.get("pgn") or ""
                if not pgn_text.strip():
                    continue
                url = item.get("url")
                external_id = url.rstrip("/").split("/")[-1] if isinstance(url, str) and url else None
                parsed = parse_pgn_game(
                    pgn_text,
                    source="chesscom",
                    overrides={
                        "external_id": external_id,
                        "url": url,
                        "time_class": item.get("time_class"),
                        "time_control": item.get("time_control"),
                        "rated": bool(item.get("rated", True)),
                    },
                )
                if parsed:
                    collected.append(parsed)
    return collected
