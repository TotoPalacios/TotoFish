use std::sync::OnceLock;

use shakmaty::Position;

use crate::academy::models::{CandidateCheckpoint, CandidateScore, MasterGameStudy};
use crate::analysis::scoring::{eval_to_win_pct, mover_win_pct};
use crate::chess_util::{move_to_san, parse_fen, uci_to_move};
use crate::importers::pgn::parse_pgn_game;

fn s(v: &str) -> String {
    v.to_string()
}

pub fn curated_master_games() -> &'static [MasterGameStudy] {
    static GAMES: OnceLock<Vec<MasterGameStudy>> = OnceLock::new();
    GAMES.get_or_init(build_games)
}

fn make_checkpoint(
    pgn: &str,
    ply: usize,
    prompt: &str,
    bonus_ucis: &[&str],
    reveal_note: &str,
    plan_arrows: &[(&str, &str, &str)],
    theme_tag: &str,
) -> CandidateCheckpoint {
    let parsed = parse_pgn_game(pgn, "academy", None).expect("valid master study pgn");
    let mv = parsed
        .moves
        .get(ply.saturating_sub(1))
        .unwrap_or_else(|| panic!("missing ply {} in study pgn", ply));
    CandidateCheckpoint {
        ply,
        fen: mv.fen_before.clone(),
        prompt: prompt.to_string(),
        master_uci: mv.uci.clone(),
        master_san: mv.san.clone(),
        bonus_ucis: bonus_ucis.iter().map(|u| (*u).to_string()).collect(),
        reveal_note: reveal_note.to_string(),
        plan_arrows: plan_arrows
            .iter()
            .map(|(a, b, st)| ((*a).to_string(), (*b).to_string(), (*st).to_string()))
            .collect(),
        theme_tag: theme_tag.to_string(),
    }
}

