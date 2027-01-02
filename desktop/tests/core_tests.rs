use std::path::PathBuf;
use std::time::Instant;

use chrono::{TimeZone, Utc};
use totofish_desktop::analysis::diagnostics::compute_diagnostics;
use totofish_desktop::analysis::drills::{
    compute_sm2, extract_drills_from_review, summarize_woodpecker_groups,
};
use totofish_desktop::analysis::explainer::explain_move;
use totofish_desktop::analysis::openings::{
    entry_moves_history, opening_catalog, opening_families, popular_opening_indices, OpeningBook,
};
use totofish_desktop::analysis::repertoire::{
    add_repertoire_move, compute_repertoire_srs, export_repertoire_pgn, import_opening_entries,
    import_repertoire_pgn,
};
use totofish_desktop::analysis::reviewer::{
    deep_review_key_moments, export_annotated_pgn, review_game, summarize_moves,
};
use totofish_desktop::analysis::scoring::{
    classify_move, compute_acpl, eval_to_win_pct, game_accuracy, move_accuracy, mover_win_pct,
};
use totofish_desktop::chess_util::{parse_fen, uci_to_move};
use totofish_desktop::config::{EngineSettings, ReviewMode};
use totofish_desktop::db::store::{utc_now_iso, Store};
use totofish_desktop::engine::installer::detect_stockfish;
use totofish_desktop::engine::uci::StockfishService;
use totofish_desktop::importers::pgn::{
    compute_pgn_hash, infer_time_class, parse_clock_comment, parse_pgn_games,
};
use totofish_desktop::models::{CachedEvalEntry, EngineLine, MoveReview, ReviewMeta};

#[test]
fn test_scoring_formulas_and_grades() {
    assert!((eval_to_win_pct(Some(0), None) - 50.0).abs() < 0.01);
    assert_eq!(eval_to_win_pct(None, Some(3)), 100.0);
    assert_eq!(eval_to_win_pct(None, Some(-2)), 0.0);
    assert!(eval_to_win_pct(Some(300), None) > 70.0);
    assert!((mover_win_pct(70.0, false) - 30.0).abs() < 1e-6);

    assert_eq!(move_accuracy(50.0, 52.0), 100.0);
    assert!(move_accuracy(80.0, 40.0) < 30.0);

    let gacc = game_accuracy(&[50.0, 50.0, 50.0], &[100.0, 95.0, 90.0]);
    assert!((90.0..=100.0).contains(&gacc));
    assert_eq!(compute_acpl(&[0, 50, 2000]), 350.0);

    assert_eq!(
        classify_move("e2e4", Some("d2d4"), 50.0, 45.0, None, None, 0.0, true, false),
        "book"
    );
    assert_eq!(
        classify_move("e2e4", Some("e2e4"), 60.0, 62.0, None, None, 8.0, false, true),
        "brilliant"
    );
    assert_eq!(
        classify_move("e2e4", Some("e2e4"), 60.0, 60.0, None, None, 15.0, false, false),
        "great"
    );
    assert_eq!(
        classify_move("e2e4", Some("e2e4"), 55.0, 54.0, None, None, 2.0, false, false),
        "best"
    );
    assert_eq!(
        classify_move("e2e4", Some("d2d4"), 55.0, 53.5, None, None, 0.0, false, false),
        "excellent"
    );
    assert_eq!(
        classify_move("e2e4", Some("d2d4"), 55.0, 51.0, None, None, 0.0, false, false),
        "good"
    );
    assert_eq!(
        classify_move("e2e4", Some("d2d4"), 55.0, 48.0, None, None, 0.0, false, false),
        "inaccuracy"
    );
    assert_eq!(
        classify_move("e2e4", Some("d2d4"), 60.0, 45.0, None, None, 0.0, false, false),
        "mistake"
    );
    assert_eq!(
        classify_move("e2e4", Some("d2d4"), 80.0, 48.0, None, None, 0.0, false, false),
        "missed_win"
    );
    assert_eq!(
        classify_move("e2e4", Some("d2d4"), 60.0, 30.0, None, None, 0.0, false, false),
        "blunder"
    );
    assert_eq!(
        classify_move("e2e4", Some("d2d4"), 50.0, 0.0, None, Some(-3), 0.0, false, false),
        "blunder"
    );
}

