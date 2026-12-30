use std::collections::HashMap;
use std::sync::OnceLock;

use anyhow::Result;
use shakmaty::{CastlingMode, Position};

use crate::academy::models::{OpeningCourse, OpeningLineNode, OpeningSrsState};
use crate::analysis::repertoire::{compute_repertoire_srs, import_repertoire_pgn};
use crate::chess_util::{move_to_san, parse_fen, pos_to_fen, uci_to_move};
use crate::config::STARTING_FEN;
use crate::db::store::{utc_now_iso, Store};

fn build_line_nodes(
    course_id: &str,
    line_name: &str,
    user_color: &str,
    moves_and_notes: &[(&str, &str, &[(&str, &str, &str)], &[(&str, &str)])],
) -> Vec<OpeningLineNode> {
    let mut pos = parse_fen(STARTING_FEN).expect("valid start fen");
    let mut out = Vec::new();
    for (idx, &(uci, note, arrows, highlights)) in moves_and_notes.iter().enumerate() {
        let Some(mv) = uci_to_move(&pos, uci) else {
            panic!("illegal move {} in opening course {} ({})", uci, course_id, line_name);
        };
        let is_white_turn = pos.turn() == shakmaty::Color::White;
        let is_user_move = (user_color == "white" && is_white_turn)
            || (user_color == "black" && !is_white_turn);
        let fen = pos_to_fen(&pos);
        let san = move_to_san(&pos, mv);
        let canon = mv.to_uci(CastlingMode::Standard).to_string();
        pos.play_unchecked(mv);
        let next_fen = pos_to_fen(&pos);
        out.push(OpeningLineNode {
            key: format!("{}:{}:{}", course_id, line_name.to_ascii_lowercase().replace(' ', "_"), idx + 1),
            line_name: line_name.to_string(),
            fen,
            move_uci: canon,
            move_san: san,
            next_fen,
            strategic_idea: note.to_string(),
            plan_arrows: arrows
                .iter()
                .map(|(a, b, s)| ((*a).to_string(), (*b).to_string(), (*s).to_string()))
                .collect(),
            plan_highlights: highlights
                .iter()
                .map(|(sq, s)| ((*sq).to_string(), (*s).to_string()))
                .collect(),
            depth_ply: idx + 1,
            is_user_move,
        });
    }
    out
}

pub fn builtin_opening_courses() -> &'static [OpeningCourse] {
    static COURSES: OnceLock<Vec<OpeningCourse>> = OnceLock::new();
    COURSES.get_or_init(build_courses)
}

