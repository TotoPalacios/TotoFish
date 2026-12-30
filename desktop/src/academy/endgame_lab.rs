use std::sync::OnceLock;

use shakmaty::{Color, KnownOutcome, Outcome, Position};

use crate::academy::models::{EndgameCategory, EndgameDrill, EndgameGoal};
use crate::academy::session::EndgameOutcome;

fn s(v: &str) -> String {
    v.to_string()
}

pub fn endgame_drills() -> &'static [EndgameDrill] {
    static DRILLS: OnceLock<Vec<EndgameDrill>> = OnceLock::new();
    DRILLS.get_or_init(build_drills)
}

fn build_drills() -> Vec<EndgameDrill> {
    vec![
        // --- King & Pawn (3) ---
        EndgameDrill {
            id: s("eg_kp_opposition"),
            category: EndgameCategory::KingAndPawn,
            title: s("Direct Opposition & Key Squares"),
            difficulty: s("Foundational"),
            fen: s("4k3/8/8/4PK2/8/8/8/8 w - - 0 1"),
            player_color: s("white"),
            goal: EndgameGoal::Win,
            key_idea: s("Advance the king ahead of the pawn and hold opposition so the enemy king steps aside."),
            hint_uci: Some(s("f5e6")),
        },
        EndgameDrill {
            id: s("eg_kp_distant"),
            category: EndgameCategory::KingAndPawn,
            title: s("Passed Pawn Outflanking"),
            difficulty: s("Intermediate"),
            fen: s("2k5/8/8/3PK3/8/8/8/8 w - - 0 1"),
            player_color: s("white"),
            goal: EndgameGoal::Win,
            key_idea: s("Drive straight to d6 or e6 to seize the 6th-rank key squares before pushing the pawn."),
            hint_uci: Some(s("e5e6")),
        },
        EndgameDrill {
            id: s("eg_kp_hold_draw"),
            category: EndgameCategory::KingAndPawn,
            title: s("Defensive Opposition Hold"),
            difficulty: s("Foundational"),
            fen: s("4k3/8/8/4P3/4K3/8/8/8 b - - 0 1"),
            player_color: s("black"),
            goal: EndgameGoal::HoldDraw { target_plies: 16 },
            key_idea: s("Step straight opposite White's king whenever it moves laterally and wait behind the pawn."),
            hint_uci: Some(s("e8e7")),
        },
        // --- Rook Endgames (3) ---
        EndgameDrill {
            id: s("eg_rook_lucena"),
            category: EndgameCategory::RookEndgames,
            title: s("Building the 4th-Rank Bridge"),
            difficulty: s("Intermediate"),
            fen: s("2k1K3/4P3/8/8/8/8/r7/5R2 w - - 0 1"),
            player_color: s("white"),
            goal: EndgameGoal::Win,
            key_idea: s("Push the black king away or lift your rook to the 4th rank so it can shield checks on the promotion file."),
            hint_uci: Some(s("f1c1")),
        },
        EndgameDrill {
            id: s("eg_rook_philidor"),
            category: EndgameCategory::RookEndgames,
            title: s("Third-Rank Defensive Barrier"),
            difficulty: s("Intermediate"),
            fen: s("8/4k3/8/4K3/4P3/8/r7/3R4 b - - 0 1"),
            player_color: s("black"),
            goal: EndgameGoal::HoldDraw { target_plies: 20 },
            key_idea: s("Place the rook on the 6th rank first; once the pawn pushes to e5, drop behind the king and give perpetual checks."),
            hint_uci: Some(s("a2a6")),
        },
        EndgameDrill {
            id: s("eg_rook_active"),
            category: EndgameCategory::RookEndgames,
            title: s("Rook Behind the Passed Pawn"),
            difficulty: s("Advanced"),
            fen: s("3k4/8/3PK3/8/8/8/r7/3R4 w - - 0 1"),
            player_color: s("white"),
            goal: EndgameGoal::Win,
            key_idea: s("Keep the pawn guarded from behind, maneuver the king around checks, and escort d7-d8."),
            hint_uci: Some(s("d1d5")),
        },
        // --- Minor Pieces (3) ---
        EndgameDrill {
            id: s("eg_minor_knight_bishop"),
            category: EndgameCategory::MinorPieces,
            title: s("Good Knight vs. Bad Bishop"),
            difficulty: s("Advanced"),
            fen: s("8/6p1/3bk3/3Npp2/4P3/6P1/5P1P/6K1 w - - 0 1"),
            player_color: s("white"),
            goal: EndgameGoal::Win,
            key_idea: s("Centralize the king, fix enemy pawns on dark squares, and use knight maneuvers to penetrate."),
            hint_uci: Some(s("g1g2")),
        },
        EndgameDrill {
            id: s("eg_minor_bishop_pair"),
            category: EndgameCategory::MinorPieces,
            title: s("Two Bishops vs. Lone King"),
            difficulty: s("Foundational"),
            fen: s("8/8/8/3k4/8/3BB3/4K3/8 w - - 0 1"),
            player_color: s("white"),
            goal: EndgameGoal::Win,
            key_idea: s("Sweep the black king toward a corner with parallel bishops and close in with your king."),
            hint_uci: Some(s("e2f3")),
        },
        EndgameDrill {
            id: s("eg_minor_wrong_bishop"),
            category: EndgameCategory::MinorPieces,
            title: s("Wrong-Color Rook Pawn Hold"),
            difficulty: s("Foundational"),
            fen: s("7k/8/8/7P/8/6B1/8/6K1 b - - 0 1"),
            player_color: s("black"),
            goal: EndgameGoal::HoldDraw { target_plies: 16 },
            key_idea: s("Wait in the h8 corner; because White's bishop does not control h8, the pawn can never promote."),
            hint_uci: Some(s("h8h7")),
        },
        // --- Opposite Bishops (3) ---
        EndgameDrill {
            id: s("eg_ocb_connected"),
            category: EndgameCategory::OppositeBishops,
            title: s("Connected Passed Pawns Push"),
            difficulty: s("Intermediate"),
            fen: s("8/5k2/2B5/4PP2/8/5b2/6K1/8 w - - 0 1"),
            player_color: s("white"),
            goal: EndgameGoal::Win,
            key_idea: s("Keep connected pawns separated from the blockade by advancing together with king support."),
            hint_uci: Some(s("g2f3")),
        },
        EndgameDrill {
            id: s("eg_ocb_blockade"),
            category: EndgameCategory::OppositeBishops,
            title: s("Opposite-Color Blockade Draw"),
            difficulty: s("Intermediate"),
            fen: s("8/8/3bk3/3PP3/8/4B3/4K3/8 b - - 0 1"),
            player_color: s("black"),
            goal: EndgameGoal::HoldDraw { target_plies: 20 },
            key_idea: s("Hold the dark squares tightly with your bishop and king so White's pawns never advance safely."),
            hint_uci: Some(s("e6d5")),
        },
        EndgameDrill {
            id: s("eg_ocb_separated"),
            category: EndgameCategory::OppositeBishops,
            title: s("Two Separated Passed Pawns"),
            difficulty: s("Advanced"),
            fen: s("8/1P4P1/8/8/3k4/8/4b3/3BK3 w - - 0 1"),
            player_color: s("white"),
            goal: EndgameGoal::Win,
            key_idea: s("Use wide pawn separation to overload Black's king and bishop across both wings."),
            hint_uci: Some(s("e1d2")),
        },
        // --- Queen vs Pawn (3) ---
        EndgameDrill {
            id: s("eg_qvp_central"),
            category: EndgameCategory::QueenVsPawn,
            title: s("Winning vs. Central 7th-Rank Pawn"),
            difficulty: s("Intermediate"),
            fen: s("8/8/8/8/6K1/4Q3/3p4/3k4 w - - 0 1"),
            player_color: s("white"),
            goal: EndgameGoal::Win,
            key_idea: s("Check Black's king onto the d1 blockading square so your king steps closer by one tempo each cycle."),
            hint_uci: Some(s("g4f3")),
        },
        EndgameDrill {
            id: s("eg_qvp_bishop_pawn"),
            category: EndgameCategory::QueenVsPawn,
            title: s("Bishop Pawn Stalemate Draw"),
            difficulty: s("Intermediate"),
            fen: s("8/8/8/1K6/8/3Q4/5p2/6k1 b - - 0 1"),
            player_color: s("black"),
            goal: EndgameGoal::HoldDraw { target_plies: 16 },
            key_idea: s("Step toward h1 whenever White stops checking; capturing on f2 is stalemate if the king reaches the corner."),
            hint_uci: Some(s("g1g2")),
        },
        EndgameDrill {
            id: s("eg_qvp_rook_pawn"),
            category: EndgameCategory::QueenVsPawn,
            title: s("Rook Pawn Corner Draw"),
            difficulty: s("Foundational"),
            fen: s("8/8/8/5K2/3Q4/1k6/p7/8 b - - 0 1"),
            player_color: s("black"),
            goal: EndgameGoal::HoldDraw { target_plies: 16 },
            key_idea: s("Shuffle near the a1 corner while White's king stands far away; entering the corner forces stalemate."),
            hint_uci: Some(s("b3a3")),
        },
        // --- Fortresses (3) ---
        EndgameDrill {
            id: s("eg_fort_rq"),
            category: EndgameCategory::Fortresses,
            title: s("Rook & Pawn vs. Queen Fortress"),
            difficulty: s("Advanced"),
            fen: s("8/6p1/6k1/5r2/8/8/3Q4/6K1 b - - 0 1"),
            player_color: s("black"),
            goal: EndgameGoal::HoldDraw { target_plies: 20 },
            key_idea: s("Keep your rook glued to the protected pawn near the king so White's queen finds no entry square."),
            hint_uci: Some(s("f5g5")),
        },
        EndgameDrill {
            id: s("eg_fort_wrong_b"),
            category: EndgameCategory::Fortresses,
            title: s("Corner Fortress vs. Bishop + h-Pawn"),
            difficulty: s("Foundational"),
            fen: s("6k1/8/6K1/7P/8/8/3B4/8 b - - 0 1"),
            player_color: s("black"),
            goal: EndgameGoal::HoldDraw { target_plies: 16 },
            key_idea: s("Block the h-file and sit firmly on g8 and h8 where the light-squared bishop cannot drive you out."),
            hint_uci: Some(s("g8h8")),
        },
        EndgameDrill {
            id: s("eg_fort_rb_vs_r"),
            category: EndgameCategory::Fortresses,
            title: s("Closed Shelter Hold vs. Exchange"),
            difficulty: s("Advanced"),
            fen: s("8/5pk1/5bp1/6p1/8/5R2/5PPP/6K1 b - - 0 1"),
            player_color: s("black"),
            goal: EndgameGoal::HoldDraw { target_plies: 20 },
            key_idea: s("Maintain the dark-square bishop and pawn shield to prevent White's rook from infiltrating the 7th rank."),
            hint_uci: Some(s("f6d4")),
        },
    ]
}

pub fn evaluate_endgame_state(
    pos: &shakmaty::Chess,
    goal: &EndgameGoal,
    player_color: shakmaty::Color,
    plies_played: usize,
) -> Option<EndgameOutcome> {
    match pos.outcome() {
        Outcome::Known(KnownOutcome::Decisive { winner }) => {
            return Some(if winner == player_color {
                EndgameOutcome::Win
            } else {
                EndgameOutcome::Loss
            });
        }
        Outcome::Known(KnownOutcome::Draw) => {
            return Some(match goal {
                EndgameGoal::HoldDraw { .. } => EndgameOutcome::DrawHeld,
                EndgameGoal::Win => EndgameOutcome::DrawUnachieved,
            });
        }
        Outcome::Unknown => {}
    }

    if let EndgameGoal::HoldDraw { target_plies } = goal {
        if plies_played >= *target_plies {
            return Some(EndgameOutcome::DrawHeld);
        }
    }
    None
}

pub fn drill_color(drill: &EndgameDrill) -> shakmaty::Color {
    if drill.player_color.eq_ignore_ascii_case("black") {
        Color::Black
    } else {
        Color::White
    }
}