#[test]
fn test_openings_and_transposition_detection() {
    let book = OpeningBook::default_book();
    let seq1 = vec!["e2e4", "e7e5", "g1f3", "b8c6", "f1b5"]
        .into_iter()
        .map(String::from)
        .collect::<Vec<_>>();
    let hit = book.detect_opening(&seq1, 30);
    assert_eq!(hit.eco, "C60");
    assert!(hit.name.contains("Ruy Lopez"));
    assert_eq!(hit.book_ply, 5);

    // transposition: 1. d4 d5 2. c4 e6 vs 1. c4 e6 2. d4 d5 (QGD D30)
    let t1 = vec!["d2d4", "d7d5", "c2c4", "e7e6"]
        .into_iter()
        .map(String::from)
        .collect::<Vec<_>>();
    let t2 = vec!["c2c4", "e7e6", "d2d4", "d7d5"]
        .into_iter()
        .map(String::from)
        .collect::<Vec<_>>();
    let m1 = book.detect_opening(&t1, 30);
    let m2 = book.detect_opening(&t2, 30);
    assert_eq!(m1.eco, "D30");
    assert_eq!(m1.eco, m2.eco);
    assert_eq!(m1.book_ply, 4);
    assert_eq!(m2.book_ply, 4);
}

#[test]
fn test_pgn_parsing_clocks_and_hash() {
    let pgn = r#"[Event "Live Chess"]
[Date "2026.12.01"]
[White "PALACI0S"]
[Black "Opponent"]
[Result "1-0"]
[TimeControl "180+2"]

1. e4 { [%clk 0:03:00] } 1... e5 { [%clk 0:02:58] } 2. Nf3 { [%clk 0:02:57] } 2... Nc6 { [%clk 0:02:50] } 1-0

[Event "Second"]
[Date "2026.12.02"]
[White "Alice"]
[Black "Bob"]
[Result "0-1"]
[TimeControl "600"]

1. d4 d5 2. c4 e6 0-1
"#;
    let games = parse_pgn_games(pgn, "pgn");
    assert_eq!(games.len(), 2);
    assert_eq!(games[0].time_class.as_deref(), Some("blitz"));
    assert_eq!(games[1].time_class.as_deref(), Some("rapid"));
    assert_eq!(parse_clock_comment("{[%clk 0:02:50.5]}"), Some(170.5));
    assert_eq!(infer_time_class(Some("1/86400")).as_deref(), Some("daily"));
    // 1. e4: prev 180 + inc 2 - clk 180 = 2.0 (matches pgn.py formula)
    assert_eq!(games[0].moves[0].time_spent_seconds, Some(2.0));
    // 2. Nf3: prev 180 + inc 2 - 177 = 5.0
    assert_eq!(games[0].moves[2].time_spent_seconds, Some(5.0));

    let h = compute_pgn_hash(&["e2e4".into(), "e7e5".into()], "White", "Black", "2026-12-01");
    assert_eq!(h.len(), 64);
}

#[test]
fn test_explainer_motifs() {
    // empty e4 so Qe4 is legal and hanging to dxe4
    let board = parse_fen("rnbqkbnr/ppp2ppp/8/3pp3/8/8/PPPPQPPP/RNB1KBNR w KQkq - 0 3").unwrap();
    let mv = uci_to_move(&board, "e2e4").unwrap();
    let exp = explain_move(
        &board,
        mv,
        uci_to_move(&board, "e2e5"),
        &["e2e5".into()],
        &["e2e4".into(), "d5e4".into()],
        "blunder",
        Some(10),
        None,
        Some(-900),
        None,
        45.0,
        40.0,
        None,
    );
    assert!(exp.headline.contains("Blunder"));
    assert!(
        exp.tags
            .iter()
            .any(|t| t == "hanging_piece" || t == "material_loss")
    );

    // mate allowed
    let exp_mate = explain_move(
        &board,
        mv,
        uci_to_move(&board, "e2e5"),
        &["e2e5".into()],
        &["e2e4".into(), "d5e4".into()],
        "blunder",
        Some(0),
        None,
        None,
        Some(-2),
        50.0,
        50.0,
        None,
    );
    assert!(exp_mate.headline.contains("Allows mate in 2"));
    assert!(exp_mate.tags.iter().any(|t| t == "mate_allowed"));
}

