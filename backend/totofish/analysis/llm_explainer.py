from __future__ import annotations

import os
from typing import Any

import chess
import httpx

from totofish.config import EngineSettings


def _clean_text(text: str) -> str:
    return text.replace("\u2014", "-").replace("\u2013", "-").strip()


def _format_score(cp: int | None, mate: int | None) -> str:
    if mate is not None:
        return f"M{mate}" if mate > 0 else f"-M{abs(mate)}"
    if cp is None:
        return "0.00"
    return f"{cp / 100:+.2f}"


def _pv_san(fen: str, pv_uci: list[str], limit: int = 5) -> str:
    try:
        board = chess.Board(fen)
    except ValueError:
        return " ".join(pv_uci[:limit])
    out: list[str] = []
    for uci in pv_uci[:limit]:
        try:
            move = chess.Move.from_uci(uci)
        except ValueError:
            break
        if move not in board.legal_moves:
            break
        out.append(board.san(move))
        board.push(move)
    return " ".join(out)


def _resolve_api_key(settings: EngineSettings) -> str | None:
    return (
        settings.llm_api_key
        or os.environ.get("TOTOFISH_LLM_API_KEY")
        or os.environ.get("OPENAI_API_KEY")
    )


def _build_prompt(move: dict[str, Any], opening_name: str | None) -> str:
    best_line = _pv_san(move["fen_before"], move.get("best_pv") or [])
    played_line = _pv_san(move["fen_before"], move.get("played_pv") or [])
    tags = ", ".join(move.get("tactical_tags") or []) or "none"
    opening = f"Opening: {opening_name}\n" if opening_name else ""
    return (
        "Rewrite this chess move review into 1-2 short, plain, clinical sentences for a club player. "
        "Use only the verified Stockfish facts below. Do not invent moves, tactics, or lines. "
        "Avoid hype, emojis, and em/en dashes.\n\n"
        f"{opening}"
        f"Move played: {move.get('move_number')}{'.' if move.get('color') == 'white' else '...'} {move.get('san')}\n"
        f"Grade: {move.get('classification')}\n"
        f"Eval (White POV): {_format_score(move.get('eval_before_cp'), move.get('mate_before'))} -> "
        f"{_format_score(move.get('eval_after_cp'), move.get('mate_after'))}\n"
        f"Win% drop: {float(move.get('win_loss') or 0.0):.1f}\n"
        f"Best move: {move.get('best_san') or 'n/a'}\n"
        f"Engine best line: {best_line or 'n/a'}\n"
        f"Played line: {played_line or 'n/a'}\n"
        f"Detected tags: {tags}\n"
        f"Deterministic summary: {move.get('headline')} - {move.get('explanation')}\n\n"
        "Output only the concise explanation sentence(s)."
    )


def _call_llm(
    settings: EngineSettings,
    prompt: str,
    timeout: float = 20.0,
    transport: httpx.BaseTransport | None = None,
) -> str:
    base = settings.llm_base_url.rstrip("/")
    headers = {"Content-Type": "application/json"}

    if settings.llm_provider == "ollama":
        url = f"{base}/api/chat"
        payload = {
            "model": settings.llm_model,
            "stream": False,
            "messages": [
                {"role": "system", "content": "You are a concise chess analyst grounded strictly in Stockfish data."},
                {"role": "user", "content": prompt},
            ],
            "options": {"temperature": 0.2},
        }
    else:
        url = f"{base}/chat/completions" if base.endswith("/v1") else f"{base}/v1/chat/completions"
        api_key = _resolve_api_key(settings)
        if api_key:
            headers["Authorization"] = f"Bearer {api_key}"
        payload = {
            "model": settings.llm_model,
            "temperature": 0.2,
            "max_tokens": 140,
            "messages": [
                {"role": "system", "content": "You are a concise chess analyst grounded strictly in Stockfish data."},
                {"role": "user", "content": prompt},
            ],
        }

    with httpx.Client(timeout=timeout, transport=transport) as client:
        resp = client.post(url, json=payload, headers=headers)
        resp.raise_for_status()
        data = resp.json()

    if settings.llm_provider == "ollama":
        content = ((data.get("message") or {}).get("content") or "").strip()
    else:
        choices = data.get("choices") or []
        content = (((choices[0].get("message") if choices else None) or {}).get("content") or "").strip()
    cleaned = _clean_text(content)
    if not cleaned:
        raise ValueError("LLM returned an empty response.")
    return cleaned


class LlmMoveNarrator:
    """Optional Ollama or OpenAI-compatible narrator layered over RuleBasedExplainer facts."""

    def __init__(
        self,
        settings: EngineSettings,
        timeout: float = 20.0,
        transport: httpx.BaseTransport | None = None,
    ) -> None:
        self._settings = settings
        self._timeout = timeout
        self._transport = transport

    def narrate_move_record(
        self,
        move_record: dict[str, Any],
        opening_name: str | None = None,
        strict: bool = False,
    ) -> tuple[str, str]:
        fallback_headline = str(move_record.get("headline") or "Move review")
        fallback_detail = str(move_record.get("explanation") or "")
        if not self._settings.llm_enabled and not strict:
            return fallback_headline, fallback_detail
        prompt = _build_prompt(move_record, opening_name)
        try:
            narrated = _call_llm(
                self._settings,
                prompt,
                timeout=self._timeout,
                transport=self._transport,
            )
            return fallback_headline, narrated
        except Exception:
            if strict:
                raise
            return fallback_headline, fallback_detail


def check_llm_connection(
    settings: EngineSettings,
    timeout: float = 12.0,
    transport: httpx.BaseTransport | None = None,
) -> dict[str, Any]:
    reply = _call_llm(
        settings,
        "Reply with the single word OK.",
        timeout=timeout,
        transport=transport,
    )
    return {
        "ok": True,
        "provider": settings.llm_provider,
        "model": settings.llm_model,
        "reply": reply[:80],
    }