fn build_courses() -> Vec<OpeningCourse> {
    // 1. Caro-Kann Defense (Black)
    let mut ck_nodes = Vec::new();
    ck_nodes.extend(build_line_nodes(
        "caro_kann",
        "Advance Variation",
        "black",
        &[
            ("e2e4", "White stakes an early central claim.", &[], &[]),
            ("c7c6", "Prepares ...d5 supported by a pawn so Black keeps a solid light-square center.", &[("c6", "d5", "green")], &[("d5", "amber")]),
            ("d2d4", "White builds a broad two-pawn center.", &[], &[]),
            ("d7d5", "Challenges White's e4 pawn right away.", &[("d5", "e4", "blue")], &[]),
            ("e4e5", "Locks the center and grabs kingside space, handing Black clear targets on d4 and c-file breaks.", &[], &[("d4", "amber")]),
            ("c8f5", "Brings the light-squared bishop outside the pawn chain before playing ...e6.", &[("c8", "f5", "green")], &[("f5", "green")]),
            ("g1f3", "White develops solidly toward kingside castling.", &[], &[]),
            ("e7e6", "Builds a resilient triangle pawn structure and opens the dark-squared bishop.", &[], &[("c6", "green"), ("d5", "green"), ("e6", "green")]),
            ("f1e2", "Prepares castling while neutralizing ...Bb4.", &[], &[]),
            ("c6c5", "The signature pawn break against White's d4 base.", &[("c6", "c5", "green"), ("c5", "d4", "red")], &[]),
        ],
    ));
    ck_nodes.extend(build_line_nodes(
        "caro_kann",
        "Classical Variation",
        "black",
        &[
            ("e2e4", "White occupies the center.", &[], &[]),
            ("c7c6", "Prepares the d5 counter.", &[], &[]),
            ("d2d4", "White seizes full center space.", &[], &[]),
            ("d7d5", "Directly questions e4.", &[], &[]),
            ("b1c3", "Defends e4 with piece development.", &[], &[]),
            ("d5e4", "Clarifies central tension so the bishop can exit to f5.", &[], &[]),
            ("c3e4", "White centralizes the knight with active scope.", &[], &[]),
            ("c8f5", "Develops the problem bishop with tempo on the e4 knight.", &[("c8", "f5", "green")], &[]),
            ("e4g3", "Chases the bishop while preparing h4.", &[], &[]),
            ("f5g6", "Tucks the bishop safely on the h7-b1 diagonal while eyeing e4 and d3.", &[], &[("g6", "green")]),
        ],
    ));
    ck_nodes.extend(build_line_nodes(
        "caro_kann",
        "Exchange Variation",
        "black",
        &[
            ("e2e4", "White opens the king pawn.", &[], &[]),
            ("c7c6", "Solid Caro-Kann start.", &[], &[]),
            ("d2d4", "Classic central build.", &[], &[]),
            ("d7d5", "Challenges the center.", &[], &[]),
            ("e4d5", "Clarifies pawns into a Carlsbad-style half-open structure.", &[], &[]),
            ("c6d5", "Opens the c-file for Black's rook and clears c6 for the knight.", &[("c6", "c8", "blue")], &[("c6", "amber")]),
            ("f1d3", "Controls e4 and targets h7.", &[], &[]),
            ("b8c6", "Pressures d4 immediately and develops naturally.", &[("c6", "d4", "red")], &[]),
            ("c2c3", "Overprotects d4 firmly.", &[], &[]),
            ("g8f6", "Flexible development before ...Bg4 or ...e6.", &[], &[]),
        ],
    ));

    // 2. 1.e4 Italian & Open Center System (White)
    let mut it_nodes = Vec::new();
    it_nodes.extend(build_line_nodes(
        "e4_italian",
        "Giuoco Pianissimo",
        "white",
        &[
            ("e2e4", "Claims central space and opens diagonals for queen and bishop.", &[("e2", "e4", "green")], &[]),
            ("e7e5", "Black mirrors the central claim.", &[], &[]),
            ("g1f3", "Attacks e5 and prepares kingside castling.", &[], &[]),
            ("b8c6", "Protects e5 cleanly.", &[], &[]),
            ("f1c4", "Aims directly at f7 and fights for d5.", &[("c4", "f7", "amber")], &[]),
            ("f8c5", "Black mirrors active bishop placement.", &[], &[]),
            ("c2c3", "Prepares d4 and gives the bishop a retreat on c2 if challenged.", &[("c3", "d4", "green")], &[]),
            ("g8f6", "Pressures e4 with development.", &[], &[]),
            ("d2d3", "Builds a rock-solid pawn chain while planning Nbd2-f1-g3.", &[], &[("d3", "green"), ("e4", "green")]),
            ("d7d6", "Reinforces e5 and frees the c8 bishop.", &[], &[]),
            ("e1g1", "Secures the king and prepares Re1.", &[], &[("g1", "green")]),
        ],
    ));
    it_nodes.extend(build_line_nodes(
        "e4_italian",
        "Two Knights Pressure",
        "white",
        &[
            ("e2e4", "Central opening move.", &[], &[]),
            ("e7e5", "Classical reply.", &[], &[]),
            ("g1f3", "Develops with tempo on e5.", &[], &[]),
            ("b8c6", "Defends e5.", &[], &[]),
            ("f1c4", "Targets f7.", &[], &[]),
            ("g8f6", "Counterattacks e4 directly.", &[], &[]),
            ("d2d3", "Maintains the center calmly without allowing wild tactics on d5.", &[("d2", "d3", "green")], &[]),
            ("f8c5", "Transposes back into harmonious Italian structures.", &[], &[]),
            ("e1g1", "Secures king safety before launching central play with c3 or Re1.", &[], &[]),
        ],
    ));

    // 3. 1.e4 Sicilian Counterattack (Black)
    let mut sic_nodes = Vec::new();
    sic_nodes.extend(build_line_nodes(
        "e4_sicilian",
        "Open Sicilian Structure",
        "black",
        &[
            ("e2e4", "White stakes central space.", &[], &[]),
            ("c7c5", "Asymmetrically fights for d4 so Black can later gain an extra central pawn.", &[("c5", "d4", "green")], &[]),
            ("g1f3", "Prepares the d4 central break.", &[], &[]),
            ("d7d6", "Prevents e5 jumps and prepares ...Nf6.", &[], &[("e5", "amber")]),
            ("d2d4", "White opens the position early.", &[], &[]),
            ("c5d4", "Trades a flank c-pawn for White's central d-pawn, creating the half-open c-file.", &[("d4", "c3", "blue")], &[]),
            ("f3d4", "Centralizes the knight.", &[], &[]),
            ("g8f6", "Attacks e4 right away with development.", &[("f6", "e4", "green")], &[]),
            ("b1c3", "Defends e4 naturally.", &[], &[]),
            ("a7a6", "Flexible waiting move curbing Nb5 and Bb5 while preparing ...e5 or ...e6 and ...b5.", &[], &[("b5", "amber")]),
        ],
    ));
    sic_nodes.extend(build_line_nodes(
        "e4_sicilian",
        "Anti-Sicilian Alapin",
        "black",
        &[
            ("e2e4", "White plays e4.", &[], &[]),
            ("c7c5", "Sicilian counter.", &[], &[]),
            ("c2c3", "Prepares a strong d4 pawn duo.", &[], &[]),
            ("g8f6", "Immediately attacks e4, discouraging a smooth d4 build.", &[("f6", "e4", "green")], &[]),
            ("e4e5", "White pushes ahead to gain tempo.", &[], &[]),
            ("f6d5", "Lands the knight centrally eyeing c3 and e3.", &[("d5", "c3", "blue")], &[("d5", "green")]),
            ("d2d4", "White builds the center.", &[], &[]),
            ("c5d4", "Clears the c-file and prevents White from keeping a locked duo.", &[], &[]),
        ],
    ));

    // 4. 1.d4 Queen's Gambit System (White)
    let mut qg_nodes = Vec::new();
    qg_nodes.extend(build_line_nodes(
        "d4_qg",
        "QGD Exchange Minority Attack",
        "white",
        &[
            ("d2d4", "Claims d4 while keeping the pawn protected by the queen.", &[("d2", "d4", "green")], &[]),
            ("d7d5", "Black anchors a central pawn on d5.", &[], &[]),
            ("c2c4", "Questions d5 with a flank pawn to win central majority.", &[("c4", "d5", "amber")], &[]),
            ("e7e6", "Solid defense maintaining the d5 anchor.", &[], &[]),
            ("b1c3", "Adds piece pressure against d5.", &[], &[]),
            ("g8f6", "Develops toward castling.", &[], &[]),
            ("c4d5", "Locks in the Carlsbad structure where White runs the queenside minority attack.", &[], &[("c6", "amber"), ("d5", "amber")]),
            ("e6d5", "Recaptures symmetrically and opens the c8 bishop.", &[], &[]),
            ("c1g5", "Pins the f6 knight and prepares e3, Qc2, and Bd3.", &[("g5", "f6", "green")], &[]),
        ],
    ));
    qg_nodes.extend(build_line_nodes(
        "d4_qg",
        "Slav Solid Center",
        "white",
        &[
            ("d2d4", "Opens the queen pawn.", &[], &[]),
            ("d7d5", "Classical response.", &[], &[]),
            ("c2c4", "Offers the gambit pawn.", &[], &[]),
            ("c7c6", "Supports d5 without blocking the c8 bishop.", &[], &[]),
            ("g1f3", "Keeps tension while preventing ...e5.", &[], &[]),
            ("g8f6", "Standard development.", &[], &[]),
            ("b1c3", "Pressures d5 strongly and prepares e3 or cxd5.", &[], &[]),
        ],
    ));

    // 5. 1.d4 Flexible Indian Setup (Black)
    let mut ind_nodes = Vec::new();
    ind_nodes.extend(build_line_nodes(
        "d4_indian",
        "Nimzo Dark-Square Control",
        "black",
        &[
            ("d2d4", "White opens on d4.", &[], &[]),
            ("g8f6", "Controls e4 flexibly without committing the d-pawn early.", &[("f6", "e4", "green")], &[]),
            ("c2c4", "White expands on the queenside.", &[], &[]),
            ("e7e6", "Opens the dark-squared bishop and reinforces f5/d5.", &[], &[]),
            ("b1c3", "White aims to build e4.", &[], &[]),
            ("f8b4", "Pins the c3 knight to clamp down directly on the e4 square.", &[("b4", "e1", "green"), ("b4", "c3", "red")], &[("e4", "amber")]),
            ("e2e3", "Solidly defends c4 and prepares Nge2 or Nf3.", &[], &[]),
            ("e8g8", "Completes king safety rapidly while keeping central breaks (...c5, ...d5) flexible.", &[("c7", "c5", "amber")], &[("g8", "green")]),
        ],
    ));
    ind_nodes.extend(build_line_nodes(
        "d4_indian",
        "Queen's Indian Fianchetto",
        "black",
        &[
            ("d2d4", "Queen pawn opening.", &[], &[]),
            ("g8f6", "Prevents immediate e4.", &[], &[]),
            ("c2c4", "Queenside expansion.", &[], &[]),
            ("e7e6", "Flexible dark-square setup.", &[], &[]),
            ("g1f3", "Avoids the Nimzo pin on c3.", &[], &[]),
            ("b7b6", "Fianchettoes the bishop to dominate the h1-a8 diagonal and guard e4.", &[("b7", "e4", "green")], &[("b7", "green"), ("e4", "amber")]),
            ("g2g3", "White answers with a fianchetto battle on the long diagonal.", &[], &[]),
            ("c8b7", "Seizes the diagonal cleanly before ...Be7 and ...O-O.", &[], &[]),
        ],
    ));

    vec![
        OpeningCourse {
            id: s("caro_kann"),
            name: s("Caro-Kann Defense"),
            color: s("black"),
            summary: s("Solid pawn-chain defense featuring outside bishop development and timely ...c5 breaks."),
            root_fen: STARTING_FEN.to_string(),
            is_custom: false,
            custom_rep_id: None,
            nodes: ck_nodes,
        },
        OpeningCourse {
            id: s("e4_italian"),
            name: s("1.e4 Italian & Open Center"),
            color: s("white"),
            summary: s("Classical development targeting f7, central harmony with c3-d3, and safe castling."),
            root_fen: STARTING_FEN.to_string(),
            is_custom: false,
            custom_rep_id: None,
            nodes: it_nodes,
        },
        OpeningCourse {
            id: s("e4_sicilian"),
            name: s("1.e4 Sicilian Counterattack"),
            color: s("black"),
            summary: s("Asymmetric fight for d4 yielding active piece play and the half-open c-file."),
            root_fen: STARTING_FEN.to_string(),
            is_custom: false,
            custom_rep_id: None,
            nodes: sic_nodes,
        },
        OpeningCourse {
            id: s("d4_qg"),
            name: s("1.d4 Queen's Gambit System"),
            color: s("white"),
            summary: s("Structured central pressure transitioning cleanly into minority-attack middlegames."),
            root_fen: STARTING_FEN.to_string(),
            is_custom: false,
            custom_rep_id: None,
            nodes: qg_nodes,
        },
        OpeningCourse {
            id: s("d4_indian"),
            name: s("1.d4 Flexible Indian Setup"),
            color: s("black"),
            summary: s("Dynamic piece control over e4 using pins, fianchettos, and delayed pawn breaks."),
            root_fen: STARTING_FEN.to_string(),
            is_custom: false,
            custom_rep_id: None,
            nodes: ind_nodes,
        },
    ]
}

