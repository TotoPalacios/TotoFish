from datetime import datetime, timezone
from pathlib import Path

import chess

from totofish.analysis.repertoire import (
    add_repertoire_move,
    compute_repertoire_srs,
    export_repertoire_pgn,
    import_repertoire_pgn,
)
from totofish.db.store import Store


def test_repertoire_transposition_and_branching_pgn_roundtrip(tmp_path: Path) -> None:
    store = Store(tmp_path / "rep.db")
    rep = store.create_repertoire("QGD", "white", chess.STARTING_FEN)

    pgn = """[Event "Prep"]
[White "QGD"]
[Black "Prep"]
[Result "*"]

1. d4 d5 (1... Nf6 2. c4 e6 3. Nf3 d5) 2. c4 e6 3. Nf3 *
"""
    stats = import_repertoire_pgn(store, rep["id"], pgn)
    assert stats["games"] == 1
    assert stats["added"] >= 6

    # transposition lookup: 1.d4 d5 2.c4 e6 reaches the same fen_key as 1.d4 Nf6 2.c4 e6 3.Nf3 d5? wait check after 1.d4 d5 2.c4 e6
    board = chess.Board()
    for san in ["d4", "d5", "c4", "e6"]:
        board.push_san(san)
    node, created = add_repertoire_move(store, rep["id"], board.fen(), "g1f3", "Main line")
    assert created is False  # already imported from mainline
    assert node["comment"] == "Main line"

    exported = export_repertoire_pgn(store, rep["id"])
    assert "1. d4 d5" in exported
    assert "Nf6" in exported
    assert "Main line" in exported


def test_repertoire_srs_ratings_1_through_4() -> None:
    now = datetime(2026, 12, 29, 12, 0, tzinfo=timezone.utc)
    again = compute_repertoire_srs(reps=2, interval_days=6.0, ease_factor=2.5, lapses=0, rating=1, now=now)
    assert again["reps"] == 0
    assert again["lapses"] == 1
    assert again["due_at"] == "2026-12-29T12:10:00Z"

    hard = compute_repertoire_srs(reps=1, interval_days=1.0, ease_factor=2.5, lapses=0, rating=2, now=now)
    assert hard["interval_days"] == 1.2

    good = compute_repertoire_srs(reps=1, interval_days=1.0, ease_factor=2.5, lapses=0, rating=3, now=now)
    assert good["interval_days"] == 6.0

    easy = compute_repertoire_srs(reps=0, interval_days=0.0, ease_factor=2.5, lapses=0, rating=4, now=now)
    assert easy["interval_days"] == 4.0
    assert easy["ease_factor"] == 2.65
