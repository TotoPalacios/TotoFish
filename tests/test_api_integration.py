import time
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

SECOND_GAME_PGN = """[Event "Test 2"]
[Site "Local"]
[Date "2026.12.29"]
[White "WhitePlayer"]
[Black "BlackPlayer"]
[Result "0-1"]
[TimeControl "300"]

1. e4 {[%clk 0:05:00]} 1... e5 {[%clk 0:04:59]} 2. Qh5 {[%clk 0:04:57]} 2... Nc6 {[%clk 0:04:56]} 3. Bc4 {[%clk 0:04:55]} 3... g6 {[%clk 0:04:53]} 4. Qf3 {[%clk 0:04:51]} 4... Nf6 {[%clk 0:04:49]} 5. g4 {[%clk 0:00:25]} 5... Nd4 {[%clk 0:04:44]} 6. Qd1 {[%clk 0:00:20]} 6... d5 {[%clk 0:04:38]} 0-1
"""


def test_api_end_to_end_review_and_deep_dive(tmp_path: Path) -> None:
    paths = AppPaths(
        data_dir=tmp_path,
        db_path=tmp_path / "test.db",
        bin_dir=AppPaths.default().bin_dir,
    )
    app = create_app(paths=paths, frontend_dist=tmp_path / "no-dist", prewarm=False)

    with TestClient(app) as client:
        health = client.get("/api/health")
        assert health.status_code == 200
        hdata = health.json()
        assert hdata["ok"] is True
        assert hdata["engine"]["available"] is True
        assert "Stockfish" in hdata["engine"]["name"]

        # settings masks llm_api_key
        saved_settings = client.put(
            "/api/settings",
            json={"llm_provider": "openai", "llm_api_key": "secret-token"},
        ).json()
        assert saved_settings["llm_api_key_set"] is True
        assert "llm_api_key" not in saved_settings

        imp = client.post("/api/import/pgn", json={"pgn": SHORT_FOOLS_MATE_PGN})
        assert imp.status_code == 200
        assert imp.json()["imported"] == 1
        game_id = imp.json()["games"][0]["id"]

        # duplicate import skips cleanly
        imp2 = client.post("/api/import/pgn", json={"pgn": SHORT_FOOLS_MATE_PGN})
        assert imp2.json()["imported"] == 0
        assert imp2.json()["skipped"] == 1

        # fast full review at depth 10 with real Stockfish
        rev = client.post(f"/api/games/{game_id}/review?stream=false", json={"depth": 10})
        assert rev.status_code == 200
        review = rev.json()["review"]
        assert review is not None
        assert len(review["moves"]) == 4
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

        # import second game and test background batch review + diagnostics
        client.post("/api/import/pgn", json={"pgn": SECOND_GAME_PGN})
        batch_start = client.post("/api/batch-review/start", json={"depth": 8, "limit": 5}).json()
        assert batch_start["total"] == 1
        deadline = time.monotonic() + 30.0
        batch_state = batch_start
        while batch_state["running"] and time.monotonic() < deadline:
            time.sleep(0.2)
            batch_state = client.get("/api/batch-review/status").json()
        assert batch_state["running"] is False
        assert batch_state["done"] == 1

        diag = client.get("/api/diagnostics", params={"player": "WhitePlayer"}).json()
        assert diag["overview"]["reviewed_games"] == 2
        assert len(diag["opening_bleed"]) >= 1
        assert len(diag["time_trouble"]["clock_buckets"]) == 4
        assert "activity" in diag and len(diag["activity"]["days"]) == 7

        # annotated PGN export & personal explorer
        pgn_resp = client.get(f"/api/games/{game_id}/annotated-pgn")
        assert pgn_resp.status_code == 200
        assert "[%eval " in pgn_resp.text
        assert '[Annotator "TotoFish' in pgn_resp.text

        exp_resp = client.get(
            "/api/explorer",
            params={"fen": "rnbqkbnr/pppppppp/8/8/8/8/PPPPPPPP/RNBQKBNR w KQkq - 0 1", "source": "personal"},
        ).json()
        assert exp_resp["available"] is True
        assert exp_resp["white"] + exp_resp["draws"] + exp_resp["black"] == 2

        # repertoire CRUD, move add, due list, and SRS rating
        rep = client.post("/api/repertoires", json={"name": "Test Rep", "color": "white"}).json()["repertoire"]
        added = client.post(
            f"/api/repertoires/{rep['id']}/moves",
            json={"fen": "rnbqkbnr/pppppppp/8/8/8/8/PPPPPPPP/RNBQKBNR w KQkq - 0 1", "move_uci": "e2e4", "comment": "Main"},
        ).json()
        assert added["created"] is True
        due = client.get(f"/api/repertoires/{rep['id']}/due").json()["nodes"]
        assert len(due) == 1
        rated = client.post(f"/api/repertoires/{rep['id']}/nodes/{due[0]['id']}/review", json={"rating": 3}).json()
        assert rated["node"]["reps"] == 1

        # drills generation + attempt + woodpecker cycle with groups
        gen = client.post("/api/drills/generate", json={"min_pv_gap_win": 3.0}).json()
        assert gen["total_drills"] >= 1
        drills = client.get("/api/drills").json()["drills"]
        first_drill = drills[0]
        attempt = client.post(
            f"/api/drills/{first_drill['id']}/attempt",
            json={"solved": True, "elapsed_ms": 5000, "mode": "srs"},
        ).json()
        assert attempt["drill"]["reps"] == 1

        wp = client.post("/api/woodpecker", json={"name": "Test Set", "size": 5}).json()["cycle"]
        assert wp["status"] == "active"
        wp_list = client.get("/api/woodpecker").json()
        assert len(wp_list["groups"]) == 1

        # conversion sparring move via isolated Stockfish UCI_LimitStrength instance
        spar = client.post(
            "/api/sparring/move",
            json={
                "fen": "rnbqkbnr/pppppppp/8/8/4P3/8/PPPP1PPP/RNBQKBNR b KQkq - 0 1",
                "elo": 1400,
                "movetime_ms": 150,
            },
        )
        assert spar.status_code == 200
        sdata = spar.json()
        assert len(sdata["uci"]) >= 4
        assert sdata["game_over"] is False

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
