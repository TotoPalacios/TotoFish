use std::collections::HashMap;
use std::sync::OnceLock;

use crate::academy::models::{TacticMotif, TacticsPuzzle, TacticsPuzzleStat};

fn s(v: &str) -> String {
    v.to_string()
}

pub fn tactics_puzzles() -> &'static [TacticsPuzzle] {
    static PUZZLES: OnceLock<Vec<TacticsPuzzle>> = OnceLock::new();
    PUZZLES.get_or_init(build_puzzles)
}

fn build_puzzles() -> Vec<TacticsPuzzle> {
    vec![
        // --- Pin (4) ---
        TacticsPuzzle {
            id: s("tac_pin_01"),
            motif: TacticMotif::Pin,
            title: s("Attacking the Pinned Knight"),
            rating: 1100,
            fen: s("r3k3/pp3ppp/4n3/8/5P2/8/PP4PP/R3R1K1 w q - 0 1"),
            solution_pv: vec![s("f4f5"), s("e8d7"), s("f5e6")],
            prompt: s("White to move. Exploit the absolute pin along the e-file."),
            explanation: s("The knight on e6 is pinned to the king on e8. Pushing f5 wins the knight cleanly for a pawn."),
        },
        TacticsPuzzle {
            id: s("tac_pin_02"),
            motif: TacticMotif::Pin,
            title: s("Overloading the Pinned Queen"),
            rating: 1240,
            fen: s("r3k3/pp2qppp/8/8/8/2N5/PP3PPP/3QR1K1 w q - 0 1"),
            solution_pv: vec![s("e1e7"), s("e8e7")],
            prompt: s("White to move. Strike the pinned queen on e7."),
            explanation: s("Because Black's queen is pinned to the king on e8, Rxe7+ wins the queen decisively for a rook."),
        },
        TacticsPuzzle {
            id: s("tac_pin_03"),
            motif: TacticMotif::Pin,
            title: s("Pin & Remove the Guard"),
            rating: 1380,
            fen: s("r2qk2r/pp2bppp/2n2n2/1B2N3/8/8/PPP2PPP/R1BQ1RK1 w kq - 0 1"),
            solution_pv: vec![s("e5c6"), s("d8d1"), s("c6e7")],
            prompt: s("White to move. Exploit the pin on c6 against the black king."),
            explanation: s("Nxc6 hits the queen and threatens Nxe7+ while the pin prevents ...bxc6 without dropping the a8 rook to Bxc6+."),
        },
        TacticsPuzzle {
            id: s("tac_pin_04"),
            motif: TacticMotif::Pin,
            title: s("Cross-Pin on the Back Rank"),
            rating: 1520,
            fen: s("3qk2r/pp3ppp/2n5/1B2N3/8/8/PPP2PPP/R2Q1RK1 w k - 0 1"),
            solution_pv: vec![s("e5c6"), s("d8d1"), s("f1d1")],
            prompt: s("White to move. Pile up on the pinned c6 knight."),
            explanation: s("Nxc6 forces a massive material gain because the knight is absolutely pinned to the e8 king."),
        },
        // --- Fork (4) ---
        TacticsPuzzle {
            id: s("tac_fork_01"),
            motif: TacticMotif::Fork,
            title: s("Royal Knight Fork on c7"),
            rating: 1050,
            fen: s("r3k3/pp3ppp/2n5/1N6/8/8/PPP2PPP/R3K2R w KQq - 0 1"),
            solution_pv: vec![s("b5c7"), s("e8d7"), s("c7a8")],
            prompt: s("White to move. Jump the knight into a royal fork."),
            explanation: s("Nc7+ forks the king on e8 and the rook on a8, winning a full rook."),
        },
        TacticsPuzzle {
            id: s("tac_fork_02"),
            motif: TacticMotif::Fork,
            title: s("Family Fork on c7"),
            rating: 1200,
            fen: s("r1b1k2r/pp3ppp/4q3/3N4/8/8/PPP2PPP/R2Q1RK1 w kq - 0 1"),
            solution_pv: vec![s("d5c7"), s("e8f8"), s("c7e6")],
            prompt: s("White to move. Attack king, queen, and rook in one jump."),
            explanation: s("Nc7+ delivers check while simultaneously attacking both the queen on e6 and rook on a8, winning decisive material."),
        },
        TacticsPuzzle {
            id: s("tac_fork_03"),
            motif: TacticMotif::Fork,
            title: s("Pawn Fork Through the Center"),
            rating: 1120,
            fen: s("6k1/pp3ppp/2n1b3/8/3PP3/5N2/PP2BPPP/6K1 w - - 0 1"),
            solution_pv: vec![s("d4d5"), s("e6d7"), s("d5c6")],
            prompt: s("White to move. Advance a pawn to fork two minor pieces."),
            explanation: s("d5 attacks both the knight on c6 and the bishop on e6, winning a clean piece."),
        },
        TacticsPuzzle {
            id: s("tac_fork_04"),
            motif: TacticMotif::Fork,
            title: s("Queen Check Forking King & Rook"),
            rating: 1320,
            fen: s("8/4kppp/8/r7/8/7P/5PP1/3Q2K1 w - - 0 1"),
            solution_pv: vec![s("d1e1"), s("e7f6"), s("e1a5")],
            prompt: s("White to move. Deliver check while picking up the loose rook on a5."),
            explanation: s("Qe1+ forks the king on e7 and the undefended rook on a5 along the e1-a5 diagonal."),
        },
        // --- Skewer (4) ---
        TacticsPuzzle {
            id: s("tac_skewer_01"),
            motif: TacticMotif::Skewer,
            title: s("Rank Skewer Against King & Rook"),
            rating: 1120,
            fen: s("8/8/8/8/4k2r/8/5PPP/R5K1 w - - 0 1"),
            solution_pv: vec![s("a1a4"), s("e4f5"), s("a4h4")],
            prompt: s("White to move. Skewer the black king and rook along the fourth rank."),
            explanation: s("Ra4+ checks the king on e4 and skewers the undefended rook on h4 behind it."),
        },
        TacticsPuzzle {
            id: s("tac_skewer_02"),
            motif: TacticMotif::Skewer,
            title: s("Diagonal Bishop Skewer"),
            rating: 1250,
            fen: s("r7/5ppp/8/3k4/8/8/4BPPP/6K1 w - - 0 1"),
            solution_pv: vec![s("e2f3"), s("d5d4"), s("f3a8")],
            prompt: s("White to move. Use the long diagonal to skewer king and rook."),
            explanation: s("Bf3+ checks the king on d5 and hits the rook on a8 behind it, winning a full piece."),
        },
        TacticsPuzzle {
            id: s("tac_skewer_03"),
            motif: TacticMotif::Skewer,
            title: s("Rook Skewer on the Eighth Rank"),
            rating: 1340,
            fen: s("4k2r/8/8/8/8/8/5PPP/R5K1 w - - 0 1"),
            solution_pv: vec![s("a1a8"), s("e8d7"), s("a8h8")],
            prompt: s("White to move. Check along the back rank to win the rook behind the king."),
            explanation: s("Ra8+ skewers the king on e8 and the rook on h8, winning the rook after the king moves."),
        },
        TacticsPuzzle {
            id: s("tac_skewer_04"),
            motif: TacticMotif::Skewer,
            title: s("File Skewer on King & Queen"),
            rating: 1460,
            fen: s("4q3/8/8/4k3/8/8/R4PPP/6K1 w - - 0 1"),
            solution_pv: vec![s("a2e2"), s("e5f6"), s("e2e8")],
            prompt: s("White to move. Align the rook with the black king and queen."),
            explanation: s("Re2+ pins and skewers the king on e5 to the queen on e8, winning the queen cleanly."),
        },
        // --- Discovered Attack (4) ---
        TacticsPuzzle {
            id: s("tac_disc_01"),
            motif: TacticMotif::DiscoveredAttack,
            title: s("Bishop Uncovers the Rook"),
            rating: 1200,
            fen: s("3qk3/8/8/4B3/8/8/5PPP/4R1K1 w - - 0 1"),
            solution_pv: vec![s("e5f6"), s("e8d7"), s("f6d8")],
            prompt: s("White to move. Deliver discovered check while hitting the queen and covering e7."),
            explanation: s("Bf6+ opens the e-file rook check and attacks both d8 and e7, winning the queen without counterplay."),
        },
        TacticsPuzzle {
            id: s("tac_disc_02"),
            motif: TacticMotif::DiscoveredAttack,
            title: s("Knight Uncovers Check to Win the Queen"),
            rating: 1320,
            fen: s("4k3/8/8/q3N3/8/8/3P1PPP/4R1K1 w - - 0 1"),
            solution_pv: vec![s("e5c6"), s("e8f8"), s("c6a5")],
            prompt: s("White to move. Step the knight off the e-file with discovered check while attacking the queen."),
            explanation: s("Nc6+ uncovers check from the e1 rook while hitting the queen on a5, winning it cleanly."),
        },
        TacticsPuzzle {
            id: s("tac_disc_03"),
            motif: TacticMotif::DiscoveredAttack,
            title: s("Double Check Trap"),
            rating: 1480,
            fen: s("4k3/8/8/3q4/8/8/4B3/4R1K1 w - - 0 1"),
            solution_pv: vec![s("e2f3"), s("e8d7"), s("f3d5")],
            prompt: s("White to move. Uncover the e-file rook with tempo on the queen."),
            explanation: s("Bf3+ uncovers check along the e-file while attacking the queen on d5, forcing a decisive win."),
        },
        TacticsPuzzle {
            id: s("tac_disc_04"),
            motif: TacticMotif::DiscoveredAttack,
            title: s("Knight Leap With Discovered Check"),
            rating: 1620,
            fen: s("1r2k3/8/8/4N3/8/8/5PPP/4R1K1 w - - 0 1"),
            solution_pv: vec![s("e5c6"), s("e8d7"), s("c6b8")],
            prompt: s("White to move. Move the knight off the e-file with discovered check and attack the rook."),
            explanation: s("Nc6+ discovers check from the e1 rook while attacking the undefended rook on b8."),
        },
        // --- Forcing Sequence (4) ---
        TacticsPuzzle {
            id: s("tac_force_01"),
            motif: TacticMotif::ForcingSequence,
            title: s("Removing the Promotion Guard"),
            rating: 1380,
            fen: s("6k1/4P3/4r3/8/8/8/4R3/6K1 w - - 0 1"),
            solution_pv: vec![s("e2e6"), s("g8f7"), s("e7e8q")],
            prompt: s("White to move. Eliminate the rook stopping your passed pawn."),
            explanation: s("Rxe6 captures the sole defender of e8; Black cannot stop the pawn from promoting with check."),
        },
        TacticsPuzzle {
            id: s("tac_force_02"),
            motif: TacticMotif::ForcingSequence,
            title: s("Back-Rank Overloading"),
            rating: 1450,
            fen: s("4r1k1/4qppp/8/2Q5/8/8/5PPP/3R2K1 w - - 0 1"),
            solution_pv: vec![s("c5e7"), s("e8e7"), s("d1d8")],
            prompt: s("White to move. Exploit the overloaded defender on the e-file."),
            explanation: s("Qxe7 exploits the overloaded e8 rook; recapturing allows Rd8+ followed by mate."),
        },
        TacticsPuzzle {
            id: s("tac_force_03"),
            motif: TacticMotif::ForcingSequence,
            title: s("In-Between Check & Fork"),
            rating: 1620,
            fen: s("2r3k1/5ppp/4b3/3N4/8/8/5PPP/2R3K1 w - - 0 1"),
            solution_pv: vec![s("d5e7"), s("g8f8"), s("e7c8")],
            prompt: s("White to move. Keep the tension and strike with check before capturing."),
            explanation: s("Ne7+ forks king and rook; after ...Kf8, Nxc8 wins a full rook because ...Bxc8 runs into Rxc8+."),
        },
        TacticsPuzzle {
            id: s("tac_force_04"),
            motif: TacticMotif::ForcingSequence,
            title: s("Pin & Promotion Break"),
            rating: 1750,
            fen: s("5rk1/3P4/8/8/8/8/5PPP/4R1K1 w - - 0 1"),
            solution_pv: vec![s("e1e8"), s("f8e8"), s("d7e8q")],
            prompt: s("White to move. Force the trade that promotes with checkmate."),
            explanation: s("Re8 pins the f8 rook against the back rank; taking allows dxe8=Q#."),
        },
        // --- Mating Pattern (4) ---
        TacticsPuzzle {
            id: s("tac_mate_01"),
            motif: TacticMotif::MatingPattern,
            title: s("Back-Rank Corridor Mate"),
            rating: 1050,
            fen: s("6k1/5ppp/8/8/8/8/5PPP/4R1K1 w - - 0 1"),
            solution_pv: vec![s("e1e8")],
            prompt: s("White to move. Mate in one on the eighth rank."),
            explanation: s("Re8# traps the king behind its f7, g7, and h7 pawns."),
        },
        TacticsPuzzle {
            id: s("tac_mate_02"),
            motif: TacticMotif::MatingPattern,
            title: s("Queen & Bishop Battery Mate"),
            rating: 1220,
            fen: s("6k1/5ppp/8/8/8/1B6/5QPP/6K1 w - - 0 1"),
            solution_pv: vec![s("f2f7"), s("g8h8"), s("f7f8")],
            prompt: s("White to move. Force checkmate in two along the a2-g8 diagonal."),
            explanation: s("Qxf7+ forces ...Kh8, after which Qf8# or Qg8# finishes mate."),
        },
        TacticsPuzzle {
            id: s("tac_mate_03"),
            motif: TacticMotif::MatingPattern,
            title: s("Arabian Mate in One"),
            rating: 1380,
            fen: s("7k/8/5N2/8/8/8/6R1/6K1 w - - 0 1"),
            solution_pv: vec![s("g2g8")],
            prompt: s("White to move. Coordinate knight and rook for corner mate."),
            explanation: s("Rg8# is supported by the f6 knight, which also cuts off the king's g8/h7 escapes."),
        },
        TacticsPuzzle {
            id: s("tac_mate_04"),
            motif: TacticMotif::MatingPattern,
            title: s("Smothered Mate Finish"),
            rating: 1580,
            fen: s("5r1k/6pp/7N/8/8/1Q6/6PP/6K1 w - - 0 1"),
            solution_pv: vec![s("b3g8"), s("f8g8"), s("h6f7")],
            prompt: s("White to move. Sacrifice the queen to smother the cornered king."),
            explanation: s("Qg8+ Rxg8 Nf7# forces Black's own rook to block the escape square."),
        },
    ]
}