fn s(v: &str) -> String {
    v.to_string()
}

pub fn user_nodes(course: &OpeningCourse) -> Vec<&OpeningLineNode> {
    course.nodes.iter().filter(|n| n.is_user_move).collect()
}

pub fn due_nodes_for_course<'a>(
    course: &'a OpeningCourse,
    srs_map: &HashMap<String, OpeningSrsState>,
) -> Vec<&'a OpeningLineNode> {
    let now = utc_now_iso();
    course
        .nodes
        .iter()
        .filter(|n| n.is_user_move)
        .filter(|n| match srs_map.get(&n.key) {
            None => true,
            Some(st) => st
                .due_at
                .as_deref()
                .map(|d| d <= now.as_str())
                .unwrap_or(true),
        })
        .collect()
}

pub fn course_mastery_pct(
    course: &OpeningCourse,
    srs_map: &HashMap<String, OpeningSrsState>,
) -> f64 {
    let total = user_nodes(course).len();
    if total == 0 {
        return 0.0;
    }
    let mastered = user_nodes(course)
        .into_iter()
        .filter(|n| {
            srs_map
                .get(&n.key)
                .map(|st| st.reps >= 1 && st.interval_days >= 1.0)
                .unwrap_or(false)
        })
        .count();
    ((mastered as f64 / total as f64) * 1000.0).round() / 10.0
}