#[test]
fn test_srs_repertoire_branching_and_store_roundtrip() {
    let now = Utc.with_ymd_and_hms(2026, 12, 1, 12, 0, 0).unwrap();
    let s1 = compute_sm2(0, 0.0, 2.5, 0, true, 8_000, Some(now));
    assert_eq!(s1.reps, 1);
    assert_eq!(s1.interval_days, 1.0);
    let s_fail = compute_sm2(2, 6.0, 2.5, 0, false, 20_000, Some(now));
    assert_eq!(s_fail.reps, 0);
    assert_eq!(s_fail.lapses, 1);

    let r1 = compute_repertoire_srs(0, 0.0, 2.5, 0, 1, Some(now));
    assert_eq!(r1.lapses, 1);
    let r4 = compute_repertoire_srs(0, 0.0, 2.5, 0, 4, Some(now));
    assert_eq!(r4.interval_days, 4.0);

    let store = Store::open_in_memory().unwrap();
    let rep = store
        .create_repertoire(
            "Sicilian",
            "black",
            totofish_desktop::config::STARTING_FEN,
        )
        .unwrap();
    let pgn = "1. e4 c5 { Main } (1... e5 { Solid } 2. Nf3) 2. Nf3 d6 *";
    let (games, _seen, added) = import_repertoire_pgn(&store, rep.id, pgn).unwrap();
    assert_eq!(games, 1);
    assert!(added >= 5);

    let nodes = store.list_repertoire_nodes(rep.id, None).unwrap();
    let exported = export_repertoire_pgn(&rep, &nodes);
    assert!(exported.contains("c5"));
    assert!(exported.contains("e5"));
    assert!(exported.contains("Main"));

    let _ = add_repertoire_move(
        &store,
        rep.id,
        totofish_desktop::config::STARTING_FEN,
        "d2d4",
        "Alt",
    )
    .unwrap();

    // non-downgrading position_evals cache
    let fk = "rnbqkbnr/pppppppp/8/8/4P3/8/PPPP1PPP/RNBQKBNR b KQkq -".to_string();
    let deep = CachedEvalEntry {
        fen_key: fk.clone(),
        engine_name: "Stockfish".into(),
        depth: 20,
        nodes: 200_000,
        multipv: 2,
        lines: vec![EngineLine {
            multipv: 1,
            cp: Some(30),
            mate: None,
            depth: 20,
            seldepth: 24,
            nodes: 200_000,
            nps: 1_000_000,
            pv: vec!["c7c5".into()],
            san_pv: vec!["c5".into()],
        }],
        updated_at: utc_now_iso(),
    };
    let shallow = CachedEvalEntry {
        depth: 10,
        nodes: 5_000,
        multipv: 1,
        ..deep.clone()
    };
    store.save_position_evals_batch(&[deep]).unwrap();
    store.save_position_evals_batch(&[shallow]).unwrap();
    let fetched = store.get_position_evals_batch(&[fk.clone()]).unwrap();
    assert_eq!(fetched[&fk].depth, 20);
    assert_eq!(fetched[&fk].multipv, 2);

    // woodpecker speedup calculation
    let c1 = store
        .create_woodpecker_cycle("Tactics", &[1, 2], 1, Some("fork"), Some("white"), Some(8.0))
        .unwrap();
    store.record_woodpecker_step(c1.id, true, 10_000).unwrap();
    store.record_woodpecker_step(c1.id, false, 10_000).unwrap();
    let c2 = store.start_next_woodpecker_cycle(c1.id).unwrap().unwrap();
    store.record_woodpecker_step(c2.id, true, 5_000).unwrap();
    store.record_woodpecker_step(c2.id, true, 5_000).unwrap();
    let cycles = store.list_woodpecker_cycles().unwrap();
    let groups = summarize_woodpecker_groups(&cycles);
    assert_eq!(groups.len(), 1);
    assert_eq!(groups[0].cycles[1].accuracy_pct, 100.0);
    assert_eq!(groups[0].cycles[1].speedup_pct, 50.0);
}

