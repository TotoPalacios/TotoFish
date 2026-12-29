import pytest

from totofish.importers.pgn import parse_clock_comment, parse_pgn_games


SAMPLE_PGN = """[Event "Live Chess"]
[Site "Chess.com"]
[Date "2026.12.29"]
[White "OscarMakuvise"]
[Black "PALACI0S"]
[Result "0-1"]
[UTCDate "2026.12.29"]
[UTCTime "18:11:06"]
[WhiteElo "1317"]
[BlackElo "1328"]
[TimeControl "300+2"]
[Termination "PALACI0S won by resignation"]

1. d4 {[%clk 0:05:00]} 1... Nf6 {[%clk 0:04:58.5]} 2. Bf4 {[%clk 0:04:57]} 2... c5 {[%clk 0:04:56.5]} 0-1
"""


def test_parse_clock_comment() -> None:
    assert parse_clock_comment("[%clk 0:05:00]") == pytest.approx(300.0)
    assert parse_clock_comment("[%clk 1:02:03.5]") == pytest.approx(3723.5)
    assert parse_clock_comment("no clock here") is None


def test_parse_pgn_games_extracts_metadata_clocks_and_time_spent() -> None:
    games = parse_pgn_games(SAMPLE_PGN, source="pgn")
    assert len(games) == 1
    g = games[0]
    assert g["white_player"] == "OscarMakuvise"
    assert g["black_player"] == "PALACI0S"
    assert g["white_elo"] == 1317
    assert g["black_elo"] == 1328
    assert g["result"] == "0-1"
    assert g["time_control"] == "300+2"
    assert g["time_class"] == "blitz"
    assert g["ply_count"] == 4
    assert len(g["pgn_hash"]) == 64

    moves = g["moves"]
    assert [m["san"] for m in moves] == ["d4", "Nf6", "Bf4", "c5"]
    assert moves[0]["clock_seconds"] == pytest.approx(300.0)
    assert moves[1]["clock_seconds"] == pytest.approx(298.5)
    # white move 2: 300 + 2 - 297 = 5s spent
    assert moves[2]["time_spent_seconds"] == pytest.approx(5.0)
    # black move 2: 298.5 + 2 - 296.5 = 4s spent
    assert moves[3]["time_spent_seconds"] == pytest.approx(4.0)


def test_parse_multiple_pgn_games_and_stable_hash() -> None:
    multi = SAMPLE_PGN + "\n\n" + SAMPLE_PGN.replace("18:11:06", "19:00:00")
    games = parse_pgn_games(multi, source="pgn")
    assert len(games) == 2
    assert games[0]["pgn_hash"] != games[1]["pgn_hash"]
    same = parse_pgn_games(SAMPLE_PGN, source="pgn")
    assert same[0]["pgn_hash"] == games[0]["pgn_hash"]
