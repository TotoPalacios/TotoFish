use std::path::PathBuf;
use std::time::{SystemTime, UNIX_EPOCH};

use shakmaty::{CastlingMode, Color, Position, Role};

use totofish_desktop::academy::compute_academy_overview;
use totofish_desktop::academy::curriculum::curriculum_lessons;
use totofish_desktop::academy::endgame_lab::{drill_color, endgame_drills, evaluate_endgame_state};
use totofish_desktop::academy::guess_move::{curated_master_games, score_candidate_move};
use totofish_desktop::academy::models::{
    CurriculumTier, EndgameCategory, EndgameGoal, LessonProgress, LessonStepKind,
    MasterGameProgress, OpeningSrsState, TacticMotif,
};
use totofish_desktop::academy::openings::{
    builtin_opening_courses, import_custom_opening_pgn, schedule_opening_node,
};
use totofish_desktop::academy::session::{
    AcademyBoardSession, EndgameOutcome, MoveResolution, TimedDrillSession, TrainingMode,
};
use totofish_desktop::academy::tactics::{build_puzzle_queue, tactics_puzzles, update_tactics_rating};
use totofish_desktop::chess_util::{parse_fen, uci_to_move};
use totofish_desktop::db::store::Store;
use totofish_desktop::engine::uci::UciProcess;
use totofish_desktop::importers::pgn::parse_pgn_game;

fn temp_db_path(tag: &str) -> PathBuf {
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    std::env::temp_dir().join(format!("totofish_{}_{}_{}.db", tag, std::process::id(), nanos))
}

fn find_stockfish_bin() -> Option<PathBuf> {
    let home = std::env::var("HOME").ok()?;
    let p = PathBuf::from(home).join(".local/share/totofish/bin/stockfish");
    if p.exists() {
        Some(p)
    } else {
        None
    }
}

#[test]
fn curriculum_lessons_are_legal_and_well_formed() {
    let lessons = curriculum_lessons();
    assert_eq!(lessons.len(), 12);
    for tier in CurriculumTier::ALL {
        let count = lessons.iter().filter(|l| l.tier == tier).count();
        assert_eq!(count, 3, "tier {:?} should have 3 lessons", tier);
    }

    for lesson in lessons {
        assert!(!lesson.title.is_empty());
        assert!(!lesson.theory_summary.is_empty());
        assert!(lesson.takeaways.len() >= 2);
        assert!(lesson.steps.len() >= 2, "lesson {} needs walkthrough + exercise", lesson.id);

        for step in &lesson.steps {
            let mut pos = parse_fen(&step.fen).unwrap_or_else(|e| {
                panic!("invalid FEN in {}/{}: {} ({})", lesson.id, step.id, step.fen, e)
            });
            let expected_turn = if step.side_to_play == "black" {
                Color::Black
            } else {
                Color::White
            };
            assert_eq!(
                pos.turn(),
                expected_turn,
                "side_to_play mismatch in {}/{}",
                lesson.id,
                step.id
            );

            match step.kind {
                LessonStepKind::Walkthrough => {
                    assert!(
                        !step.walkthrough_uci.is_empty(),
                        "walkthrough {}/{} has no moves",
                        lesson.id,
                        step.id
                    );
                    for uci in &step.walkthrough_uci {
                        let mv = uci_to_move(&pos, uci).unwrap_or_else(|| {
                            panic!(
                                "illegal walkthrough move {} in {}/{} (fen {})",
                                uci, lesson.id, step.id, step.fen
                            )
                        });
                        pos.play_unchecked(mv);
                    }
                }
                LessonStepKind::Exercise => {
                    assert!(
                        !step.accepted_first_moves.is_empty(),
                        "exercise {}/{} has no accepted moves",
                        lesson.id,
                        step.id
                    );
                    for cand in &step.accepted_first_moves {
                        assert!(
                            uci_to_move(&pos, cand).is_some(),
                            "illegal accepted move {} in {}/{} (fen {})",
                            cand,
                            lesson.id,
                            step.id,
                            step.fen
                        );
                    }
                    let mut pv_pos = pos.clone();
                    for uci in &step.follow_up_pv {
                        let mv = uci_to_move(&pv_pos, uci).unwrap_or_else(|| {
                            panic!(
                                "illegal follow-up move {} in {}/{} (fen {})",
                                uci, lesson.id, step.id, step.fen
                            )
                        });
                        pv_pos.play_unchecked(mv);
                    }
                }
            }

            // validate annotation square syntax
            assert_eq!(step.annotation.parsed_arrows().len(), step.annotation.arrows.len());
            assert_eq!(
                step.annotation.parsed_highlights().len(),
                step.annotation.highlights.len()
            );
        }
    }
}