#[test]
fn test_diagnostics_aggregation_smoke() {
    let store = Store::open_in_memory().unwrap();
    let pgn = r#"[Event "Test"]
[White "PALACI0S"]
[Black "Rival"]
[Result "0-1"]
[TimeControl "180"]

1. e4 { [%clk 0:03:00] } 1... e5 { [%clk 0:03:00] } 2. Nf3 { [%clk 0:00:25] } 2... Nc6 { [%clk 0:02:55] } 0-1
"#;
    let parsed = parse_pgn_games(pgn, "pgn").pop().unwrap();
    let (game, _) = store.upsert_game(&parsed).unwrap();
    let moves = vec![
        MoveReview {
            ply: 1,
            move_number: 1,
            color: "white".into(),
            san: "e4".into(),
            uci: "e2e4".into(),
            fen_before: parsed.moves[0].fen_before.clone(),
            fen_after: parsed.moves[0].fen_after.clone(),
            fen_key: None,
            clock_seconds: Some(180.0),
            time_spent_seconds: Some(0.0),
            eval_before_cp: Some(20),
            mate_before: None,
            eval_after_cp: Some(450),
            mate_after: None,
            win_pct_before: 85.0,
            win_pct_after: 85.0,
            win_loss: 0.0,
            move_accuracy: 100.0,
            best_uci: Some("e2e4".into()),
            best_san: Some("e4".into()),
            second_best_uci: Some("d2d4".into()),
            second_best_win_pct: Some(55.0),
            best_pv: vec!["e2e4".into()],
            played_pv: vec!["e2e4".into()],
            classification: "best".into(),
            headline: "Best move".into(),
            explanation: "Top move.".into(),
            tactical_tags: vec![],
            analyzed_depth: 16,
        },
        MoveReview {
            ply: 3,
            move_number: 2,
            color: "white".into(),
            san: "Nf3".into(),
            uci: "g1f3".into(),
            fen_before: parsed.moves[2].fen_before.clone(),
            fen_after: parsed.moves[2].fen_after.clone(),
            fen_key: None,
            clock_seconds: Some(25.0),
            time_spent_seconds: Some(2.0),
            eval_before_cp: Some(450),
            mate_before: None,
            eval_after_cp: Some(-300),
            mate_after: None,
            win_pct_before: 85.0,
            win_pct_after: 20.0,
            win_loss: 65.0,
            move_accuracy: 10.0,
            best_uci: Some("d2d4".into()),
            best_san: Some("d4".into()),
            second_best_uci: Some("f1c4".into()),
            second_best_win_pct: Some(50.0),
            best_pv: vec!["d2d4".into()],
            played_pv: vec!["g1f3".into()],
            classification: "blunder".into(),
            headline: "Blunder".into(),
            explanation: "Dropped piece.".into(),
            tactical_tags: vec!["hanging_piece".into()],
            analyzed_depth: 16,
        },
    ];
    let (wa, ba, wac, bac, sum) = summarize_moves(&moves, 0, None, None);
    let meta = ReviewMeta {
        engine_name: "Stockfish".into(),
        depth: 16,
        multipv: 2,
        book_ply: 0,
        eco: "C20".into(),
        opening_name: "King's Pawn".into(),
        white_accuracy: wa,
        black_accuracy: ba,
        white_acpl: wac,
        black_acpl: bac,
        summary: sum,
        deep_reviewed: false,
    };
    store.save_review(game.id, &meta, &moves).unwrap();
    let saved = store.get_latest_review(game.id).unwrap().unwrap();
    let drills = extract_drills_from_review(&game, &saved, Some("PALACI0S"), 8.0);
    assert_eq!(drills.len(), 1);

    let (total_filtered, bundles) = store
        .get_reviewed_games_and_moves(Some("PALACI0S"), Some("blitz"), Some("white"))
        .unwrap();
    assert_eq!(total_filtered, 1);
    assert_eq!(bundles.len(), 1);
    let (total_black, black_bundles) = store
        .get_reviewed_games_and_moves(Some("PALACI0S"), Some("blitz"), Some("black"))
        .unwrap();
    assert_eq!(total_black, 0);
    assert!(black_bundles.is_empty());

    let players = store.list_players(20).unwrap();
    let activity = store.get_activity_summary().unwrap();
    let diag = compute_diagnostics(
        total_filtered,
        &bundles,
        Some("PALACI0S"),
        Some("white"),
        Some("blitz"),
        players,
        activity,
    );
    assert_eq!(diag.overview.losses, 1);
    assert_eq!(diag.overview.black_accuracy, 0.0);
    assert!(diag.overview.white_accuracy > 0.0);
    assert_eq!(diag.blown_wins.len(), 1);
    assert_eq!(diag.blown_wins[0].win_curve, vec![85.0, 85.0, 20.0]);
    assert_eq!(diag.time_trouble.worst_moves.len(), 1);
    assert_eq!(diag.tactical_themes[0].tag, "hanging_piece");

    // verify opening_bleed is not truncated at 25 rows
    let mut many_bundles = Vec::new();
    for i in 0..28 {
        let mut b = bundles[0].clone();
        b.review.eco = Some(format!("C{:02}", i));
        b.review.opening_name = Some(format!("Opening {}", i));
        many_bundles.push(b);
    }
    let diag_many = compute_diagnostics(
        28,
        &many_bundles,
        Some("PALACI0S"),
        Some("white"),
        Some("blitz"),
        vec![],
        Default::default(),
    );
    assert_eq!(diag_many.opening_bleed.len(), 28);
}

