from pathlib import Path

from fastapi.testclient import TestClient

from totofish.api.app import create_app
from totofish.config import AppPaths

SHORT_FOOLS_MATE_PGN = """[Event "Test"]
[Site "Local"]
[Date "2026.12.29"]
[White "WhitePlayer"]
[Black "BlackPlayer"]
[Result "0-1"]
[TimeControl "300"]

1. f3 {[%clk 0:05:00]} 1... e5 {[%clk 0:04:58]} 2. g4 {[%clk 0:04:55]} 2... Qh4# {[%clk 0:04:54]} 0-1
"""


def test_api_end_to_end_review_and_deep_dive(tmp_path: Path) -> None:
    paths = AppPaths(
        data_dir=tmp_path,
        db_path=tmp_path / "test.db",
        bin_dir=Path.home() / ".local" / "share" / "totofish" / "bin",
    )
    app = create_app(paths=paths, frontend_dist=tmp_path / "no-dist")

    with TestClient(app) as client:
        health = client.get("/api/health")
        assert health.status_code == 200
        hdata = health.json()
        assert hdata["ok"] is True
        assert hdata["engine"]["available"] is True
        assert "Stockfish" in hdata["engine"]["name"]

        imp = client.post("/api/import/pgn", json={"pgn": SHORT_FOOLS_MATE_PGN})
        assert imp.status_code == 200
        assert imp.json()["imported"] == 1
        game_id = imp.json()["games"][0]["id"]

        # duplicate import skips cleanly
        imp2 = client.post("/api/import/pgn", json={"pgn": SHORT_FOOLS_MATE_PGN})
        assert imp2.json()["imported"] == 0
        assert imp2.json()["skipped"] == 1

        # fast full review at depth 10 with real Stockfish 19
        rev = client.post(f"/api/games/{game_id}/review?stream=false", json={"depth": 10})
        assert rev.status_code == 200
        review = rev.json()["review"]
        assert review is not None
        assert len(review["moves"]) == 4
        # white's g4 (ply 3) allows forced mate in 1
        g4_move = review["moves"][2]
        assert g4_move["san"] == "g4"
        assert g4_move["classification"] == "blunder"
        assert "mate" in g4_move["headline"].lower()

        # deep review key moments over SSE
        with client.stream(
            "POST",
            f"/api/games/{game_id}/deep-review",
            json={"depth": 12, "multipv": 2, "max_positions": 2},
        ) as resp:
            assert resp.status_code == 200
            body = "".join(resp.iter_text())
        assert "event: done" in body

        detail = client.get(f"/api/games/{game_id}").json()
        assert detail["review"]["deep_reviewed"] is True

        # live deep dive stream and subsequent cache hit
        start_fen = "rnbqkbnr/pppppppp/8/8/8/8/PPPPPPPP/RNBQKBNR w KQkq - 0 1"
        with client.stream(
            "GET",
            "/api/deep-dive/stream",
            params={"fen": start_fen, "depth": 10, "multipv": 2},
        ) as dd_resp:
            assert dd_resp.status_code == 200
            dd_body = "".join(dd_resp.iter_text())
        assert "event: done" in dd_body

        with client.stream(
            "GET",
            "/api/deep-dive/stream",
            params={"fen": start_fen, "depth": 10, "multipv": 2},
        ) as cached_resp:
            cached_body = "".join(cached_resp.iter_text())
        assert '"cached": true' in cached_body
