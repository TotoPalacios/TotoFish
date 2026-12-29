import chess

from totofish.analysis.explainer import RuleBasedExplainer


def test_explainer_identifies_book_move() -> None:
    explainer = RuleBasedExplainer()
    board = chess.Board()
    move = board.parse_san("e4")
    res = explainer.explain(
        board_before=board,
        played_move=move,
        best_move=move,
        best_pv=[move.uci()],
        played_pv=[move.uci()],
        classification="book",
        eval_before_cp=25,
        mate_before=None,
        eval_after_cp=25,
        mate_after=None,
        win_loss=0.0,
        pv_gap_win=0.0,
        opening_name="King's Pawn Game",
    )
    assert "book" in res.headline.lower()
    assert "King's Pawn Game" in res.detail
    assert "opening" in res.tags


def test_explainer_flags_allowed_mate() -> None:
    explainer = RuleBasedExplainer()
    # fool's mate setup: white just played g4?? after f3 e5
    board = chess.Board()
    for san in ["f3", "e5"]:
        board.push_san(san)
    played = board.parse_san("g4")
    best = board.parse_san("e4")
    res = explainer.explain(
        board_before=board,
        played_move=played,
        best_move=best,
        best_pv=[best.uci()],
        played_pv=[played.uci(), "d8h4"],
        classification="blunder",
        eval_before_cp=-50,
        mate_before=None,
        eval_after_cp=None,
        mate_after=-1,
        win_loss=40.0,
        pv_gap_win=0.0,
    )
    assert "mate" in res.headline.lower()
    assert "mate_allowed" in res.tags
    assert "Qh4#" in res.detail or "Qh4" in res.detail


def test_explainer_detects_fork_in_opponent_reply() -> None:
    explainer = RuleBasedExplainer()
    # white king moves to e1 where black's knight on b4 can fork king and rook via Nc2+
    board = chess.Board("4k3/8/8/8/1n6/8/3K4/R7 w - - 0 1")
    played = board.parse_san("Ke1")
    best = board.parse_san("Rb1")
    res = explainer.explain(
        board_before=board,
        played_move=played,
        best_move=best,
        best_pv=[best.uci()],
        played_pv=[played.uci(), "b4c2", "e1d2", "c2a1"],
        classification="blunder",
        eval_before_cp=200,
        mate_before=None,
        eval_after_cp=-350,
        mate_after=None,
        win_loss=45.0,
        pv_gap_win=0.0,
    )
    assert "fork" in res.tags
    assert "rook" in res.detail.lower() or "fork" in res.headline.lower() or "fork" in res.detail.lower()