#[test]
fn test_existing_sqlite_db_compat_if_present() {
    let real_db = PathBuf::from("/home/antigravity/.local/share/totofish/totofish.db");
    if !real_db.exists() {
        return;
    }
    let tmp_copy = std::env::temp_dir().join("totofish_compat_check.db");
    std::fs::copy(&real_db, &tmp_copy).unwrap();
    let store = Store::open(&tmp_copy).unwrap();
    let games = store.list_games(None, None, 50).unwrap();
    assert!(!games.is_empty());
    let _ = store.get_settings().unwrap();
    let activity = store.get_activity_summary().unwrap();
    let players = store.list_players(20).unwrap();
    let main_player = players.first().map(|p| p.name.clone());
    let (total, bundles) = store
        .get_reviewed_games_and_moves(main_player.as_deref(), None, None)
        .unwrap();
    assert!(total >= bundles.len());
    let diag = compute_diagnostics(
        total,
        &bundles,
        main_player.as_deref(),
        None,
        None,
        players,
        activity,
    );
    assert_eq!(diag.overview.total_games, total);
    assert_eq!(diag.activity.days.len(), 7);
    assert!(!diag.opening_bleed.is_empty());
    for bw in &diag.blown_wins {
        assert!(bw.win_curve.len() >= 2);
    }
    let _ = std::fs::remove_file(&tmp_copy);
}

#[test]
fn test_live_stockfish_ultra_review_cache_deep_dive_and_sparring() {
    let bin_dir = PathBuf::from("/home/antigravity/.local/share/totofish/bin");
    let Some(sf) = detect_stockfish(None, Some(&bin_dir)) else {
        eprintln!("Skipping live Stockfish test: binary not found");
        return;
    };
    let settings = EngineSettings {
        stockfish_path: Some(sf.to_string_lossy().to_string()),
        threads: 2,
        review_workers: 2,
        review_mode: ReviewMode::Ultra,
        hash_mb: 64,
        ..Default::default()
    };
    let svc = StockfishService::new(settings.clone(), bin_dir);
    let store = Store::open_in_memory().unwrap();

    let pgn = r#"[Event "Live"]
[White "White"]
[Black "Black"]
[Result "1-0"]

1. e4 e5 2. Qh5 Nc6 3. Bc4 Nf6 4. Qxf7# 1-0
"#;
    let parsed = parse_pgn_games(pgn, "pgn").pop().unwrap();
    let (game, _) = store.upsert_game(&parsed).unwrap();

    let t_cold = Instant::now();
    let (review1, _) = review_game(
        &store,
        &svc,
        &settings,
        &game,
        ReviewMode::Ultra,
        None,
        None,
        |_| {},
    )
    .unwrap();
    let cold_ms = t_cold.elapsed().as_millis();
    assert_eq!(review1.moves.len(), 7);
    assert!(cold_ms < 15_000, "cold Ultra review took {}ms", cold_ms);

    let t_warm = Instant::now();
    let (review2, _) = review_game(
        &store,
        &svc,
        &settings,
        &game,
        ReviewMode::Ultra,
        None,
        None,
        |_| {},
    )
    .unwrap();
    let warm_ms = t_warm.elapsed().as_millis();
    assert!(
        review2.summary.timing.as_ref().unwrap().cache_hits >= 1,
        "expected cache hits on warm re-review"
    );
    assert!(warm_ms <= cold_ms + 500, "warm {}ms vs cold {}ms", warm_ms, cold_ms);

    let exported = export_annotated_pgn(&game, &review2);
    assert!(exported.contains("[Event \"TotoFish Review\"]"));
    assert!(exported.contains("[%eval"));

    let deep = deep_review_key_moments(&store, &svc, &game, &review2, 10, 2, 2, None, |_| {})
        .unwrap();
    assert!(deep.deep_reviewed);

    let stop = std::sync::atomic::AtomicBool::new(false);
    let snap = svc
        .stream_deep_dive(totofish_desktop::config::STARTING_FEN, Some(10), 2, &stop, |_| {})
        .unwrap();
    assert_eq!(snap.lines.len(), 2);

    let spar = svc
        .play_sparring_move(totofish_desktop::config::STARTING_FEN, 1400, false, 120, None)
        .unwrap();
    assert!(spar.uci.is_some());
    let spar_chud = svc
        .play_sparring_move(totofish_desktop::config::STARTING_FEN, 200, false, 120, None)
        .unwrap();
    assert!(spar_chud.uci.is_some());
    svc.close();
}

