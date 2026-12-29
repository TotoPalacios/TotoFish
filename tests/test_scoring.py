import pytest

from totofish.analysis.scoring import (
    classify_move,
    compute_acpl,
    eval_to_win_pct,
    game_accuracy,
    move_accuracy,
    mover_win_pct,
)


def test_eval_to_win_pct_matches_lichess_curve() -> None:
    assert eval_to_win_pct(0, None) == pytest.approx(50.0, abs=0.01)
    assert eval_to_win_pct(100, None) == pytest.approx(59.10, abs=0.1)
    assert eval_to_win_pct(-100, None) == pytest.approx(40.90, abs=0.1)
    assert eval_to_win_pct(None, 3) == 100.0
    assert eval_to_win_pct(None, -2) == 0.0
    # extreme centipawns stay bounded below 100 and above 0
    assert 95.0 < eval_to_win_pct(1500, None) < 100.0
    assert 0.0 < eval_to_win_pct(-1500, None) < 5.0


def test_mover_win_pct_and_move_accuracy() -> None:
    assert mover_win_pct(65.0, is_white=True) == pytest.approx(65.0)
    assert mover_win_pct(65.0, is_white=False) == pytest.approx(35.0)
    assert move_accuracy(50.0, 50.0) == 100.0
    assert move_accuracy(50.0, 55.0) == 100.0
    assert move_accuracy(60.0, 55.0) == pytest.approx(79.82, abs=0.05)
    assert move_accuracy(90.0, 10.0) < 5.0


def test_game_accuracy_and_acpl() -> None:
    assert game_accuracy([50.0, 50.0], [100.0, 100.0]) == pytest.approx(100.0)
    # a single bad blunder should drop accuracy without collapsing to zero
    acc = game_accuracy([50.0, 50.0, 50.0, 50.0], [98.0, 96.0, 94.0, 0.0])
    assert 10.0 < acc < 60.0
    assert compute_acpl([0, 20, 40, 1500]) == pytest.approx((0 + 20 + 40 + 1000) / 4)
    assert compute_acpl([]) == 0.0


def test_classify_move_covers_all_grades() -> None:
    assert (
        classify_move(
            played_uci="e2e4",
            best_uci="e2e4",
            mover_win_before=52.0,
            mover_win_after=52.0,
            mate_before=None,
            mate_after=None,
            is_book=True,
        )
        == "book"
    )
    # engine top choice stays best even with minor search-depth noise
    assert (
        classify_move(
            played_uci="d2d4",
            best_uci="d2d4",
            mover_win_before=55.0,
            mover_win_after=51.0,
            mate_before=None,
            mate_after=None,
        )
        == "best"
    )
    assert (
        classify_move(
            played_uci="h5f7",
            best_uci="h5f7",
            mover_win_before=60.0,
            mover_win_after=72.0,
            mate_before=None,
            mate_after=None,
            pv_gap_win=14.0,
            is_sacrifice=True,
        )
        == "brilliant"
    )
    assert (
        classify_move(
            played_uci="e4e5",
            best_uci="e4e5",
            mover_win_before=55.0,
            mover_win_after=58.0,
            mate_before=None,
            mate_after=None,
            pv_gap_win=15.0,
        )
        == "great"
    )
    assert (
        classify_move(
            played_uci="g1f3",
            best_uci="d2d4",
            mover_win_before=55.0,
            mover_win_after=53.5,
            mate_before=None,
            mate_after=None,
        )
        == "excellent"
    )
    assert (
        classify_move(
            played_uci="c2c3",
            best_uci="d2d4",
            mover_win_before=55.0,
            mover_win_after=51.5,
            mate_before=None,
            mate_after=None,
        )
        == "good"
    )
    assert (
        classify_move(
            played_uci="a2a3",
            best_uci="d2d4",
            mover_win_before=55.0,
            mover_win_after=48.0,
            mate_before=None,
            mate_after=None,
        )
        == "inaccuracy"
    )
    assert (
        classify_move(
            played_uci="b2b4",
            best_uci="d2d4",
            mover_win_before=55.0,
            mover_win_after=40.0,
            mate_before=None,
            mate_after=None,
        )
        == "mistake"
    )
    assert (
        classify_move(
            played_uci="e1e2",
            best_uci="d2d4",
            mover_win_before=82.0,
            mover_win_after=50.0,
            mate_before=None,
            mate_after=None,
        )
        == "missed_win"
    )
    assert (
        classify_move(
            played_uci="f2f3",
            best_uci="g1f3",
            mover_win_before=55.0,
            mover_win_after=25.0,
            mate_before=None,
            mate_after=None,
        )
        == "blunder"
    )
    # allowing a forced mate when none existed is always a blunder
    assert (
        classify_move(
            played_uci="f2f3",
            best_uci="g1f3",
            mover_win_before=50.0,
            mover_win_after=0.0,
            mate_before=None,
            mate_after=-2,
        )
        == "blunder"
    )
