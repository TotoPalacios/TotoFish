import json

import chess
import httpx
import pytest

from totofish.analysis.llm_explainer import LlmMoveNarrator, check_llm_connection
from totofish.config import EngineSettings


def _sample_move() -> dict:
    board = chess.Board()
    board.push_san("e4")
    return {
        "move_number": 1,
        "color": "white",
        "san": "e4",
        "fen_before": chess.STARTING_FEN,
        "classification": "best",
        "eval_before_cp": 25,
        "mate_before": None,
        "eval_after_cp": 25,
        "mate_after": None,
        "win_loss": 0.0,
        "best_san": "e4",
        "best_pv": ["e2e4", "c7c5"],
        "played_pv": ["e2e4", "c7c5"],
        "tactical_tags": [],
        "headline": "Best move",
        "explanation": "e4 matches the engine's top choice (+0.25).",
    }


def test_ollama_narrator_rewrites_and_sanitizes_dashes() -> None:
    captured: dict = {}

    def handler(request: httpx.Request) -> httpx.Response:
        captured["url"] = str(request.url)
        captured["body"] = json.loads(request.content)
        return httpx.Response(
            200,
            json={"message": {"content": "e4 grabs central space \u2014 Stockfish's top choice."}},
        )

    settings = EngineSettings(
        llm_enabled=True,
        llm_provider="ollama",
        llm_base_url="http://127.0.0.1:11434",
        llm_model="llama3.2:3b",
    )
    narrator = LlmMoveNarrator(settings, transport=httpx.MockTransport(handler))
    headline, detail = narrator.narrate_move_record(_sample_move(), opening_name="King's Pawn Game")

    assert captured["url"] == "http://127.0.0.1:11434/api/chat"
    assert headline == "Best move"
    assert detail == "e4 grabs central space - Stockfish's top choice."
    assert "\u2014" not in detail


def test_openai_narrator_uses_bearer_token() -> None:
    seen_auth: list[str] = []

    def handler(request: httpx.Request) -> httpx.Response:
        seen_auth.append(request.headers.get("authorization", ""))
        return httpx.Response(
            200,
            json={"choices": [{"message": {"content": "OK"}}]},
        )

    settings = EngineSettings(
        llm_enabled=True,
        llm_provider="openai",
        llm_base_url="https://api.example.com/v1",
        llm_model="gpt-4o-mini",
        llm_api_key="test-key-123",
    )
    res = check_llm_connection(settings, transport=httpx.MockTransport(handler))
    assert res["ok"] is True
    assert res["reply"] == "OK"
    assert seen_auth == ["Bearer test-key-123"]


def test_narrator_falls_back_on_timeout_and_respects_strict() -> None:
    def handler(_: httpx.Request) -> httpx.Response:
        raise httpx.ConnectTimeout("timed out")

    settings = EngineSettings(llm_enabled=True, llm_provider="ollama")
    narrator = LlmMoveNarrator(settings, transport=httpx.MockTransport(handler))
    move = _sample_move()

    headline, detail = narrator.narrate_move_record(move)
    assert headline == move["headline"]
    assert detail == move["explanation"]

    with pytest.raises(httpx.ConnectTimeout):
        narrator.narrate_move_record(move, strict=True)
