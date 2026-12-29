import chess

from totofish.analysis.openings import OpeningBook


def _uci_from_san(san_moves: list[str]) -> list[str]:
    board = chess.Board()
    out: list[str] = []
    for san in san_moves:
        move = board.parse_san(san)
        out.append(move.uci())
        board.push(move)
    return out


def test_opening_book_detects_ruy_lopez_and_book_ply() -> None:
    book = OpeningBook.default()
    moves = _uci_from_san(["e4", "e5", "Nf3", "Nc6", "Bb5", "a6", "Ba4", "Nf6", "O-O", "Be7", "h3"])
    match = book.detect_opening(moves)
    assert match.eco.startswith("C")
    assert "Ruy Lopez" in match.name
    assert match.book_ply >= 6


def test_opening_book_matches_transpositions() -> None:
    book = OpeningBook.default()
    # queen's gambit declined reached via English move order 1.c4 e6 2.d4 d5
    transposed = _uci_from_san(["c4", "e6", "d4", "d5"])
    match = book.detect_opening(transposed)
    assert match.eco == "D30"
    assert "Queen's Gambit Declined" in match.name
    assert match.book_ply == 4