#[test]
fn opening_courses_pgn_import_and_srs_are_legal() {
    let courses = builtin_opening_courses();
    assert_eq!(courses.len(), 5);

    for course in courses {
        assert!(!course.nodes.is_empty());
        assert!(!course.is_custom);
        for node in &course.nodes {
            let pos = parse_fen(&node.fen).expect("valid node fen");
            let mv = uci_to_move(&pos, &node.move_uci)
                .unwrap_or_else(|| panic!("illegal move {} in {}", node.move_uci, node.key));
            assert!(!node.strategic_idea.is_empty());
            assert_eq!(mv.to_uci(CastlingMode::Standard).to_string(), node.move_uci);
        }
    }

    let db_path = temp_db_path("openings");
    let store = Store::open(&db_path).expect("store");
    let next_good = schedule_opening_node(
        &store,
        "caro_kann",
        "caro_kann:advance_variation:2",
        None,
        3,
    )
    .expect("schedule good");
    assert!(next_good.reps >= 1);
    assert!(next_good.interval_days > 0.0);
    assert!(next_good.due_at.is_some());

    let next_again = schedule_opening_node(
        &store,
        "caro_kann",
        "caro_kann:advance_variation:2",
        Some(&next_good),
        1,
    )
    .expect("schedule again");
    assert_eq!(next_again.reps, 0);
    assert_eq!(next_again.lapses, next_good.lapses + 1);

    let sample_pgn = "\
[Event \"Custom Line\"]
[White \"White\"]
[Black \"Black\"]
[Result \"*\"]

1. e4 e5 2. Nf3 Nc6 3. Bc4 Bc5 4. b4 Bxb4 5. c3 Ba5 *";
    let imported = import_custom_opening_pgn(&store, "Evans Gambit", "white", sample_pgn)
        .expect("custom pgn import");
    assert!(!imported.nodes.is_empty());
    let reps = store.list_repertoires().expect("reps");
    assert_eq!(reps.len(), 1);
    assert_eq!(reps[0].name, "Evans Gambit");
    let _ = std::fs::remove_file(db_path);
}

#[test]
fn master_games_checkpoints_and_scoring_match_pgn() {
    let games = curated_master_games();
    assert_eq!(games.len(), 6);

    let mut cp_errs = Vec::new();
    for game in games {
        let parsed = parse_pgn_game(&game.pgn, "academy", None)
            .unwrap_or_else(|| panic!("master game {} failed to parse", game.id));
        if parsed.moves.len() < game.start_ply {
            cp_errs.push(format!("game {} shorter than start_ply", game.id));
        }
        if game.checkpoints.len() < 3 {
            cp_errs.push(format!("game {} needs at least 3 checkpoints", game.id));
        }

        for cp in &game.checkpoints {
            let Some(mv) = parsed.moves.get(cp.ply.saturating_sub(1)) else {
                cp_errs.push(format!("missing ply {} in {}", cp.ply, game.id));
                continue;
            };
            if cp.fen != mv.fen_before || cp.master_uci != mv.uci || cp.master_san != mv.san {
                cp_errs.push(format!("mismatch at ply {} in {}", cp.ply, game.id));
            }

            let pos = parse_fen(&cp.fen).expect("valid checkpoint fen");
            for b in &cp.bonus_ucis {
                if uci_to_move(&pos, b).is_none() {
                    cp_errs.push(format!(
                        "illegal bonus move {} in {} ply {} (master={})",
                        b, game.id, cp.ply, cp.master_uci
                    ));
                }
            }
        }

        // check scoring without and with engine evals
        let first = &game.checkpoints[0];
        let exact = score_candidate_move(first, &first.master_uci, &first.master_san, None, None, None, None, None);
        assert_eq!(exact.points, 100);
        assert!(exact.is_master_move);

        let fallback = score_candidate_move(first, "a2a3", "a3", None, None, None, None, None);
        assert!(!fallback.used_engine);
        assert_eq!(fallback.points, 25);

        let is_white_cp = parse_fen(&first.fen).expect("fen").turn() == Color::White;
        let (eb, ea) = if is_white_cp { (80, -150) } else { (-80, 150) };
        let with_eng = score_candidate_move(
            first,
            "a2a3",
            "a3",
            Some(eb),
            None,
            Some(ea),
            None,
            Some(&first.master_uci),
        );
        assert!(with_eng.used_engine);
        assert!(with_eng.win_loss_pct > 10.0);
        assert!(with_eng.points <= 30);
    }
    assert!(cp_errs.is_empty(), "master game errors:\n{}", cp_errs.join("\n"));
}

#[test]
fn endgame_drills_are_valid_and_non_terminal() {
    let drills = endgame_drills();
    assert_eq!(drills.len(), 18);
    for cat in EndgameCategory::ALL {
        let count = drills.iter().filter(|d| d.category == cat).count();
        assert_eq!(count, 3, "category {:?} should have 3 drills", cat);
    }

    let mut errs = Vec::new();
    for drill in drills {
        let pos = match parse_fen(&drill.fen) {
            Ok(p) => p,
            Err(e) => {
                errs.push(format!("invalid FEN in {}: {} ({})", drill.id, drill.fen, e));
                continue;
            }
        };
        let pcol = drill_color(drill);
        if pos.turn() != pcol {
            errs.push(format!("player_color mismatch on starting FEN in {}", drill.id));
        }
        if evaluate_endgame_state(&pos, &drill.goal, pcol, 0).is_some() {
            errs.push(format!("drill {} starts in terminal state", drill.id));
        }
        if let Some(h) = &drill.hint_uci {
            if uci_to_move(&pos, h).is_none() {
                errs.push(format!("illegal hint {} in {} (fen {})", h, drill.id, drill.fen));
            }
        }
    }
    assert!(errs.is_empty(), "endgame drill errors:\n{}", errs.join("\n"));

    // check hold-draw resolution threshold
    let draw_pos = parse_fen("4k3/8/8/4P3/4K3/8/8/8 b - - 0 1").expect("fen");
    assert_eq!(
        evaluate_endgame_state(&draw_pos, &EndgameGoal::HoldDraw { target_plies: 16 }, Color::Black, 15),
        None
    );
    assert_eq!(
        evaluate_endgame_state(&draw_pos, &EndgameGoal::HoldDraw { target_plies: 16 }, Color::Black, 16),
        Some(EndgameOutcome::DrawHeld)
    );
}

#[test]
fn tactics_puzzles_are_legal_and_stockfish_verified() {
    let puzzles = tactics_puzzles();
    assert_eq!(puzzles.len(), 24);
    for motif in TacticMotif::ALL {
        let count = puzzles.iter().filter(|p| p.motif == motif).count();
        assert_eq!(count, 4, "motif {:?} should have 4 puzzles", motif);
    }

    let mut leg_errs = Vec::new();
    for puzzle in puzzles {
        let mut pos = match parse_fen(&puzzle.fen) {
            Ok(p) => p,
            Err(e) => {
                leg_errs.push(format!("invalid FEN in {}: {} ({})", puzzle.id, puzzle.fen, e));
                continue;
            }
        };
        if puzzle.solution_pv.is_empty() {
            leg_errs.push(format!("empty PV in {}", puzzle.id));
            continue;
        }
        for uci in &puzzle.solution_pv {
            match uci_to_move(&pos, uci) {
                Some(mv) => pos.play_unchecked(mv),
                None => {
                    leg_errs.push(format!("illegal move {} in {} (fen {})", uci, puzzle.id, puzzle.fen));
                    break;
                }
            }
        }
    }
    assert!(leg_errs.is_empty(), "tactics legality errors:\n{}", leg_errs.join("\n"));

    // check Elo update direction & bounds
    let higher = update_tactics_rating(1200, 1400, true);
    let lower = update_tactics_rating(1200, 1000, false);
    assert!(higher > 1200);
    assert!(lower < 1200);
    assert_eq!(update_tactics_rating(600, 600, false).max(600), 600);

    let q = build_puzzle_queue(Some(TacticMotif::Fork), &std::collections::HashMap::new());
    assert_eq!(q.len(), 4);

    // optional live Stockfish verification
    if let Some(sf_path) = find_stockfish_bin() {
        let argv = vec![sf_path.to_string_lossy().to_string()];
        let mut proc = UciProcess::spawn(&argv, Some(2), Some(64), None).expect("spawn stockfish");
        let mut failures = Vec::new();
        for puzzle in puzzles {
            let pos = parse_fen(&puzzle.fen).expect("fen");
            let is_white = pos.turn() == Color::White;
            let best_lines = proc
                .analyze(&puzzle.fen, Some(12), None, 1, None, None)
                .unwrap_or_else(|e| panic!("sf analyze failed on {}: {}", puzzle.id, e));
            let Some(top) = best_lines.first() else {
                failures.push(format!("{}: no engine line", puzzle.id));
                continue;
            };
            let top_uci = top.pv.first().cloned().unwrap_or_default();

            let mut after_pos = pos.clone();
            let first_mv = uci_to_move(&after_pos, &puzzle.solution_pv[0]).expect("legal first");
            after_pos.play_unchecked(first_mv);
            let sol_cp_mover = if after_pos.is_checkmate() {
                10000
            } else {
                let after_fen = totofish_desktop::chess_util::pos_to_fen(&after_pos);
                let reply = proc
                    .analyze(&after_fen, Some(12), None, 1, None, None)
                    .unwrap_or_else(|e| panic!("sf reply failed on {}: {}", puzzle.id, e));
                let r = reply.first();
                let white_cp = match r.and_then(|l| l.mate) {
                    Some(m) if m > 0 => 10000 - m * 10,
                    Some(m) if m < 0 => -10000 - m * 10,
                    _ => r.and_then(|l| l.cp).unwrap_or(0),
                };
                if is_white {
                    white_cp
                } else {
                    -white_cp
                }
            };

            let top_cp_mover = {
                let white_cp = match top.mate {
                    Some(m) if m > 0 => 10000 - m * 10,
                    Some(m) if m < 0 => -10000 - m * 10,
                    _ => top.cp.unwrap_or(0),
                };
                if is_white {
                    white_cp
                } else {
                    -white_cp
                }
            };

            let gap = top_cp_mover - sol_cp_mover;
            if sol_cp_mover < 180 || gap > 120 {
                failures.push(format!(
                    "{} (fen {}): sol={} ({} cp), sf_top={} ({} cp), gap={} cp",
                    puzzle.id, puzzle.fen, puzzle.solution_pv[0], sol_cp_mover, top_uci, top_cp_mover, gap
                ));
            }
        }
        assert!(
            failures.is_empty(),
            "tactics Stockfish verification failed:\n{}",
            failures.join("\n")
        );
    }
}

#[test]
fn academy_sqlite_roundtrip_and_session_transitions() {
    let db_path = temp_db_path("academy");
    let store = Store::open(&db_path).expect("store");

    store
        .upsert_lesson_progress(&LessonProgress {
            lesson_id: "f1_opening_principles".to_string(),
            completed_steps: 2,
            total_steps: 2,
            completed: true,
            best_accuracy: 100.0,
            updated_at: String::new(),
        })
        .expect("lesson upsert");
    assert_eq!(store.list_lesson_progress().unwrap().len(), 1);

    store
        .upsert_opening_srs(&OpeningSrsState {
            course_id: "caro_kann".to_string(),
            node_key: "caro_kann:advance_variation:2".to_string(),
            reps: 1,
            interval_days: 1.0,
            ease_factor: 2.5,
            lapses: 0,
            due_at: Some("2020-01-01T00:00:00Z".to_string()),
            last_reviewed_at: None,
        })
        .expect("srs upsert");
    let ck = vec![(
        "caro_kann".to_string(),
        vec!["caro_kann:advance_variation:2".to_string()],
    )];
    assert!(store.count_all_due_opening_srs(&ck).unwrap() >= 1);

    store
        .upsert_master_progress(&MasterGameProgress {
            game_id: "mg_italian_central".to_string(),
            best_score: 360,
            max_score: 400,
            checkpoints_done: 4,
            completed: true,
            updated_at: String::new(),
        })
        .expect("master upsert");
    assert_eq!(store.list_master_progress().unwrap()["mg_italian_central"].best_score, 360);

    store
        .record_endgame_result("eg_kp_opposition", true, 12, "win")
        .expect("endgame record");
    assert_eq!(store.list_endgame_progress().unwrap()["eg_kp_opposition"].solved, 1);

    store
        .record_tactics_attempt("tac_fork_01", true, 4200)
        .expect("tactics attempt");
    store.set_academy_tactics_rating(1285).expect("rating set");
    assert_eq!(store.get_academy_tactics_rating().unwrap(), 1285);

    let run = store
        .save_timed_drill_run("all", 180, 9, 2, 1285)
        .expect("save run");
    assert_eq!(run.solved, 9);
    assert_eq!(store.list_timed_drill_runs(10).unwrap().len(), 1);

    let ov = compute_academy_overview(&store);
    assert_eq!(ov.lessons_completed, 1);
    assert_eq!(ov.lessons_total, 12);
    assert_eq!(ov.master_games_completed, 1);
    assert_eq!(ov.endgames_solved, 1);
    assert_eq!(ov.tactics_rating, 1285);
    assert_eq!(ov.tactics_solved, 1);
    let _ = std::fs::remove_file(db_path);

    // verify AcademyBoardSession exercise progression
    let mut ex = AcademyBoardSession::load_exercise(
        TrainingMode::TacticsPuzzle,
        "r3k3/pp3ppp/2n5/1N6/8/8/PPP2PPP/R3K2R w KQq - 0 1",
        Color::White,
        &["b5c7".to_string()],
        &["b5c7".to_string(), "e8d7".to_string(), "c7a8".to_string()],
        Some("Fork!"),
    );
    let wrong = ex.submit_move(
        shakmaty::Square::A2,
        shakmaty::Square::A3,
        None::<Role>,
    );
    assert!(matches!(wrong, MoveResolution::WrongMove { .. }));

    let p1 = ex.submit_move(shakmaty::Square::B5, shakmaty::Square::C7, None);
    assert!(matches!(p1, MoveResolution::StepProgress { .. }));

    let p2 = ex.submit_move(shakmaty::Square::C7, shakmaty::Square::A8, None);
    assert!(matches!(p2, MoveResolution::StepSolved { first_try: false, .. }));
    assert!(ex.solved);

    // verify TimedDrillSession strike cap
    let mut td = TimedDrillSession::start(180, 3, Some(5), 10);
    td.record_result(true);
    td.record_result(false);
    td.record_result(false);
    td.record_result(false);
    assert!(td.finished);
    assert_eq!(td.solved, 1);
    assert_eq!(td.failed, 3);
}