pub fn schedule_opening_node(
    store: &Store,
    course_id: &str,
    node_key: &str,
    prev: Option<&OpeningSrsState>,
    rating: u8,
) -> Result<OpeningSrsState> {
    let (reps, iv, ef, lapses) = match prev {
        Some(p) => (p.reps, p.interval_days, p.ease_factor, p.lapses),
        None => (0, 0.0, 2.5, 0),
    };
    let upd = compute_repertoire_srs(reps, iv, ef, lapses, rating, None);
    let state = OpeningSrsState {
        course_id: course_id.to_string(),
        node_key: node_key.to_string(),
        reps: upd.reps,
        interval_days: upd.interval_days,
        ease_factor: upd.ease_factor,
        lapses: upd.lapses,
        due_at: Some(upd.due_at),
        last_reviewed_at: Some(utc_now_iso()),
    };
    store.upsert_opening_srs(&state)?;
    Ok(state)
}

pub fn import_custom_opening_pgn(
    store: &Store,
    name: &str,
    color: &str,
    pgn: &str,
) -> Result<OpeningCourse> {
    let rep = store.create_repertoire(name.trim(), color, STARTING_FEN)?;
    let _ = import_repertoire_pgn(store, rep.id, pgn)?;
    course_from_custom_rep(store, rep.id)
        .ok_or_else(|| anyhow::anyhow!("No playable moves found in imported PGN."))
}