// elo update for standard tactics solver
pub fn update_tactics_rating(player_rating: i32, puzzle_rating: i32, solved: bool) -> i32 {
    let expected = 1.0 / (1.0 + 10_f64.powf((puzzle_rating - player_rating) as f64 / 400.0));
    let score = if solved { 1.0 } else { 0.0 };
    let delta = (24.0 * (score - expected)).round() as i32;
    (player_rating + delta).clamp(600, 2600)
}

// order puzzles by motif filter, preferring unsolved or lowest-accuracy entries first
pub fn build_puzzle_queue(
    motif: Option<TacticMotif>,
    stats: &HashMap<String, TacticsPuzzleStat>,
) -> Vec<usize> {
    let all = tactics_puzzles();
    let mut indices: Vec<usize> = all
        .iter()
        .enumerate()
        .filter(|(_, p)| motif.map(|m| p.motif == m).unwrap_or(true))
        .map(|(i, _)| i)
        .collect();

    indices.sort_by_key(|&idx| {
        let p = &all[idx];
        let st = stats.get(&p.id);
        let solved = st.map(|x| x.solved).unwrap_or(0);
        let attempts = st.map(|x| x.attempts).unwrap_or(0);
        (solved > 0, attempts, p.rating, idx)
    });
    indices
}
