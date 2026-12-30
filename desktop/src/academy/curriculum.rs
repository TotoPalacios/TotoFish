use std::sync::OnceLock;

use crate::academy::models::{BoardAnnotation, CurriculumTier, Lesson, LessonStep, LessonStepKind};

fn ann(arrows: &[(&str, &str, &str)], highlights: &[(&str, &str)]) -> BoardAnnotation {
    BoardAnnotation {
        arrows: arrows
            .iter()
            .map(|(a, b, s)| ((*a).to_string(), (*b).to_string(), (*s).to_string()))
            .collect(),
        highlights: highlights
            .iter()
            .map(|(sq, s)| ((*sq).to_string(), (*s).to_string()))
            .collect(),
    }
}

fn s(v: &str) -> String {
    v.to_string()
}

fn sv(items: &[&str]) -> Vec<String> {
    items.iter().map(|v| (*v).to_string()).collect()
}

pub fn curriculum_lessons() -> &'static [Lesson] {
    static LESSONS: OnceLock<Vec<Lesson>> = OnceLock::new();
    LESSONS.get_or_init(build_lessons)
}

fn build_lessons() -> Vec<Lesson> {
    vec![
        // --- Tier 1: Foundations ---
        Lesson {
            id: s("f1_opening_principles"),
            tier: CurriculumTier::Foundations,
            order: 1,
            title: s("Opening Principles"),
            subtitle: s("Center control, piece development, and king safety"),
            theory_summary: s(
                "Good openings follow three priorities before launching an attack: claim central space \
                 with pawns, bring minor pieces off the back rank toward active squares, and castle early \
                 to shelter the king and connect the rooks.",
            ),
            takeaways: sv(&[
                "Fight for d4, d5, e4, and e5 with pawns and minor pieces.",
                "Develop knights and bishops before moving the queen repeatedly.",
                "Castle promptly so your king stays safe while rooks join the center.",
            ]),
            steps: vec![
                LessonStep {
                    id: s("f1_s1"),
                    title: s("Claiming the Center & Rapid Development"),
                    kind: LessonStepKind::Walkthrough,
                    fen: s("rnbqkbnr/pppppppp/8/8/8/8/PPPPPPPP/RNBQKBNR w KQkq - 0 1"),
                    side_to_play: s("white"),
                    commentary: s(
                        "Watch how White stakes a claim on d5 and f5 with 1. e4, develops the knight to its \
                         natural central square, prepares castling with Bc4, and secures the king with O-O.",
                    ),
                    walkthrough_uci: sv(&["e2e4", "e7e5", "g1f3", "b8c6", "f1c4", "f8c5", "e1g1"]),
                    prompt: None,
                    accepted_first_moves: vec![],
                    follow_up_pv: vec![],
                    hint: None,
                    solution_note: None,
                    annotation: ann(
                        &[("e2", "e4", "green"), ("g1", "f3", "blue")],
                        &[("d4", "amber"), ("e4", "green"), ("d5", "amber"), ("e5", "amber")],
                    ),
                },
                LessonStep {
                    id: s("f1_s2"),
                    title: s("Complete Development and Castle"),
                    kind: LessonStepKind::Exercise,
                    fen: s("r1bqk2r/pppp1ppp/2n2n2/2b1p3/2B1P3/5N2/PPPP1PPP/RNBQK2R w KQkq - 4 4"),
                    side_to_play: s("white"),
                    commentary: s(
                        "White's kingside pieces are ready. Bringing the king out of the center lets the \
                         h1 rook enter play on the e-file later.",
                    ),
                    walkthrough_uci: vec![],
                    prompt: Some(s("Select the move that secures your king and activates a rook.")),
                    accepted_first_moves: sv(&["e1g1"]),
                    follow_up_pv: sv(&["e1g1"]),
                    hint: Some(s("Castle kingside now before opening lines.")),
                    solution_note: Some(s("O-O shelters the king and prepares c3, d3, or Re1.")),
                    annotation: ann(&[], &[("g1", "green"), ("f1", "blue")]),
                },
            ],
        },
        Lesson {
            id: s("f2_piece_activity"),
            tier: CurriculumTier::Foundations,
            order: 2,
            title: s("Piece Activity & Worst Piece"),
            subtitle: s("Upgrading passive pieces before forcing play"),
            theory_summary: s(
                "When no immediate tactic exists, scan your army for the least active piece and chart \
                 a route to a better square. Central knights, open-file rooks, and unblocked bishops \
                 multiply your tactical options naturally.",
            ),
            takeaways: sv(&[
                "Identify your worst-placed piece whenever a position looks quiet.",
                "Knights gain huge value when routed toward central outposts.",
                "Avoid pushing flank pawns while key pieces remain undeveloped.",
            ]),
            steps: vec![
                LessonStep {
                    id: s("f2_s1"),
                    title: s("Routing the Knight to the Center"),
                    kind: LessonStepKind::Walkthrough,
                    fen: s("r1bq1rk1/ppp2ppp/2np1n2/2b1p3/2B1P3/2NP1N2/PPP2PPP/R1BQ1RK1 w - - 0 7"),
                    side_to_play: s("white"),
                    commentary: s(
                        "With the center closed temporarily, White improves piece harmony by bringing the \
                         bishop and preparing Be3 or Na4 to challenge the active dark-squared bishop.",
                    ),
                    walkthrough_uci: sv(&["c1e3", "c5b6", "c3d5", "f6d5", "c4d5"]),
                    prompt: None,
                    accepted_first_moves: vec![],
                    follow_up_pv: vec![],
                    hint: None,
                    solution_note: None,
                    annotation: ann(&[("c1", "e3", "green"), ("c3", "d5", "blue")], &[("d5", "amber")]),
                },
                LessonStep {
                    id: s("f2_s2"),
                    title: s("Activate the Back-Rank Rook"),
                    kind: LessonStepKind::Exercise,
                    fen: s("r2q1rk1/ppp2ppp/2n2n2/3pp3/1b2P3/2NP1N2/PPP2PPP/R1BQR1K1 w - - 0 8"),
                    side_to_play: s("white"),
                    commentary: s(
                        "Black has just castled and placed a bishop on b4. Notice White's queen bishop on c1 \
                         and the open lines toward d5 and e5.",
                    ),
                    walkthrough_uci: vec![],
                    prompt: Some(s("Play the active central capture that opens lines and keeps harmony.")),
                    accepted_first_moves: sv(&["e4d5", "c1d2"]),
                    follow_up_pv: sv(&["e4d5"]),
                    hint: Some(s("Challenge the d5 pawn directly with your e4 pawn.")),
                    solution_note: Some(s("exd5 opens the e-file for your rook on e1 and pressures e5.")),
                    annotation: ann(&[], &[("e1", "blue"), ("d5", "amber")]),
                },
            ],
        },
        Lesson {
            id: s("f3_endgame_basics"),
            tier: CurriculumTier::Foundations,
            order: 3,
            title: s("Endgame Fundamentals"),
            subtitle: s("King activation, opposition, and passed pawns"),
            theory_summary: s(
                "Once queens leave the board, the king shifts from a target into a fighting piece. \
                 Push the king ahead of passed pawns, seize opposition in king-and-pawn races, and \
                 always count tempos before trading into a pawn ending.",
            ),
            takeaways: sv(&[
                "Activate your king immediately as soon as mating threats disappear.",
                "A king standing ahead of its pawn wins far more endings than one hiding behind.",
                "Use the square rule to verify whether a lone king can catch a runner.",
            ]),
            steps: vec![
                LessonStep {
                    id: s("f3_s1"),
                    title: s("Leading With the King"),
                    kind: LessonStepKind::Walkthrough,
                    fen: s("4k3/8/8/3PK3/8/8/8/8 w - - 0 1"),
                    side_to_play: s("white"),
                    commentary: s(
                        "Pushing the pawn too early allows a blockade. Advancing the king first keeps \
                         control of the key squares ahead of the pawn.",
                    ),
                    walkthrough_uci: sv(&["e5e6", "e8d8", "d5d6", "d8e8", "d6d7", "e8d8", "e6d6"]),
                    prompt: None,
                    accepted_first_moves: vec![],
                    follow_up_pv: vec![],
                    hint: None,
                    solution_note: None,
                    annotation: ann(&[("e5", "e6", "green")], &[("d6", "amber"), ("e6", "green"), ("f6", "amber")]),
                },
                LessonStep {
                    id: s("f3_s2"),
                    title: s("Seize the Winning Key Square"),
                    kind: LessonStepKind::Exercise,
                    fen: s("4k3/8/8/4PK2/8/8/8/8 w - - 0 1"),
                    side_to_play: s("white"),
                    commentary: s(
                        "Avoid pushing e6+ blindly. Stepping directly opposite the black king keeps \
                         control of the promotion path.",
                    ),
                    walkthrough_uci: vec![],
                    prompt: Some(s("Find the king move that guarantees promotion.")),
                    accepted_first_moves: sv(&["f5e6", "f5f6"]),
                    follow_up_pv: sv(&["f5e6"]),
                    hint: Some(s("Take the opposition with your king on the 6th rank.")),
                    solution_note: Some(s("Ke6 takes direct opposition and secures the 7th rank key squares.")),
                    annotation: ann(&[], &[("e6", "green"), ("f6", "blue")]),
                },
            ],
        },
        // --- Tier 2: Strategic & Tactical Core ---
        Lesson {
            id: s("t1_prophylaxis"),
            tier: CurriculumTier::TacticalCore,
            order: 4,
            title: s("Prophylaxis"),
            subtitle: s("Neutralizing the opponent's plan before pushing your own"),
            theory_summary: s(
                "Strong players ask one question before every calm move: what does my opponent want \
                 if it were their turn? Quiet preventive moves like h3, a3, or King tucking erase \
                 counterplay before your attack lands.",
            ),
            takeaways: sv(&[
                "Pause and identify your opponent's best threat or pawn break each turn.",
                "Take away key jumps like ...Ng4 or ...Bg4 before committing central pieces.",
                "Prophylaxis is active when it preserves your own attacking initiative.",
            ]),
            steps: vec![
                LessonStep {
                    id: s("t1_s1"),
                    title: s("Denying the Pin Before Advancing"),
                    kind: LessonStepKind::Walkthrough,
                    fen: s("r1bq1rk1/pp2bppp/2n1pn2/3p4/2PP4/2N2N2/PP3PPP/R1BQKB1R w KQ - 0 7"),
                    side_to_play: s("white"),
                    commentary: s(
                        "Preventing ...Bg4 or ...Bb4 pins removes counterplay against White's d4 pawn. \
                         After securing the dark squares, White develops comfortably.",
                    ),
                    walkthrough_uci: sv(&["a2a3", "d5c4", "f1c4", "b7b6", "e1g1"]),
                    prompt: None,
                    accepted_first_moves: vec![],
                    follow_up_pv: vec![],
                    hint: None,
                    solution_note: None,
                    annotation: ann(&[("a2", "a3", "green")], &[("b4", "red")]),
                },
                LessonStep {
                    id: s("t1_s2"),
                    title: s("Stop the Back-Rank & Pin Threat"),
                    kind: LessonStepKind::Exercise,
                    fen: s("r1bq1rk1/pp3ppp/2n1pn2/2bp4/2P5/2N1PN2/PP2BPPP/R1BQ1RK1 w - - 2 9"),
                    side_to_play: s("white"),
                    commentary: s(
                        "Before committing pieces to a queenside expansion, check what square Black \
                         would love to use for the c8 bishop or knight.",
                    ),
                    walkthrough_uci: vec![],
                    prompt: Some(s("Play the prophylactic pawn push controlling g4, or improve your queenside space safely.")),
                    accepted_first_moves: sv(&["a2a3", "b2b3", "c4d5"]),
                    follow_up_pv: sv(&["a2a3"]),
                    hint: Some(s("Control b4 with a small pawn step to prepare b4 expansion.")),
                    solution_note: Some(s("a3 takes b4 away from Black's pieces and supports an eventual b4 advance.")),
                    annotation: ann(&[], &[("b4", "amber"), ("a3", "green")]),
                },
            ],
        },
        Lesson {
            id: s("t2_outposts_bishops"),
            tier: CurriculumTier::TacticalCore,
            order: 5,
            title: s("Outposts & Bishop Quality"),
            subtitle: s("Weak squares and good vs. bad bishops"),
            theory_summary: s(
                "A square that enemy pawns can never attack again becomes a permanent outpost. \
                 Knights thrive on protected outposts, while bishops lose strength when locked behind \
                 their own pawns of the same color.",
            ),
            takeaways: sv(&[
                "Fix opponent pawns on your bishop's color to restrict their scope.",
                "Place knights on central squares that cannot be kicked by pawns.",
                "Trade your bad bishop for an opponent's strong active minor piece.",
            ]),
            steps: vec![
                LessonStep {
                    id: s("t2_s1"),
                    title: s("Anchoring a Knight on d5"),
                    kind: LessonStepKind::Walkthrough,
                    fen: s("r1bq1rk1/pp2bppp/2np4/4p3/2P1P3/2N5/PP2BPPP/R1BQ1RK1 w - - 0 10"),
                    side_to_play: s("white"),
                    commentary: s(
                        "With Black's pawns committed to d6 and e5, the d5 square can never be challenged \
                         by an enemy pawn. Steering a knight into d5 dominates the entire board.",
                    ),
                    walkthrough_uci: sv(&["c3d5", "c8e6", "b2b3", "f7f5"]),
                    prompt: None,
                    accepted_first_moves: vec![],
                    follow_up_pv: vec![],
                    hint: None,
                    solution_note: None,
                    annotation: ann(&[("c3", "d5", "green")], &[("d5", "green"), ("e6", "amber")]),
                },
                LessonStep {
                    id: s("t2_s2"),
                    title: s("Occupy the Central Hole"),
                    kind: LessonStepKind::Exercise,
                    fen: s("r2q1rk1/pp2bppp/2npb3/4p3/4P3/2N2N2/PPP1BPPP/R2Q1RK1 w - - 2 10"),
                    side_to_play: s("white"),
                    commentary: s(
                        "Black's pawn structure left a permanent hole on d5. Jump into it immediately \
                         before Black prepares ...Nd4 or ...Be6 trading ideas.",
                    ),
                    walkthrough_uci: vec![],
                    prompt: Some(s("Plant the knight on the permanent outpost square.")),
                    accepted_first_moves: sv(&["c3d5"]),
                    follow_up_pv: sv(&["c3d5"]),
                    hint: Some(s("Which central square can no Black pawn ever attack?")),
                    solution_note: Some(s("Nd5 establishes a dominant outpost targeting b6, c7, e7, and f6.")),
                    annotation: ann(&[], &[("d5", "green")]),
                },
            ],
        },
        Lesson {
            id: s("t3_forcing_moves"),
            tier: CurriculumTier::TacticalCore,
            order: 6,
            title: s("Forcing Moves & Initiative"),
            subtitle: s("Calculating checks, captures, and direct threats first"),
            theory_summary: s(
                "Tactical precision starts with candidate ordering. Always inspect checks, captures, \
                 and sharp threats before considering quiet moves. Forcing moves narrow the opponent's \
                 replies and reveal decisive combinations.",
            ),
            takeaways: sv(&[
                "Check all legal checks, captures, and mating threats every turn.",
                "Calculate the opponent's most stubborn defense, not only the move you hope for.",
                "Stop calculating only when the position becomes quiet after all forcing lines.",
            ]),
            steps: vec![
                LessonStep {
                    id: s("t3_s1"),
                    title: s("Using Checks to Drive the Attack"),
                    kind: LessonStepKind::Walkthrough,
                    fen: s("r1b2rk1/ppp2ppp/2n5/2b1q3/8/3B4/PPP2PPP/R1BQR1K1 w - - 0 12"),
                    side_to_play: s("white"),
                    commentary: s(
                        "Before playing quietly, look at the e-file alignment! White wins the black queen \
                         on e5 by activating the e1 rook directly against the pinned queen.",
                    ),
                    walkthrough_uci: sv(&["e1e5", "c6e5"]),
                    prompt: None,
                    accepted_first_moves: vec![],
                    follow_up_pv: vec![],
                    hint: None,
                    solution_note: None,
                    annotation: ann(&[("e1", "e5", "green")], &[("e5", "red"), ("e8", "amber")]),
                },
                LessonStep {
                    id: s("t3_s2"),
                    title: s("Strike With a Check First"),
                    kind: LessonStepKind::Exercise,
                    fen: s("r1bqk2r/pppp1ppp/2n2n2/2b1p3/2B1P3/5N2/PPPP1PPP/RNBQK2R w KQkq - 4 4"),
                    side_to_play: s("white"),
                    commentary: s(
                        "Here O-O is the quiet choice, but checking the forcing candidate Bxf7+ illustrates \
                         how to evaluate whether a sacrifice holds up or merely drops material.",
                    ),
                    walkthrough_uci: vec![],
                    prompt: Some(s("Play the disciplined positional move (d3 or O-O) that keeps material and tempo.")),
                    accepted_first_moves: sv(&["e1g1", "d2d3", "c2c3"]),
                    follow_up_pv: sv(&["e1g1"]),
                    hint: Some(s("Avoid the unsound sacrifice on f7; secure the king or support the center.")),
                    solution_note: Some(s("Forcing moves must be checked for soundness; here O-O, d3, and c3 lead to a solid advantage.")),
                    annotation: ann(&[], &[("f7", "red"), ("g1", "green")]),
                },
            ],
        },
        // --- Tier 3: Pawn Structures ---
        Lesson {
            id: s("p1_iqp"),
            tier: CurriculumTier::PawnStructures,
            order: 7,
            title: s("Isolated Queen's Pawn (IQP)"),
            subtitle: s("Dynamic central play versus long-term blockade"),
            theory_summary: s(
                "An isolated pawn on d4 gives its owner open c- and e-files, active piece play, and \
                 outpost access on e5 and c5. The defender aims to trade minor pieces, blockade on d5, \
                 and convert the static weakness in an endgame.",
            ),
            takeaways: sv(&[
                "With the IQP: avoid unnecessary piece trades and prepare the d5 break.",
                "Against the IQP: blockade on d5 with a knight and trade pieces calmly.",
                "Watch rook lifts and kingside pressure generated by the open e-file.",
            ]),
            steps: vec![
                LessonStep {
                    id: s("p1_s1"),
                    title: s("Using the e5 Outpost & Open Files"),
                    kind: LessonStepKind::Walkthrough,
                    fen: s("r2q1rk1/pp1nbppp/4pn2/8/3P4/2NB1N2/PP3PPP/R2Q1RK1 w - - 0 12"),
                    side_to_play: s("white"),
                    commentary: s(
                        "White's d4 pawn controls e5 and c5. Rooks swing to e1 and c1 while the pieces \
                         press toward the kingside or prepare the liberating d4-d5 advance.",
                    ),
                    walkthrough_uci: sv(&["f1e1", "d7b6", "d3c2", "b6d5"]),
                    prompt: None,
                    accepted_first_moves: vec![],
                    follow_up_pv: vec![],
                    hint: None,
                    solution_note: None,
                    annotation: ann(&[("f1", "e1", "green"), ("d4", "d5", "amber")], &[("e5", "green"), ("d5", "red")]),
                },
                LessonStep {
                    id: s("p1_s2"),
                    title: s("Blockade the Isolated Pawn"),
                    kind: LessonStepKind::Exercise,
                    fen: s("r2q1rk1/pp1nbppp/4pn2/8/3P4/2NB1N2/PP3PPP/R2QR1K1 b - - 1 12"),
                    side_to_play: s("black"),
                    commentary: s(
                        "Playing against the IQP starts with controlling and occupying the square directly \
                         in front of the isolated pawn so White cannot push d5 freely.",
                    ),
                    walkthrough_uci: vec![],
                    prompt: Some(s("Select a move that prepares or starts the blockade of d5.")),
                    accepted_first_moves: sv(&["d7b6", "f6d5"]),
                    follow_up_pv: sv(&["d7b6"]),
                    hint: Some(s("Route the d7 knight toward the d5 blockading square via b6 or step directly onto d5.")),
                    solution_note: Some(s("...Nb6 heads cleanly to d5 (or ...Nd5 directly trades active pieces toward a favorable ending).")),
                    annotation: ann(&[], &[("d5", "green")]),
                },
            ],
        },
        Lesson {
            id: s("p2_hanging_pawns"),
            tier: CurriculumTier::PawnStructures,
            order: 8,
            title: s("Hanging Pawns & Central Tension"),
            subtitle: s("Balancing dynamic pawn duo pushes against structural pressure"),
            theory_summary: s(
                "A side-by-side duo on c4 and d4 controls four key ranks while guarding the center. \
                 Left intact, they restrict enemy pieces; attacked properly with ...Rc8 or ...e5, \
                 one pawn may be forced forward, creating weak squares behind it.",
            ),
            takeaways: sv(&[
                "Keep hanging pawns side by side until an advance clearly gains space or tactics.",
                "Pressure the duo from the front and flanks to force an unfavorable push.",
                "Pairs of pawns lose flexibility as soon as one advances past the other.",
            ]),
            steps: vec![
                LessonStep {
                    id: s("p2_s1"),
                    title: s("Maintaining the Dynamic Duo"),
                    kind: LessonStepKind::Walkthrough,
                    fen: s("r1bq1rk1/1p2bppp/p3pn2/8/2PP4/2N2N2/PP3PPP/R1BQR1K1 w - - 0 11"),
                    side_to_play: s("white"),
                    commentary: s(
                        "White backs up c4 and d4 with pieces instead of rushing c5 or d5 prematurely. \
                         Keeping tension gives White central flexibility and kingside attacking scope.",
                    ),
                    walkthrough_uci: sv(&["b2b3", "b7b6", "c1b2", "c8b7"]),
                    prompt: None,
                    accepted_first_moves: vec![],
                    follow_up_pv: vec![],
                    hint: None,
                    solution_note: None,
                    annotation: ann(&[("c4", "c5", "amber"), ("d4", "d5", "amber")], &[("c4", "green"), ("d4", "green")]),
                },
                LessonStep {
                    id: s("p2_s2"),
                    title: s("Pressure the Center With Development"),
                    kind: LessonStepKind::Exercise,
                    fen: s("r2q1rk1/1b2bppp/p3pn2/8/2PP4/1PN2N2/P4PPP/R1BQR1K1 b - - 0 12"),
                    side_to_play: s("black"),
                    commentary: s(
                        "Black wants to target the c4 and d4 duo along the c-file and the long diagonal.",
                    ),
                    walkthrough_uci: vec![],
                    prompt: Some(s("Bring a heavy piece into the battle against the hanging pawns.")),
                    accepted_first_moves: sv(&["a8c8", "f8e8", "d8c7"]),
                    follow_up_pv: sv(&["a8c8"]),
                    hint: Some(s("Put a rook on the half-open c-file facing White's c4 pawn.")),
                    solution_note: Some(s("...Rc8 or ...Qc7 targets c4 directly and invites White to make a structural concession.")),
                    annotation: ann(&[], &[("c8", "green"), ("c4", "red")]),
                },
            ],
        },
        Lesson {
            id: s("p3_majorities_skeletons"),
            tier: CurriculumTier::PawnStructures,
            order: 9,
            title: s("Pawn Majorities & Core Skeletons"),
            subtitle: s("Converting 1.e4 and 1.d4 structural imbalances"),
            theory_summary: s(
                "A pawn majority means having more pawns on one wing than the opponent. In open \
                 centers, the side with a queenside majority often converts it into a distant passed \
                 pawn in the endgame, while the opponent attacks on the kingside during the middlegame.",
            ),
            takeaways: sv(&[
                "Start advancing your majority with the unopposed candidate pawn first.",
                "In 1.e4 e5 skeletons, control d4 and use f4 or d4 breaks.",
                "In 1.d4 d5 skeletons, plan around the c5 break for Black and e4 or b4 for White.",
            ]),
            steps: vec![
                LessonStep {
                    id: s("p3_s1"),
                    title: s("Mobilizing the Queenside Majority"),
                    kind: LessonStepKind::Walkthrough,
                    fen: s("4k3/pp3ppp/8/8/2P5/1P3P2/P5PP/4K3 w - - 0 1"),
                    side_to_play: s("white"),
                    commentary: s(
                        "White holds a 3-vs-2 queenside majority. Advancing with the king and pushing c5 \
                         creates a dangerous outside passed pawn that ties down Black's king.",
                    ),
                    walkthrough_uci: sv(&["e1d2", "f7f6", "d2d3", "g7g6", "b3b4", "h7h6", "c4c5"]),
                    prompt: None,
                    accepted_first_moves: vec![],
                    follow_up_pv: vec![],
                    hint: None,
                    solution_note: None,
                    annotation: ann(&[("c4", "c5", "green"), ("b3", "b4", "blue")], &[("a2", "amber"), ("b3", "amber"), ("c4", "amber")]),
                },
                LessonStep {
                    id: s("p3_s2"),
                    title: s("Push the Candidate Pawn"),
                    kind: LessonStepKind::Exercise,
                    fen: s("4k3/pp3ppp/8/8/1PP5/5P2/P5PP/4K3 w - - 0 1"),
                    side_to_play: s("white"),
                    commentary: s(
                        "With Black's pawns stuck on a7 and b7, advance the pawn that has no direct \
                         blocker on its file.",
                    ),
                    walkthrough_uci: vec![],
                    prompt: Some(s("Start creating a passed pawn on the queenside.")),
                    accepted_first_moves: sv(&["c4c5", "e1d2", "a2a4"]),
                    follow_up_pv: sv(&["c4c5"]),
                    hint: Some(s("The c-pawn has no opponent pawn on the c-file.")),
                    solution_note: Some(s("c5 locks space and prepares b5/a4 to break through with a passed pawn.")),
                    annotation: ann(&[], &[("c5", "green")]),
                },
            ],
        },
        // --- Tier 4: Tournament Mastery ---
        Lesson {
            id: s("m1_minority_attack"),
            tier: CurriculumTier::TournamentMastery,
            order: 10,
            title: s("The Minority Attack"),
            subtitle: s("Undermining pawn chains on the queenside"),
            theory_summary: s(
                "When you have fewer pawns on a wing (such as a2 and b2 vs. a7, b7, c6), pushing b4-b5 \
                 forces a structural fracture. Either Black plays ...cxb5 (leaving d5 weak) or lets \
                 White trade bxc6 (leaving a backward pawn on the c-file).",
            ),
            takeaways: sv(&[
                "Support b4-b5 with rooks on b1 and c1 and a well-placed bishop or queen.",
                "After bxc6, target the newly isolated or backward pawn on c6.",
                "Watch for Black's counterplay on the kingside before rushing b5.",
            ]),
            steps: vec![
                LessonStep {
                    id: s("m1_s1"),
                    title: s("Executing b4-b5 Against c6"),
                    kind: LessonStepKind::Walkthrough,
                    fen: s("r2q1rk1/pp2bppp/2p1pn2/3p2B1/3P4/2N1PN2/PP3PPP/R2Q1RK1 w - - 0 11"),
                    side_to_play: s("white"),
                    commentary: s(
                        "This classic Exchange pawn structure calls for a queenside minority attack. \
                         Rooks line up on b1 and c1 before b4-b5 cracks Black's c6 base.",
                    ),
                    walkthrough_uci: sv(&["a1b1", "a7a5", "a2a3", "h7h6", "g5h4", "f6e4"]),
                    prompt: None,
                    accepted_first_moves: vec![],
                    follow_up_pv: vec![],
                    hint: None,
                    solution_note: None,
                    annotation: ann(&[("a2", "b4", "amber"), ("b4", "b5", "green")], &[("c6", "red")]),
                },
                LessonStep {
                    id: s("m1_s2"),
                    title: s("Prepare the b5 Pawn Break"),
                    kind: LessonStepKind::Exercise,
                    fen: s("r2q1rk1/1p2bppp/p1p1pn2/3p4/1P1P4/P1N1PN2/2Q2PPP/1R3RK1 w - - 0 14"),
                    side_to_play: s("white"),
                    commentary: s(
                        "White's rook stands on b1 behind b4, and the a3 pawn guards b4. Check whether \
                         b5 strikes cleanly now or if Na4-c5 boosts the squeeze first.",
                    ),
                    walkthrough_uci: vec![],
                    prompt: Some(s("Play the active queenside move (a4 or Na4) to keep pressure high.")),
                    accepted_first_moves: sv(&["a3a4", "c3a4", "f3e5"]),
                    follow_up_pv: sv(&["a3a4"]),
                    hint: Some(s("Support b5 with a4, or route the knight to c5 via a4.")),
                    solution_note: Some(s("a4 secures b5 firmly, and Na4-c5 puts immediate pressure on b7 and c6.")),
                    annotation: ann(&[], &[("a4", "green"), ("c5", "blue"), ("c6", "red")]),
                },
            ],
        },
        Lesson {
            id: s("m2_converting_advantages"),
            tier: CurriculumTier::TournamentMastery,
            order: 11,
            title: s("Converting Advantages"),
            subtitle: s("Simplification, restraint, and denying counterplay"),
            theory_summary: s(
                "Winning a won game is mostly about eliminating risk. When up material, trade queens \
                 and active enemy pieces, keep your king sheltered, improve your worst piece, and \
                 never let impatience spark a tactical miracle.",
            ),
            takeaways: sv(&[
                "Trade down active pieces when up material, not necessarily pawns.",
                "Eliminate your opponent's lone counterplay threat before pushing pawns.",
                "Do not rush; calm restraint turns +2.0 into a clean resignation.",
            ]),
            steps: vec![
                LessonStep {
                    id: s("m2_s1"),
                    title: s("Trading Into a Cleanly Won Ending"),
                    kind: LessonStepKind::Walkthrough,
                    fen: s("4r1k1/pp3ppp/8/3q4/3Q4/5N2/PP3PPP/4R1K1 w - - 0 24"),
                    side_to_play: s("white"),
                    commentary: s(
                        "When White offers a queen trade here, Black's back-rank weakness turns into an \
                         immediate tactical clamp because 24... Rxe1+ fails if White covers e1.",
                    ),
                    walkthrough_uci: sv(&["e1e8"]),
                    prompt: None,
                    accepted_first_moves: vec![],
                    follow_up_pv: vec![],
                    hint: None,
                    solution_note: None,
                    annotation: ann(&[("e1", "e8", "green")], &[("e8", "red"), ("g8", "amber")]),
                },
                LessonStep {
                    id: s("m2_s2"),
                    title: s("Close Out the Game Decisively"),
                    kind: LessonStepKind::Exercise,
                    fen: s("3r2k1/pp3ppp/8/3q4/3Q4/5N2/PP3PPP/3RR1K1 w - - 0 24"),
                    side_to_play: s("white"),
                    commentary: s(
                        "White is already up a knight and Black has a weak back rank. Choose the move \
                         that forces mass simplification or wins the queen immediately.",
                    ),
                    walkthrough_uci: vec![],
                    prompt: Some(s("Find the forcing queen trade or deflection move.")),
                    accepted_first_moves: sv(&["d4d5", "e1e8"]),
                    follow_up_pv: sv(&["d4d5"]),
                    hint: Some(s("Capture the queen on d5 or invade on e8.")),
                    solution_note: Some(s("Qxd5 wins decisively because after Rxd5, Re8# is mate.")),
                    annotation: ann(&[], &[("d5", "green"), ("e8", "red")]),
                },
            ],
        },
        Lesson {
            id: s("m3_active_defense"),
            tier: CurriculumTier::TournamentMastery,
            order: 12,
            title: s("Active Defense & Counterplay"),
            subtitle: s("Holding tough positions with activity rather than passivity"),
            theory_summary: s(
                "Passive defense invites gradual collapse. In inferior endgames or cramped middlegames, \
                 prioritize rook activity, trade off the attacker's strongest pawn or piece, and look \
                 for tactical resources like perpetual checks or drawing fortresses.",
            ),
            takeaways: sv(&[
                "Keep rooks active behind pawns or attacking targets from the side.",
                "One active pawn break often breaks a suffocating bind.",
                "Aim for theoretical drawing structures (such as Philidor or opposite-color bishops).",
            ]),
            steps: vec![
                LessonStep {
                    id: s("m3_s1"),
                    title: s("Cutting Off the Enemy King on the 6th Rank"),
                    kind: LessonStepKind::Walkthrough,
                    fen: s("8/4k3/8/4K3/4P3/8/r7/5R2 b - - 0 1"),
                    side_to_play: s("black"),
                    commentary: s(
                        "Instead of hugging the back rank passively, Black's rook leaps to the 6th rank \
                         to keep White's king out. The instant White pushes e5, Black drops behind for checks.",
                    ),
                    walkthrough_uci: sv(&["a2a6", "e5d5", "e7d7", "e4e5", "a6a5", "d5e4", "d7e6"]),
                    prompt: None,
                    accepted_first_moves: vec![],
                    follow_up_pv: vec![],
                    hint: None,
                    solution_note: None,
                    annotation: ann(&[("a2", "a6", "green")], &[("a6", "green"), ("f6", "amber")]),
                },
                LessonStep {
                    id: s("m3_s2"),
                    title: s("Establish the Active Defensive Rank"),
                    kind: LessonStepKind::Exercise,
                    fen: s("8/4k3/8/4K3/4P3/8/r7/3R4 b - - 0 1"),
                    side_to_play: s("black"),
                    commentary: s(
                        "White threatens to advance further. Prevent White's king from infiltrating \
                         the 6th rank right now.",
                    ),
                    walkthrough_uci: vec![],
                    prompt: Some(s("Play the textbook defensive rook move.")),
                    accepted_first_moves: sv(&["a2a6", "a2a5"]),
                    follow_up_pv: sv(&["a2a6"]),
                    hint: Some(s("Place your rook on the 6th rank to block the king.")),
                    solution_note: Some(s("...Ra6 sets up the classic third-rank (Black's sixth) barrier.")),
                    annotation: ann(&[], &[("a6", "green")]),
                },
            ],
        },
    ]
}