#[test]
fn test_opening_catalog_and_batch_import() {
    let catalog = opening_catalog();
    assert!(
        catalog.len() >= 3500,
        "expected >= 3500 embedded openings, got {}",
        catalog.len()
    );
    for vol in ['A', 'B', 'C', 'D', 'E'] {
        assert!(
            catalog.iter().any(|e| e.volume == vol),
            "missing ECO volume {}",
            vol
        );
    }

    assert_eq!(
        popular_opening_indices().len(),
        58,
        "expected all 58 curated popular opening PGNs to match catalog"
    );

    let families = opening_families();
    assert!(!families.is_empty());
    let caro: Vec<_> = catalog
        .iter()
        .filter(|e| e.family == "Caro-Kann Defense")
        .take(5)
        .collect();
    assert_eq!(caro.len(), 5);

    let hist = entry_moves_history(&caro[0].pgn);
    assert!(!hist.is_empty(), "expected at least 1 parsed ply");
    assert!(!hist[0].1.is_empty() && !hist[0].2.is_empty(), "expected uci and san on played ply");

    let store = Store::open_in_memory().unwrap();
    assert!(store.get_opening_favorites().unwrap().is_empty());
    let favs = vec![caro[0].pgn.clone(), caro[1].pgn.clone()];
    store.set_opening_favorites(&favs).unwrap();
    assert_eq!(store.get_opening_favorites().unwrap(), favs);

    let rep = store
        .create_repertoire("Caro Batch", "black", totofish_desktop::config::STARTING_FEN)
        .unwrap();
    let added1 = import_opening_entries(&store, rep.id, &caro).unwrap();
    assert!(added1 > 0, "expected newly imported nodes");

    let added2 = import_opening_entries(&store, rep.id, &caro).unwrap();
    assert_eq!(added2, 0, "re-importing identical lines should merge cleanly");
}

#[test]
fn test_bundled_icon_assets_decode() {
    let app_icon =
        eframe::icon_data::from_png_bytes(include_bytes!("../assets/icons/app_icon_256.png"))
            .expect("app_icon_256.png should decode");
    assert_eq!((app_icon.width, app_icon.height), (256, 256));

    let logo_dark =
        eframe::icon_data::from_png_bytes(include_bytes!("../assets/icons/logo_topbar_dark.png"))
            .expect("logo_topbar_dark.png should decode");
    assert_eq!((logo_dark.width, logo_dark.height), (128, 128));

    let logo_light =
        eframe::icon_data::from_png_bytes(include_bytes!("../assets/icons/logo_topbar_light.png"))
            .expect("logo_topbar_light.png should decode");
    assert_eq!((logo_light.width, logo_light.height), (128, 128));

    let ico = include_bytes!("../assets/icons/totofish.ico");
    assert!(ico.len() > 22);
    assert_eq!(&ico[0..4], &[0, 0, 1, 0], "valid ICO magic header");
    assert!(u16::from_le_bytes([ico[4], ico[5]]) >= 5);
}