fn build_games() -> Vec<MasterGameStudy> {
    // 1. Open Italian Central Initiative (White wins)
    let study1_pgn = "\
[Event \"Central Initiative\"]
[White \"White\"]
[Black \"Black\"]
[Result \"1-0\"]

1. e4 e5 2. Nf3 Nc6 3. Bc4 Bc5 4. c3 Nf6 5. d4 exd4 6. cxd4 Bb4+ 7. Bd2 Bxd2+ 8. Nbxd2 d5 9. exd5 Nxd5 10. Qb3 Nce7 11. O-O O-O 12. Rfe1 c6 13. a4 Qb6 14. Qa3 Qb4 15. Qxb4 Nxb4 16. Rxe7 1-0";

    // 2. Rook Penetration on the e-file (White wins)
    let study2_pgn = "\
[Event \"Open File Control\"]
[White \"White\"]
[Black \"Black\"]
[Result \"1-0\"]

1. e4 e5 2. Nf3 Nc6 3. Bb5 a6 4. Ba4 Nf6 5. O-O Nxe4 6. d4 b5 7. Bb3 d5 8. dxe5 Be6 9. c3 Be7 10. Re1 O-O 11. Nbd2 Nc5 12. Bc2 d4 13. cxd4 Nxd4 14. Nxd4 Qxd4 15. Qe2 Rad8 16. Nf3 Qg4 17. h3 Qh5 18. Bf4 Bd5 19. Nd4 Qxe2 20. Nxe2 Ne6 21. Be3 c5 22. Red1 Bc6 23. Ng3 g6 24. f4 Nd4 25. Be4 Bh4 26. Bxc6 Nxc6 27. Ne4 1-0";

    // 3. Dark-Square Dominance & Counterplay (Black wins)
    let study3_pgn = "\
[Event \"Dark-Square Invasion\"]
[White \"White\"]
[Black \"Black\"]
[Result \"0-1\"]

1. d4 Nf6 2. c4 e6 3. Nc3 Bb4 4. e3 O-O 5. Bd3 d5 6. Nf3 c5 7. O-O Nc6 8. a3 Bxc3 9. bxc3 dxc4 10. Bxc4 Qc7 11. Bd3 e5 12. Qc2 Re8 13. Nxe5 Nxe5 14. dxe5 Qxe5 15. f3 Bd7 16. a4 Rad8 17. e4 Bc6 18. Bc4 h6 19. Be3 b6 20. Rfe1 Rd7 21. Bf2 Red8 22. Bg3 Qg5 23. Re2 Nh5 24. Bf2 Nf4 25. Bg3 Nxe2+ 26. Bxe2 Rd2 0-1";

    // 4. Queen's Gambit Pin & Kingside Pressure (White wins)
    let study4_pgn = "\
[Event \"Central Bind & Break\"]
[White \"White\"]
[Black \"Black\"]
[Result \"1-0\"]

1. d4 d5 2. c4 e6 3. Nc3 Nf6 4. Bg5 Be7 5. e3 O-O 6. Nf3 Nbd7 7. Rc1 c6 8. Bd3 dxc4 9. Bxc4 Nd5 10. Bxe7 Qxe7 11. O-O Nxc3 12. Rxc3 e5 13. dxe5 Nxe5 14. Nxe5 Qxe5 15. f4 Qe7 16. f5 Qf6 17. e4 Re8 18. Qh5 g6 19. fxg6 Qd4+ 20. Kh1 hxg6 21. Bxf7+ Kf8 22. Bxg6+ Ke7 23. Qh7+ Kd8 24. Bxe8 Kxe8 25. Rcf3 1-0";

    // 5. Sicilian Outpost & Exchange Pressure (Black wins)
    let study5_pgn = "\
[Event \"Counterattacking the Center\"]
[White \"White\"]
[Black \"Black\"]
[Result \"0-1\"]

1. e4 c5 2. Nf3 d6 3. d4 cxd4 4. Nxd4 Nf6 5. Nc3 a6 6. Be2 e5 7. Nb3 Be7 8. O-O O-O 9. Be3 Be6 10. f3 Nbd7 11. Qd2 b5 12. Rfd1 Nb6 13. Qe1 Qc7 14. Rac1 Rac8 15. a3 Rfd8 16. Qf2 Nc4 17. Bxc4 bxc4 18. Bb6 Qb7 19. Bxd8 Rxd8 20. Na5 Qc7 21. Nd5 Bxd5 22. exd5 Qxa5 0-1";

    // 6. Active Rook Endgame Conversion (White wins)
    let study6_pgn = "\
[Event \"Active Pieces in Transition\"]
[White \"White\"]
[Black \"Black\"]
[Result \"1-0\"]

1. e4 c6 2. d4 d5 3. exd5 cxd5 4. Bd3 Nc6 5. c3 Nf6 6. Bf4 Bg4 7. Qb3 Qd7 8. Nd2 e6 9. Ngf3 Bxf3 10. Nxf3 Bd6 11. Bxd6 Qxd6 12. O-O O-O 13. Rae1 Nd7 14. Qd1 Rab8 15. Ng5 h6 16. Qh5 hxg5 17. Qh7# 1-0";

    vec![
        MasterGameStudy {
            id: s("mg_italian_central"),
            title: s("Central Initiative & Weak f7"),
            theme: s("Development & Tempo"),
            difficulty: s("Foundational"),
            focus_color: s("white"),
            white_label: s("Attacking Side (White)"),
            black_label: s("Defending Side (Black)"),
            result: s("1-0"),
            summary: s("Trade down the early pin, keep pressure on the pinned knight along the e-file, and exploit the unguarded defender on e7."),
            pgn: s(study1_pgn),
            start_ply: 18,
            checkpoints: vec![
                make_checkpoint(
                    study1_pgn,
                    19,
                    "Black just recaptured on d5. How do you put maximum pressure on both f7 and b7 while developing with tempo?",
                    &[],
                    "Qb3 targets both d5 and b7 simultaneously, forcing Black to compromise coordination.",
                    &[("b3", "d5", "green"), ("b3", "b7", "blue")],
                    "Double Attack",
                ),
                make_checkpoint(
                    study1_pgn,
                    23,
                    "Black castled to escape the central pin. Which rook move stakes a lasting claim on the open file?",
                    &["f1d1"],
                    "Rfe1 activates the rook with total control of the e-file, threatening tactical pressure against e7.",
                    &[("f1", "e1", "green"), ("e1", "e7", "red")],
                    "Open File",
                ),
                make_checkpoint(
                    study1_pgn,
                    25,
                    "Black reinforced d5 with ...c6. How do you prepare to kick or deflect the queen while claiming queenside space?",
                    &["a2a4"],
                    "Expanding with a4 clamps b5 and opens options for the queen via a3 against the pinned e7 knight.",
                    &[("a4", "b5", "blue"), ("a3", "e7", "amber")],
                    "Space & Deflection",
                ),
                make_checkpoint(
                    study1_pgn,
                    27,
                    "Black challenged your queen with ...Qb6. Where does your queen stay most lethal along the diagonal?",
                    &[],
                    "Qa3 shifts the attack right down the a3-f8 diagonal, pinning the e7 knight against the undefended e-file.",
                    &[("a3", "e7", "green")],
                    "Pin Exploitation",
                ),
            ],
        },
        MasterGameStudy {
            id: s("mg_open_file_outpost"),
            title: s("Open File & Central Knight Outpost"),
            theme: s("Piece Improvement"),
            difficulty: s("Intermediate"),
            focus_color: s("white"),
            white_label: s("Positional Side (White)"),
            black_label: s("Counterplay Side (Black)"),
            result: s("1-0"),
            summary: s("Neutralize Black's early central counterplay, exchange queens into a favorable middlegame transition, and dominate the center squares."),
            pgn: s(study2_pgn),
            start_ply: 32,
            checkpoints: vec![
                make_checkpoint(
                    study2_pgn,
                    33,
                    "Black's queen landed on g4 hitting h3 and eyeing the kingside. How do you defend while keeping tempo?",
                    &["c1f4"],
                    "h3 asks the queen a direct question immediately while creating luft for the back rank.",
                    &[("h3", "g4", "green")],
                    "Prophylaxis",
                ),
                make_checkpoint(
                    study2_pgn,
                    35,
                    "With the queen driven to h5, which developing move completes coordination and targets c7?",
                    &["c1e3"],
                    "Bf4 claims the active diagonal, attacks c7, and connects the rooks across the first rank.",
                    &[("c1", "f4", "green"), ("f4", "c7", "blue")],
                    "Development",
                ),
                make_checkpoint(
                    study2_pgn,
                    37,
                    "Black pressured f3 with ...Bd5. Which knight hop stops Black's threat and forces a queen trade?",
                    &["f3d4"],
                    "Nd4 centralizes strongly, defends against ...Bxf3 ideas, and forces queens off into a dominant ending.",
                    &[("f3", "d4", "green"), ("d4", "e2", "amber")],
                    "Centralization",
                ),
                make_checkpoint(
                    study2_pgn,
                    43,
                    "Both sides have completed development. How do you contest the open d-file directly?",
                    &["a1d1"],
                    "Red1 fights for the central file while keeping the a-rook flexible for queenside play.",
                    &[("e1", "d1", "green")],
                    "File Control",
                ),
            ],
        },
        MasterGameStudy {
            id: s("mg_dark_square_invasion"),
            title: s("Seventh-Rank Rook Invasion"),
            theme: s("Seventh Rank & Initiative"),
            difficulty: s("Intermediate"),
            focus_color: s("black"),
            white_label: s("Static Side (White)"),
            black_label: s("Active Side (Black)"),
            result: s("0-1"),
            summary: s("Punish sluggish bishop maneuvering by doubling rooks on the d-file and invading f4 and d2 with decisive coordination."),
            pgn: s(study3_pgn),
            start_ply: 40,
            checkpoints: vec![
                make_checkpoint(
                    study3_pgn,
                    42,
                    "White tucked the bishop on f2. Which move doubles rooks and takes total command of the open d-file?",
                    &[],
                    "Red8 doubles smoothly on the d-file before White can untangle the queen or contest d2.",
                    &[("e8", "d8", "green"), ("d7", "d2", "red")],
                    "Rook Doubling",
                ),
                make_checkpoint(
                    study3_pgn,
                    44,
                    "White stepped to g3. How do you keep queens on the board while eyeing g2 and forcing concessions?",
                    &[],
                    "Qg5 maintains pressure along the g-file and prepares ...Nh5 to attack the g3 bishop.",
                    &[("e5", "g5", "green"), ("f6", "h5", "blue")],
                    "Piece Activity",
                ),
                make_checkpoint(
                    study3_pgn,
                    46,
                    "White reinforced along the e-file with Re2. Which knight maneuver attacks g3 and targets the weak f4 outpost?",
                    &["g5f4"],
                    "Nh5 eyes both g3 and f4, threatening to jump into the camp with tempo.",
                    &[("f6", "h5", "green"), ("h5", "f4", "amber")],
                    "Outpost Maneuver",
                ),
                make_checkpoint(
                    study3_pgn,
                    48,
                    "After Bf2, strike the decisive square that forces the bishop trade and clears the d-file entry.",
                    &[],
                    "Nf4 forks the e2 rook and attacks White's structure, breaking the coordination around d2.",
                    &[("h5", "f4", "green"), ("f4", "e2", "red")],
                    "Fork & Entry",
                ),
            ],
        },
        MasterGameStudy {
            id: s("mg_central_bind_attack"),
            title: s("F-File Battering Ram & Sacrifice"),
            theme: s("Kingside Attack"),
            difficulty: s("Advanced"),
            focus_color: s("white"),
            white_label: s("Attacking Side (White)"),
            black_label: s("Defending Side (Black)"),
            result: s("1-0"),
            summary: s("Use a central space advantage to push the f-pawn forward, pry open the f7 weak spot, and sacrifice with tempo on the dark squares."),
            pgn: s(study4_pgn),
            start_ply: 28,
            checkpoints: vec![
                make_checkpoint(
                    study4_pgn,
                    29,
                    "Queenside trades are complete and the center is open. How do you immediately claim kingside space?",
                    &["e3e4"],
                    "f4 claims the e5 square and starts a direct advance against Black's castled king.",
                    &[("f2", "f4", "green"), ("f4", "f5", "blue")],
                    "Pawn Storm",
                ),
                make_checkpoint(
                    study4_pgn,
                    31,
                    "Black retreated the queen to e7. Continue driving the wedge toward the kingside shelter.",
                    &["d1d3"],
                    "f5 restricts Black's pieces and threatens to soften e6 and f7 with f6 or a future bishop lift.",
                    &[("f4", "f5", "green")],
                    "Space Wedge",
                ),
                make_checkpoint(
                    study4_pgn,
                    35,
                    "Black countered in the center with ...Re8. Bring your queen swiftly toward h7 and g6.",
                    &["c3h3"],
                    "Qh5 hits f7 directly and prepares a devastating rook swing along the third rank or fxg6.",
                    &[("d1", "h5", "green"), ("h5", "f7", "red")],
                    "Queen Activation",
                ),
                make_checkpoint(
                    study4_pgn,
                    37,
                    "Black played ...g6 trying to deflect the attack. Keep smashing the pawn shield!",
                    &[],
                    "fxg6 tears open the f-file completely, uncovering unstoppable threats on f7 and g6.",
                    &[("f5", "g6", "green"), ("f1", "f7", "red")],
                    "Shield Destruction",
                ),
            ],
        },
        MasterGameStudy {
            id: s("mg_sicilian_outpost"),
            title: s("Exploiting the c4 Outpost"),
            theme: s("Positional Counterplay"),
            difficulty: s("Intermediate"),
            focus_color: s("black"),
            white_label: s("Space Side (White)"),
            black_label: s("Dynamic Side (Black)"),
            result: s("0-1"),
            summary: s("Plant pieces on active dark squares, avoid passive retreats, and convert a dynamic central tactic when White gets greedy on the queenside."),
            pgn: s(study5_pgn),
            start_ply: 24,
            checkpoints: vec![
                make_checkpoint(
                    study5_pgn,
                    26,
                    "Black wants central queenside pressure and c4 control. Which move activates the queen and links the rooks?",
                    &[],
                    "Qc7 keeps eyes on the c-file, stops Bf4 annoyances, and connects the back rank.",
                    &[("d8", "c7", "green"), ("c7", "c4", "blue")],
                    "Coordination",
                ),
                make_checkpoint(
                    study5_pgn,
                    28,
                    "White guarded along the c-file with Rac1. How do you complete rook centralization?",
                    &["f8d8"],
                    "Rac8 fights directly for the half-open c-file, preparing ...Nc4.",
                    &[("a8", "c8", "green")],
                    "Open File",
                ),
                make_checkpoint(
                    study5_pgn,
                    32,
                    "White shifted the queen to f2. Claim the c4 outpost immediately!",
                    &[],
                    "Nc4 drives into White's queenside, hitting b2 and forcing the light-squared bishop off the board.",
                    &[("b6", "c4", "green"), ("c4", "b2", "amber")],
                    "Outpost",
                ),
                make_checkpoint(
                    study5_pgn,
                    42,
                    "White tried Nd5 attacking your queen and bishop. How do you win material cleanly?",
                    &[],
                    "Bxd5 removes the defender of the a5 knight; after exd5, Qxa5 pockets a clean piece.",
                    &[("e6", "d5", "green"), ("c7", "a5", "red")],
                    "Removing Defender",
                ),
            ],
        },
        MasterGameStudy {
            id: s("mg_exchange_tactic_mate"),
            title: s("Greek Gift Pattern & Tempo Hunt"),
            theme: s("Mating Attack"),
            difficulty: s("Foundational"),
            focus_color: s("white"),
            white_label: s("Attacking Side (White)"),
            black_label: s("Defending Side (Black)"),
            result: s("1-0"),
            summary: s("Punish the premature withdrawal of the defensive f6 knight with a sudden jump to g5, clearing the path for a decisive h7 mate."),
            pgn: s(study6_pgn),
            start_ply: 24,
            checkpoints: vec![
                make_checkpoint(
                    study6_pgn,
                    25,
                    "Black left the f6 defender on its post while developing passively. Activate your remaining rook immediately.",
                    &["f1e1"],
                    "Rae1 claims the central file before Black tries to regroup with ...Nd7 or ...e5.",
                    &[("a1", "e1", "green")],
                    "Rook Activation",
                ),
                make_checkpoint(
                    study6_pgn,
                    29,
                    "Black pulled the knight back to d7 leaving h7 light on defenders. Strike directly toward the king!",
                    &[],
                    "Ng5 leaps forward with threats against f7 and h7, inviting a fatal weakening move.",
                    &[("f3", "g5", "green"), ("g5", "h7", "red")],
                    "King Target",
                ),
                make_checkpoint(
                    study6_pgn,
                    31,
                    "Black nudged ...h6 to challenge the knight. Spot the quiet queen move that ignores the attack.",
                    &[],
                    "Qh5 piles onto h7 and f7 simultaneously; taking the knight runs straight into checkmate on h7.",
                    &[("d1", "h5", "green"), ("h5", "h7", "red")],
                    "Poisoned Piece",
                ),
            ],
        },
    ]
}

// scores candidate against master move and optional local stockfish evaluations
#[allow(clippy::too_many_arguments)]
pub fn score_candidate_move(
    checkpoint: &CandidateCheckpoint,
    played_uci: &str,
    played_san: &str,
    eval_before_cp: Option<i32>,
    eval_before_mate: Option<i32>,
    eval_after_cp: Option<i32>,
    eval_after_mate: Option<i32>,
    engine_best_uci: Option<&str>,
) -> CandidateScore {
    let is_white = parse_fen(&checkpoint.fen)
        .map(|p| p.turn() == shakmaty::Color::White)
        .unwrap_or(true);
    let is_master_move = played_uci == checkpoint.master_uci;
    let is_bonus_move = !is_master_move
        && checkpoint
            .bonus_ucis
            .iter()
            .any(|b| b == played_uci);

    let used_engine = (eval_before_cp.is_some() || eval_before_mate.is_some())
        && (eval_after_cp.is_some() || eval_after_mate.is_some());

    let win_loss_pct = if used_engine {
        let wb = mover_win_pct(eval_to_win_pct(eval_before_cp, eval_before_mate), is_white);
        let wa = mover_win_pct(eval_to_win_pct(eval_after_cp, eval_after_mate), is_white);
        (((wb - wa).max(0.0)) * 10.0).round() / 10.0
    } else {
        0.0
    };

    let points = if is_master_move {
        100
    } else if is_bonus_move {
        85
    } else if used_engine {
        if win_loss_pct <= 1.5 {
            90
        } else if win_loss_pct <= 4.0 {
            75
        } else if win_loss_pct <= 8.0 {
            55
        } else if win_loss_pct <= 15.0 {
            30
        } else {
            10
        }
    } else {
        25
    };

    let engine_best_san = engine_best_uci.and_then(|u| {
        let pos = parse_fen(&checkpoint.fen).ok()?;
        let mv = uci_to_move(&pos, u)?;
        Some(move_to_san(&pos, mv))
    });

    let feedback = if is_master_move {
        format!(
            "Exact game move ({})! {}",
            checkpoint.master_san, checkpoint.reveal_note
        )
    } else if is_bonus_move {
        format!(
            "Strong alternative ({}, 85 pts). The game continued {}. {}",
            played_san, checkpoint.master_san, checkpoint.reveal_note
        )
    } else if used_engine {
        format!(
            "You played {} ({} pts, {:.1}% win loss). Game move: {}. {}",
            played_san, points, win_loss_pct, checkpoint.master_san, checkpoint.reveal_note
        )
    } else {
        format!(
            "You played {} ({} pts, no engine running). Game move: {}. {}",
            played_san, points, checkpoint.master_san, checkpoint.reveal_note
        )
    };

    CandidateScore {
        checkpoint_ply: checkpoint.ply,
        played_uci: played_uci.to_string(),
        played_san: played_san.to_string(),
        master_uci: checkpoint.master_uci.clone(),
        master_san: checkpoint.master_san.clone(),
        is_master_move,
        is_bonus_move,
        points,
        win_loss_pct,
        engine_best_uci: engine_best_uci.map(ToString::to_string),
        engine_best_san,
        eval_after_cp,
        eval_after_mate,
        eval_before_cp,
        eval_before_mate,
        used_engine,
        feedback,
    }
}