pub fn course_from_custom_rep(store: &Store, rep_id: i64) -> Option<OpeningCourse> {
    let rep = store.get_repertoire(rep_id).ok().flatten()?;
    let db_nodes = store.list_repertoire_nodes(rep_id, None).ok()?;
    let nodes: Vec<OpeningLineNode> = db_nodes
        .into_iter()
        .enumerate()
        .map(|(i, n)| {
            let is_white_turn = n.fen.split_whitespace().nth(1) != Some("b");
            let is_user_move = (rep.color == "white" && is_white_turn)
                || (rep.color == "black" && !is_white_turn);
            let idea = if n.comment.trim().is_empty() {
                "Custom repertoire move imported from PGN.".to_string()
            } else {
                n.comment.clone()
            };
            OpeningLineNode {
                key: format!("rep:{}:{}", rep.id, n.id),
                line_name: "Custom Line".to_string(),
                fen: n.fen,
                move_uci: n.move_uci,
                move_san: n.move_san,
                next_fen: n.next_fen,
                strategic_idea: idea,
                plan_arrows: vec![],
                plan_highlights: vec![],
                depth_ply: i + 1,
                is_user_move,
            }
        })
        .collect();
    if nodes.is_empty() {
        return None;
    }
    Some(OpeningCourse {
        id: format!("custom_{}", rep.id),
        name: rep.name,
        color: rep.color,
        summary: "Custom imported PGN repertoire with spaced-repetition drills.".to_string(),
        root_fen: rep.root_fen,
        is_custom: true,
        custom_rep_id: Some(rep.id),
        nodes,
    })
}