#[test]
fn test_batch_upsert_and_incremental_store_helpers() {
    use totofish_desktop::models::ParsedGame;

    let store = Store::open_in_memory().unwrap();
    let sample_pgn = "[Event \"Live Chess\"]\n[Site \"Chess.com\"]\n[Date \"2025.01.01\"]\n[White \"palaci0s\"]\n[Black \"opponent\"]\n[Result \"1-0\"]\n\n1. e4 e5 2. Nf3 Nc6 1-0";

    let mut batch = Vec::new();
    for i in 0..50_i64 {
        let mut parsed = parse_pgn_games(sample_pgn, "chesscom").remove(0);
        parsed.external_id = Some(format!("https://www.chess.com/game/live/{}", 1000 + i));
        parsed.played_at = Some(format!("2025-01-01T00:{:02}:00+00:00", i % 60));
        parsed.pgn_hash = format!("batch-test-hash-{}", i);
        batch.push(parsed);
    }

    // verify single-transaction batch insert + deduplication
    let t0 = Instant::now();
    let (created, skipped, first_id) = store.upsert_games_batch(&batch).unwrap();
    let batch_ms = t0.elapsed().as_millis();
    assert_eq!(created, 50);
    assert_eq!(skipped, 0);
    assert!(first_id.is_some());

    let (created2, skipped2, _) = store.upsert_games_batch(&batch).unwrap();
    assert_eq!(created2, 0);
    assert_eq!(skipped2, 50);

    let known = store.list_known_external_ids("chesscom").unwrap();
    assert_eq!(known.len(), 50);
    assert!(known.contains("https://www.chess.com/game/live/1049"));
    assert_eq!(store.count_games().unwrap(), 50);

    let latest_ms = store.latest_played_at_ms("chesscom").unwrap();
    assert!(latest_ms.is_some());

    // compare against per-row upsert on a fresh db to confirm batch stays fast
    let store_single = Store::open_in_memory().unwrap();
    let t1 = Instant::now();
    for g in &batch {
        let _: &ParsedGame = g;
        store_single.upsert_game(g).unwrap();
    }
    let single_ms = t1.elapsed().as_millis();
    eprintln!(
        "[sqlite bench] 50 games: per-row={}ms, single-tx batch={}ms",
        single_ms, batch_ms
    );
}

#[test]
#[ignore = "live network benchmark against chess.com"]
fn bench_chesscom_incremental_vs_force_sync() {
    use totofish_desktop::importers::chesscom::fetch_chesscom_games_incremental;

    let store = Store::open_in_memory().unwrap();
    let t0 = Instant::now();
    let (games, cold_timings) =
        fetch_chesscom_games_incremental("palaci0s", Some(50), None, true).unwrap();
    let t_db0 = Instant::now();
    let (created, skipped, _) = store.upsert_games_batch(&games).unwrap();
    let db_ms = t_db0.elapsed().as_millis();
    let cold_total = t0.elapsed().as_millis();

    let known = store.list_known_external_ids("chesscom").unwrap();
    let t1 = Instant::now();
    let (games2, inc_timings) =
        fetch_chesscom_games_incremental("palaci0s", Some(50), Some(&known), false).unwrap();
    let (created2, skipped2, _) = store.upsert_games_batch(&games2).unwrap();
    let inc_total = t1.elapsed().as_millis();

    eprintln!(
        "[live chess.com bench] cold/force(50): total={}ms (fetch={}ms, parse={}ms, db={}ms, archives={}, created={}, skipped={})",
        cold_total,
        cold_timings.fetch_ms,
        cold_timings.parse_ms,
        db_ms,
        cold_timings.archives_fetched,
        created,
        skipped,
    );
    eprintln!(
        "[live chess.com bench] incremental(50): total={}ms (fetch={}ms, parse={}ms, archives={}, skipped_known={}, new={}, db_skipped={})",
        inc_total,
        inc_timings.fetch_ms,
        inc_timings.parse_ms,
        inc_timings.archives_fetched,
        inc_timings.skipped_known,
        created2,
        skipped2,
    );
}

