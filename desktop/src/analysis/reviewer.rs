use std::collections::{HashMap, HashSet};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Mutex;
use std::time::Instant;

use anyhow::{anyhow, Result};
use shakmaty::Position;

use crate::analysis::drills::extract_drills_from_review;
use crate::analysis::explainer::{explain_move, is_piece_sacrifice};
use crate::analysis::llm::narrate_move;
use crate::analysis::openings::detect_opening;
use crate::analysis::scoring::{
    clamp_cp_for_acpl, classify_move, compute_acpl, eval_to_win_pct, game_accuracy, move_accuracy,
    mover_win_pct,
};
use crate::chess_util::{
    count_non_king_pieces, format_pgn_clk, move_to_san, normalize_fen_key, parse_fen,
    terminal_white_score, uci_to_move,
};
use crate::config::{EngineSettings, ReviewMode};
use crate::db::store::{utc_now_iso, Store};
use crate::engine::uci::{BatchJob, StockfishService};
use crate::importers::pgn::parse_pgn_game;
use crate::models::{
    BaseMove, CachedEvalEntry, EngineLine, EstimatedElo, GameRecord, GameReview, KeyMoment,
    MoveReview, PhaseAccuracy, ReviewMeta, ReviewProgress, ReviewSummary, ReviewTiming,
    SidePhaseAccuracy,
};

const KEY_GRADES: &[&str] = &["brilliant", "great", "blunder", "missed_win", "mistake"];
const BOOK_SANITY_NODES: u64 = 8_000;
const MICRO_BATCH_SIZE: usize = 4;
const PASS2_BATCH_SIZE: usize = 2;

#[derive(Debug, Clone)]
pub struct ReviewProfile {
    pub mode: ReviewMode,
    pub depth: u32,
    pub node_limit: Option<u64>,
    pub pass2_depth: u32,
    pub pass2_nodes: u64,
}

pub fn resolve_review_profile(
    mode: ReviewMode,
    depth_override: Option<u32>,
) -> ReviewProfile {
    let preset = mode.preset();
    let target_depth = depth_override.unwrap_or(preset.depth);
    let pass2_depth = target_depth.min(preset.pass2_depth);
    ReviewProfile {
        mode,
        depth: target_depth,
        node_limit: preset.node_limit,
        pass2_depth,
        pass2_nodes: preset.pass2_nodes,
    }
}

fn cache_satisfies(
    entry: &CachedEvalEntry,
    depth: u32,
    multipv: usize,
    node_limit: Option<u64>,
) -> bool {
    if entry.lines.is_empty() || (entry.multipv as usize) < multipv {
        return false;
    }
    if let Some(nl) = node_limit {
        entry.depth >= depth || entry.nodes >= ((nl as f64) * 0.85) as u64
    } else {
        entry.depth >= depth
    }
}

fn merge_pass2_lines(pass1: &[EngineLine], pass2: &[EngineLine]) -> Vec<EngineLine> {
    if pass2.is_empty() {
        return pass1.to_vec();
    }
    if pass1.is_empty() {
        return pass2.to_vec();
    }
    let p1 = &pass1[0];
    let p2 = &pass2[0];
    let keep_p1 = p1.depth > p2.depth || (p1.depth == p2.depth && p1.nodes >= p2.nodes);
    let top = if keep_p1 { p1 } else { p2 };
    let top_move = top.pv.first().map(String::as_str);
    let mut merged = vec![top.clone()];
    for cand in pass2 {
        let cm = cand.pv.first().map(String::as_str);
        if cm.is_some() && cm != top_move {
            merged.push(cand.clone());
            break;
        }
    }
    if merged.len() == 1 && pass1.len() > 1 {
        merged.push(pass1[1].clone());
    }
    merged
}

fn mover_mate(mate_white: Option<i32>, is_white: bool) -> Option<i32> {
    mate_white.map(|m| if is_white { m } else { -m })
}

fn move_phase(mv: &MoveReview, book_ply: usize) -> &'static str {
    if mv.ply <= book_ply.max(20) {
        return "opening";
    }
    if count_non_king_pieces(&mv.fen_before) <= 6 || mv.ply > 60 {
        "endgame"
    } else {
        "middlegame"
    }
}

fn estimate_perf_elo(accuracy: f64, opp_elo: Option<i32>) -> i32 {
    if let Some(opp) = opp_elo.filter(|&e| e > 0) {
        let raw = opp as f64 + (accuracy - 75.0) * 18.0;
        let rounded = (raw / 10.0).round() * 10.0;
        return rounded.clamp(400.0, 3200.0) as i32;
    }
    let est = 400.0 + (accuracy.clamp(0.0, 100.0) / 100.0).powf(1.65) * 2400.0;
    let rounded = (est / 10.0).round() * 10.0;
    rounded.clamp(400.0, 2800.0) as i32
}

fn build_move_record(
    meta: &BaseMove,
    lines_before: &[EngineLine],
    lines_after: &[EngineLine],
    is_book: bool,
    opening_name: &str,
    analyzed_depth: u32,
) -> MoveReview {
    let is_white = meta.color == "white";
    let board_before = parse_fen(&meta.fen_before).unwrap_or_default();
    let played_move = uci_to_move(&board_before, &meta.uci);

    let top_before = lines_before.first();
    let second_before = lines_before.get(1);
    let top_after = lines_after.first();

    let eval_before_cp = top_before.and_then(|l| l.cp);
    let mate_before = top_before.and_then(|l| l.mate);
    let eval_after_cp = top_after.and_then(|l| l.cp);
    let mate_after = top_after.and_then(|l| l.mate);

    let win_before = mover_win_pct(eval_to_win_pct(eval_before_cp, mate_before), is_white);
    let win_after = mover_win_pct(eval_to_win_pct(eval_after_cp, mate_after), is_white);
    let win_loss = (win_before - win_after).max(0.0);
    let acc = move_accuracy(win_before, win_after);

    let best_uci = top_before.and_then(|l| l.pv.first().cloned());
    let mut best_move_obj = None;
    let mut best_san = None;
    if let Some(ref bu) = best_uci {
        if let Some(bm) = uci_to_move(&board_before, bu) {
            best_san = Some(move_to_san(&board_before, bm));
            best_move_obj = Some(bm);
        }
    }

    let second_best_uci = second_before.and_then(|l| l.pv.first().cloned());
    let second_best_win_pct = second_before
        .map(|s| mover_win_pct(eval_to_win_pct(s.cp, s.mate), is_white));
    let pv_gap = second_best_win_pct
        .map(|sw| (win_before - sw).max(0.0))
        .unwrap_or(0.0);

    let mate_before_m = mover_mate(mate_before, is_white);
    let mate_after_m = mover_mate(mate_after, is_white);
    let allows_mate = mate_after_m.map(|m| m < 0).unwrap_or(false)
        && mate_before_m.map(|m| m >= 0).unwrap_or(true);
    // named blunder lines appear in ECO TSVs, so never excuse forced mates or big drops as book
    let effective_book = is_book && !allows_mate && win_loss <= 10.0;

    let best_pv = top_before.map(|l| l.pv.clone()).unwrap_or_default();
    let mut played_pv = vec![meta.uci.clone()];
    if let Some(ta) = top_after {
        played_pv.extend(ta.pv.iter().cloned());
    }

    let sacrifice = match played_move {
        Some(pm) if !effective_book => is_piece_sacrifice(&board_before, pm, &played_pv),
        _ => false,
    };

    let classification = classify_move(
        &meta.uci,
        best_uci.as_deref(),
        win_before,
        win_after,
        mate_before_m,
        mate_after_m,
        pv_gap,
        effective_book,
        sacrifice,
    );

    let (headline, explanation, tags) = if let Some(pm) = played_move {
        let exp = explain_move(
            &board_before,
            pm,
            best_move_obj,
            &best_pv,
            &played_pv,
            classification,
            eval_before_cp,
            mate_before_m,
            eval_after_cp,
            mate_after_m,
            win_loss,
            pv_gap,
            if opening_name.is_empty() {
                None
            } else {
                Some(opening_name)
            },
        );
        (exp.headline, exp.detail, exp.tags)
    } else {
        (
            "Move review".to_string(),
            String::new(),
            Vec::new(),
        )
    };

    MoveReview {
        ply: meta.ply,
        move_number: meta.move_number,
        color: meta.color.clone(),
        san: meta.san.clone(),
        uci: meta.uci.clone(),
        fen_before: meta.fen_before.clone(),
        fen_after: meta.fen_after.clone(),
        fen_key: Some(normalize_fen_key(&meta.fen_before)),
        clock_seconds: meta.clock_seconds,
        time_spent_seconds: meta.time_spent_seconds,
        eval_before_cp,
        mate_before,
        eval_after_cp,
        mate_after,
        win_pct_before: (win_before * 100.0).round() / 100.0,
        win_pct_after: (win_after * 100.0).round() / 100.0,
        win_loss: (win_loss * 100.0).round() / 100.0,
        move_accuracy: (acc * 10.0).round() / 10.0,
        best_uci,
        best_san,
        second_best_uci,
        second_best_win_pct: second_best_win_pct.map(|v| (v * 100.0).round() / 100.0),
        best_pv,
        played_pv,
        classification: classification.to_string(),
        headline,
        explanation,
        tactical_tags: tags,
        analyzed_depth,
    }
}

struct SideAcc {
    wins: Vec<f64>,
    accs: Vec<f64>,
    cp_losses: Vec<i32>,
    counts: HashMap<String, usize>,
    opening: Vec<f64>,
    middlegame: Vec<f64>,
    endgame: Vec<f64>,
}

impl SideAcc {
    fn new() -> Self {
        Self {
            wins: Vec::new(),
            accs: Vec::new(),
            cp_losses: Vec::new(),
            counts: HashMap::new(),
            opening: Vec::new(),
            middlegame: Vec::new(),
            endgame: Vec::new(),
        }
    }
}

fn phase_avg(vals: &[f64]) -> Option<f64> {
    if vals.is_empty() {
        None
    } else {
        Some(((vals.iter().sum::<f64>() / vals.len() as f64) * 10.0).round() / 10.0)
    }
}

pub fn summarize_moves(
    moves: &[MoveReview],
    book_ply: usize,
    white_elo: Option<i32>,
    black_elo: Option<i32>,
) -> (f64, f64, f64, f64, ReviewSummary) {
    let mut white = SideAcc::new();
    let mut black = SideAcc::new();

    for m in moves {
        let is_white = m.color == "white";
        let side = if is_white { &mut white } else { &mut black };
        *side.counts.entry(m.classification.clone()).or_insert(0) += 1;
        if m.classification == "book" {
            continue;
        }
        side.wins.push(m.win_pct_before);
        side.accs.push(m.move_accuracy);
        match move_phase(m, book_ply) {
            "opening" => side.opening.push(m.move_accuracy),
            "endgame" => side.endgame.push(m.move_accuracy),
            _ => side.middlegame.push(m.move_accuracy),
        }
        let before_cp = clamp_cp_for_acpl(m.eval_before_cp, m.mate_before);
        let after_cp = clamp_cp_for_acpl(m.eval_after_cp, m.mate_after);
        let loss = if is_white {
            before_cp - after_cp
        } else {
            after_cp - before_cp
        };
        side.cp_losses.push(loss.max(0));
    }

    let white_acc = if white.accs.is_empty() {
        100.0
    } else {
        game_accuracy(&white.wins, &white.accs)
    };
    let black_acc = if black.accs.is_empty() {
        100.0
    } else {
        game_accuracy(&black.wins, &black.accs)
    };
    let white_acpl = compute_acpl(&white.cp_losses);
    let black_acpl = compute_acpl(&black.cp_losses);

    let mut key_candidates: Vec<&MoveReview> = moves
        .iter()
        .filter(|m| KEY_GRADES.contains(&m.classification.as_str()))
        .collect();
    key_candidates.sort_by(|a, b| {
        let pa = if matches!(a.classification.as_str(), "brilliant" | "blunder") {
            0
        } else {
            1
        };
        let pb = if matches!(b.classification.as_str(), "brilliant" | "blunder") {
            0
        } else {
            1
        };
        pa.cmp(&pb).then_with(|| b.win_loss.total_cmp(&a.win_loss))
    });
    key_candidates.truncate(8);

    let key_moments = key_candidates
        .into_iter()
        .map(|m| KeyMoment {
            ply: m.ply,
            move_number: m.move_number,
            color: m.color.clone(),
            san: m.san.clone(),
            classification: m.classification.clone(),
            win_loss: m.win_loss,
            headline: m.headline.clone(),
        })
        .collect();

    let summary = ReviewSummary {
        white: white.counts,
        black: black.counts,
        key_moments,
        phase_accuracy: Some(SidePhaseAccuracy {
            white: PhaseAccuracy {
                opening: phase_avg(&white.opening),
                middlegame: phase_avg(&white.middlegame),
                endgame: phase_avg(&white.endgame),
            },
            black: PhaseAccuracy {
                opening: phase_avg(&black.opening),
                middlegame: phase_avg(&black.middlegame),
                endgame: phase_avg(&black.endgame),
            },
        }),
        estimated_elo: Some(EstimatedElo {
            white: estimate_perf_elo(white_acc, black_elo),
            black: estimate_perf_elo(black_acc, white_elo),
        }),
        timing: None,
    };
    (white_acc, black_acc, white_acpl, black_acpl, summary)
}

#[allow(clippy::too_many_arguments)]
pub fn review_game(
    store: &Store,
    engine: &StockfishService,
    settings: &EngineSettings,
    game: &GameRecord,
    mode: ReviewMode,
    depth_override: Option<u32>,
    cancel: Option<&AtomicBool>,
    mut on_progress: impl FnMut(ReviewProgress) + Send,
) -> Result<(GameReview, usize)> {
    let t0 = Instant::now();
    let parsed = parse_pgn_game(&game.pgn, &game.source, None)
        .ok_or_else(|| anyhow!("Game PGN contains no playable moves."))?;
    let moves_meta = parsed.moves;
    if moves_meta.is_empty() {
        return Err(anyhow!("Game PGN contains no playable moves."));
    }

    let profile = resolve_review_profile(mode, depth_override);
    let opening = detect_opening(&moves_meta);
    let total = moves_meta.len();

    let mut fens: Vec<String> = moves_meta.iter().map(|m| m.fen_before.clone()).collect();
    fens.push(moves_meta[total - 1].fen_after.clone());
    let fen_keys: Vec<String> = fens.iter().map(|f| normalize_fen_key(f)).collect();

    let mut terminal_lines: HashMap<usize, Vec<EngineLine>> = HashMap::new();
    let mut forced_moves: HashMap<usize, (String, String)> = HashMap::new();
    let mut key_to_indices: HashMap<String, Vec<usize>> = HashMap::new();
    let mut legal_counts: HashMap<String, usize> = HashMap::new();

    for (idx, fen) in fens.iter().enumerate() {
        let board = parse_fen(fen)?;
        if board.is_game_over() {
            let (cp, mate) = terminal_white_score(&board);
            terminal_lines.insert(
                idx,
                vec![EngineLine {
                    multipv: 1,
                    cp,
                    mate,
                    depth: 0,
                    seldepth: 0,
                    nodes: 0,
                    nps: 0,
                    pv: Vec::new(),
                    san_pv: Vec::new(),
                }],
            );
            continue;
        }
        let legal = board.legal_moves();
        let lc = legal.len();
        let fk = fen_keys[idx].clone();
        legal_counts.insert(fk.clone(), lc);
        if idx < total && lc == 1 {
            let only = legal[0];
            forced_moves.insert(
                idx,
                (
                    only.to_uci(shakmaty::CastlingMode::Standard).to_string(),
                    move_to_san(&board, only),
                ),
            );
            continue;
        }
        key_to_indices.entry(fk).or_default().push(idx);
    }

    let unique_keys: Vec<String> = key_to_indices.keys().cloned().collect();
    let cached_rows = store
        .get_position_evals_batch(&unique_keys)
        .unwrap_or_default();

    let mut lines_by_key: HashMap<String, Vec<EngineLine>> = HashMap::new();
    let mut book_only_keys: HashSet<String> = HashSet::new();
    let mut uncached_keys: Vec<String> = Vec::new();
    let mut cache_hits = 0usize;

    for (fk, indices) in &key_to_indices {
        let all_book = opening.book_ply > 0 && indices.iter().all(|&i| i < opening.book_ply);
        let (req_d, req_n) = if all_book {
            book_only_keys.insert(fk.clone());
            (profile.depth.min(10), Some(6_000))
        } else {
            (profile.depth, profile.node_limit)
        };
        if let Some(entry) = cached_rows.get(fk) {
            if cache_satisfies(entry, req_d, 1, req_n) {
                lines_by_key.insert(fk.clone(), entry.lines.clone());
                cache_hits += 1;
                continue;
            }
        }
        uncached_keys.push(fk.clone());
    }

    // sort backward by latest occurrence so consecutive moves stay warm in one worker's TT
    uncached_keys.sort_by(|a, b| {
        let ma = key_to_indices[a].iter().max().copied().unwrap_or(0);
        let mb = key_to_indices[b].iter().max().copied().unwrap_or(0);
        mb.cmp(&ma)
    });

    let done_counter = Mutex::new(cache_hits + terminal_lines.len() + forced_moves.len());
    let mut total_steps = (key_to_indices.len() + terminal_lines.len() + forced_moves.len()).max(1);
    let progress_cb = Mutex::new(&mut on_progress);

    let emit = |cur: usize, tot: usize, label: Option<String>| {
        let pct = ((cur.min(tot) as f64 / tot.max(1) as f64) * 1000.0).round() / 10.0;
        let mut cb = progress_cb.lock().unwrap_or_else(|e| e.into_inner());
        cb(ReviewProgress {
            done: cur.min(tot),
            total: tot,
            percent: pct,
            label,
        });
    };

    let init_done = *done_counter.lock().unwrap_or_else(|e| e.into_inner());
    if init_done > 0 {
        emit(init_done, total_steps, None);
    }

    let mut evaluated_keys: HashSet<String> = HashSet::new();
    if !uncached_keys.is_empty() {
        if cancel.map(|c| c.load(Ordering::Relaxed)).unwrap_or(false) {
            return Err(anyhow!("Review cancelled."));
        }
        let pass1_jobs: Vec<BatchJob> = uncached_keys
            .iter()
            .map(|fk| {
                let rep_fen = fens[key_to_indices[fk][0]].clone();
                if book_only_keys.contains(fk) {
                    BatchJob {
                        key: fk.clone(),
                        fen: rep_fen,
                        depth: profile.depth.min(12),
                        multipv: 1,
                        node_limit: Some(BOOK_SANITY_NODES),
                    }
                } else {
                    BatchJob {
                        key: fk.clone(),
                        fen: rep_fen,
                        depth: profile.depth,
                        multipv: 1,
                        node_limit: profile.node_limit,
                    }
                }
            })
            .collect();
        let batches: Vec<Vec<BatchJob>> = pass1_jobs
            .chunks(MICRO_BATCH_SIZE)
            .map(|c| c.to_vec())
            .collect();
        let pass1_res = engine.analyze_batch(
            batches,
            cancel,
            Some(&|_k, _l| {
                let cur = {
                    let mut d = done_counter.lock().unwrap_or_else(|e| e.into_inner());
                    *d += 1;
                    *d
                };
                emit(cur, total_steps, Some("Pass 1".to_string()));
            }),
        )?;
        if cancel.map(|c| c.load(Ordering::Relaxed)).unwrap_or(false) {
            return Err(anyhow!("Review cancelled."));
        }
        for (fk, lines) in pass1_res {
            lines_by_key.insert(fk.clone(), lines);
            evaluated_keys.insert(fk);
        }
    }

    let mut positions: HashMap<usize, Vec<EngineLine>> = HashMap::new();
    for idx in 0..=total {
        if let Some(tl) = terminal_lines.get(&idx) {
            positions.insert(idx, tl.clone());
        } else if !forced_moves.contains_key(&idx) {
            positions.insert(idx, lines_by_key.get(&fen_keys[idx]).cloned().unwrap_or_default());
        }
    }

    // propagate forced single-legal-move evals backward from child position
    for idx in (0..total).rev() {
        let Some((forced_uci, forced_san)) = forced_moves.get(&idx) else {
            continue;
        };
        let child = positions.get(&(idx + 1)).cloned().unwrap_or_default();
        if let Some(ctop) = child.first() {
            let mut pv = vec![forced_uci.clone()];
            pv.extend(ctop.pv.iter().take(9).cloned());
            let mut san_pv = vec![forced_san.clone()];
            san_pv.extend(ctop.san_pv.iter().take(9).cloned());
            positions.insert(
                idx,
                vec![EngineLine {
                    multipv: 1,
                    cp: ctop.cp,
                    mate: ctop.mate,
                    depth: ctop.depth,
                    seldepth: ctop.seldepth,
                    nodes: ctop.nodes,
                    nps: ctop.nps,
                    pv,
                    san_pv,
                }],
            );
        } else {
            positions.insert(idx, Vec::new());
        }
    }

    // pass 2: selective MultiPV=2 only on blunder/sacrifice/tactical candidates
    let mut pass2_keys: Vec<String> = Vec::new();
    let mut seen_pass2: HashSet<String> = HashSet::new();
    let mut prev_win_loss = 0.0f64;

    for (idx, meta) in moves_meta.iter().enumerate() {
        let fk = &fen_keys[idx];
        if forced_moves.contains_key(&idx)
            || terminal_lines.contains_key(&idx)
            || legal_counts.get(fk).copied().unwrap_or(0) < 2
        {
            prev_win_loss = 0.0;
            continue;
        }
        let cur_lines = positions.get(&idx).cloned().unwrap_or_default();
        if cur_lines.len() >= 2 {
            if let (Some(cb), Some(ca)) = (
                cur_lines.first(),
                positions.get(&(idx + 1)).and_then(|v| v.first()),
            ) {
                let is_w = meta.color == "white";
                let wb = mover_win_pct(eval_to_win_pct(cb.cp, cb.mate), is_w);
                let wa = mover_win_pct(eval_to_win_pct(ca.cp, ca.mate), is_w);
                prev_win_loss = (wb - wa).max(0.0);
            }
            continue;
        }
        if seen_pass2.contains(fk) {
            continue;
        }

        let (Some(top_before), Some(top_after)) = (
            cur_lines.first(),
            positions.get(&(idx + 1)).and_then(|v| v.first()),
        ) else {
            continue;
        };

        let is_white = meta.color == "white";
        let win_before = mover_win_pct(eval_to_win_pct(top_before.cp, top_before.mate), is_white);
        let win_after = mover_win_pct(eval_to_win_pct(top_after.cp, top_after.mate), is_white);
        let win_loss = (win_before - win_after).max(0.0);
        let mate_before_m = mover_mate(top_before.mate, is_white);
        let mate_after_m = mover_mate(top_after.mate, is_white);
        let allows_mate = mate_after_m.map(|m| m < 0).unwrap_or(false)
            && mate_before_m.map(|m| m >= 0).unwrap_or(true);
        let is_book = meta.ply <= opening.book_ply;
        let is_top = top_before
            .pv
            .first()
            .map(|b| b == &meta.uci)
            .unwrap_or(false);

        let mut need_mpv2 = false;
        if win_loss >= 8.0 || allows_mate {
            need_mpv2 = true;
        } else if !is_book && (is_top || win_loss <= 1.5) {
            if let Ok(board_before) = parse_fen(&meta.fen_before) {
                if let Some(played_mv) = uci_to_move(&board_before, &meta.uci) {
                    let mut played_pv = vec![meta.uci.clone()];
                    played_pv.extend(top_after.pv.iter().cloned());
                    if win_before < 85.0
                        && win_after >= 55.0
                        && is_piece_sacrifice(&board_before, played_mv, &played_pv)
                    {
                        need_mpv2 = true;
                    } else if is_top && win_before < 90.0 {
                        let gives_check = {
                            let mut tmp = board_before.clone();
                            tmp.play_unchecked(played_mv);
                            tmp.is_check()
                        };
                        if played_mv.is_capture() || gives_check || prev_win_loss >= 8.0 {
                            need_mpv2 = true;
                        }
                    }
                }
            }
        }

        prev_win_loss = win_loss;
        if !need_mpv2 {
            continue;
        }

        if let Some(entry) = cached_rows.get(fk) {
            if cache_satisfies(entry, profile.pass2_depth, 2, Some(profile.pass2_nodes)) {
                let merged =
                    merge_pass2_lines(lines_by_key.get(fk).map(Vec::as_slice).unwrap_or(&[]), &entry.lines);
                lines_by_key.insert(fk.clone(), merged.clone());
                for &occ in &key_to_indices[fk] {
                    positions.insert(occ, merged.clone());
                }
                seen_pass2.insert(fk.clone());
                continue;
            }
        }

        seen_pass2.insert(fk.clone());
        pass2_keys.push(fk.clone());
    }

    if !pass2_keys.is_empty() {
        if cancel.map(|c| c.load(Ordering::Relaxed)).unwrap_or(false) {
            return Err(anyhow!("Review cancelled."));
        }
        total_steps += pass2_keys.len();
        let pass2_jobs: Vec<BatchJob> = pass2_keys
            .iter()
            .map(|fk| BatchJob {
                key: fk.clone(),
                fen: fens[key_to_indices[fk][0]].clone(),
                depth: profile.pass2_depth,
                multipv: 2,
                node_limit: Some(profile.pass2_nodes),
            })
            .collect();
        let batches: Vec<Vec<BatchJob>> = pass2_jobs
            .chunks(PASS2_BATCH_SIZE)
            .map(|c| c.to_vec())
            .collect();
        let pass2_res = engine.analyze_batch(
            batches,
            cancel,
            Some(&|_k, _l| {
                let cur = {
                    let mut d = done_counter.lock().unwrap_or_else(|e| e.into_inner());
                    *d += 1;
                    *d
                };
                emit(cur, total_steps, Some("Pass 2 (MultiPV=2)".to_string()));
            }),
        )?;
        if cancel.map(|c| c.load(Ordering::Relaxed)).unwrap_or(false) {
            return Err(anyhow!("Review cancelled."));
        }
        for (fk, p2_lines) in pass2_res {
            let merged = merge_pass2_lines(lines_by_key.get(&fk).map(Vec::as_slice).unwrap_or(&[]), &p2_lines);
            lines_by_key.insert(fk.clone(), merged.clone());
            evaluated_keys.insert(fk.clone());
            for &occ in &key_to_indices[&fk] {
                positions.insert(occ, merged.clone());
            }
        }
    }

    let mut move_reviews: Vec<MoveReview> = Vec::with_capacity(total);
    for (idx, meta) in moves_meta.iter().enumerate() {
        let is_book = meta.ply <= opening.book_ply;
        let lb = positions.get(&idx).map(Vec::as_slice).unwrap_or(&[]);
        let la = positions.get(&(idx + 1)).map(Vec::as_slice).unwrap_or(&[]);
        let actual_depth = lb
            .first()
            .filter(|l| l.depth > 0)
            .map(|l| l.depth)
            .unwrap_or(profile.depth);
        move_reviews.push(build_move_record(
            meta,
            lb,
            la,
            is_book,
            &opening.name,
            actual_depth,
        ));
    }

    // persist newly evaluated positions into the non-downgrading position_evals cache
    let eng_name = engine.engine_name();
    if !evaluated_keys.is_empty() {
        let now = utc_now_iso();
        let mut cache_entries = Vec::new();
        for fk in &evaluated_keys {
            let Some(lines) = lines_by_key.get(fk) else {
                continue;
            };
            let Some(top) = lines.first() else {
                continue;
            };
            if top.depth == 0 && top.pv.is_empty() {
                continue;
            }
            cache_entries.push(CachedEvalEntry {
                fen_key: fk.clone(),
                engine_name: eng_name.clone(),
                depth: top.depth,
                nodes: lines.iter().map(|l| l.nodes).max().unwrap_or(0),
                multipv: lines.len() as u32,
                lines: lines.clone(),
                updated_at: now.clone(),
            });
        }
        let _ = store.save_position_evals_batch(&cache_entries);
    }

    if settings.llm_enabled && settings.llm_auto_key_moments {
        let mut order: Vec<usize> = move_reviews
            .iter()
            .enumerate()
            .filter(|(_, m)| KEY_GRADES.contains(&m.classification.as_str()))
            .map(|(i, _)| i)
            .collect();
        order.sort_by(|&a, &b| move_reviews[b].win_loss.total_cmp(&move_reviews[a].win_loss));
        order.truncate(5);
        for idx in order {
            if cancel.map(|c| c.load(Ordering::Relaxed)).unwrap_or(false) {
                break;
            }
            let op_name = if opening.name.is_empty() {
                None
            } else {
                Some(opening.name.as_str())
            };
            if let Ok((hl, exp)) = narrate_move(settings, &move_reviews[idx], op_name, false) {
                move_reviews[idx].headline = hl;
                move_reviews[idx].explanation = exp;
            }
        }
    }

    let (white_acc, black_acc, white_acpl, black_acpl, mut summary) =
        summarize_moves(&move_reviews, opening.book_ply, game.white_elo, game.black_elo);

    let depths: Vec<u32> = move_reviews
        .iter()
        .map(|m| m.analyzed_depth)
        .filter(|&d| d > 0)
        .collect();
    let avg_depth = if depths.is_empty() {
        profile.depth as f64
    } else {
        ((depths.iter().map(|&d| d as f64).sum::<f64>() / depths.len() as f64) * 10.0).round() / 10.0
    };
    summary.timing = Some(ReviewTiming {
        elapsed_ms: t0.elapsed().as_millis() as u64,
        mode: profile.mode.as_str().to_string(),
        target_depth: profile.depth,
        node_limit: profile.node_limit,
        avg_depth,
        cache_hits,
        forced_skips: forced_moves.len(),
        pass2_positions: pass2_keys.len(),
        workers: engine.review_workers(),
    });

    let eco = if !opening.eco.is_empty() {
        opening.eco.clone()
    } else {
        game.eco.clone().unwrap_or_default()
    };
    let opening_name = if !opening.name.is_empty() {
        opening.name.clone()
    } else {
        game.opening_name.clone().unwrap_or_default()
    };

    let meta = ReviewMeta {
        engine_name: eng_name,
        depth: profile.depth,
        multipv: 2,
        book_ply: opening.book_ply,
        eco,
        opening_name,
        white_accuracy: white_acc,
        black_accuracy: black_acc,
        white_acpl,
        black_acpl,
        summary,
        deep_reviewed: false,
    };

    let review_id = store.save_review(game.id, &meta, &move_reviews)?;
    let saved = store
        .get_latest_review(game.id)?
        .ok_or_else(|| anyhow!("Failed to load saved review #{}", review_id))?;

    let candidates = extract_drills_from_review(game, &saved, None, 8.0);
    let mut drills_created = 0usize;
    for c in candidates {
        if let Ok((_, created)) = store.upsert_drill(&c) {
            if created {
                drills_created += 1;
            }
        }
    }

    Ok((saved, drills_created))
}

#[allow(clippy::too_many_arguments)]
pub fn deep_review_key_moments(
    store: &Store,
    engine: &StockfishService,
    game: &GameRecord,
    review: &GameReview,
    depth: u32,
    multipv: usize,
    max_positions: usize,
    cancel: Option<&AtomicBool>,
    mut on_progress: impl FnMut(ReviewProgress) + Send,
) -> Result<GameReview> {
    let mut candidates: Vec<&MoveReview> = review
        .moves
        .iter()
        .filter(|m| KEY_GRADES.contains(&m.classification.as_str()) && m.classification != "book")
        .collect();
    candidates.sort_by(|a, b| {
        let pa = if matches!(a.classification.as_str(), "blunder" | "missed_win" | "brilliant") {
            0
        } else {
            1
        };
        let pb = if matches!(b.classification.as_str(), "blunder" | "missed_win" | "brilliant") {
            0
        } else {
            1
        };
        pa.cmp(&pb).then_with(|| b.win_loss.total_cmp(&a.win_loss))
    });
    if candidates.is_empty() {
        candidates = review
            .moves
            .iter()
            .filter(|m| m.classification != "book")
            .collect();
        candidates.sort_by(|a, b| b.win_loss.total_cmp(&a.win_loss));
        candidates.truncate(review.moves.len().min(4));
    } else {
        candidates.truncate(max_positions);
    }

    let selected_plies: Vec<usize> = candidates.iter().map(|m| m.ply).collect();
    let mut unique_fens: Vec<String> = Vec::new();
    let mut seen: HashSet<String> = HashSet::new();
    for m in &candidates {
        for f in [&m.fen_before, &m.fen_after] {
            if seen.insert(f.clone()) {
                unique_fens.push(f.clone());
            }
        }
    }

    let total_fens = unique_fens.len().max(1);
    let done = Mutex::new(0usize);
    let cb_mutex = Mutex::new(&mut on_progress);
    let jobs: Vec<BatchJob> = unique_fens
        .iter()
        .map(|f| BatchJob {
            key: f.clone(),
            fen: f.clone(),
            depth,
            multipv,
            node_limit: None,
        })
        .collect();
    let batches: Vec<Vec<BatchJob>> = jobs.chunks(PASS2_BATCH_SIZE).map(|c| c.to_vec()).collect();
    let evals = engine.analyze_batch(
        batches,
        cancel,
        Some(&|_k, _l| {
            let cur = {
                let mut d = done.lock().unwrap_or_else(|e| e.into_inner());
                *d += 1;
                *d
            };
            let pct = ((cur.min(total_fens) as f64 / total_fens as f64) * 1000.0).round() / 10.0;
            let mut cb = cb_mutex.lock().unwrap_or_else(|e| e.into_inner());
            cb(ReviewProgress {
                done: cur.min(total_fens),
                total: total_fens,
                percent: pct,
                label: Some("Smart Deep Review".to_string()),
            });
        }),
    )?;

    let eng_name = engine.engine_name();
    for (fen, lines) in &evals {
        let _ = store.save_deep_eval(fen, &eng_name, depth, multipv as u32, lines);
    }

    let opening_name = review.opening_name.as_deref().unwrap_or("");
    let mut all_moves = review.moves.clone();
    for ply in selected_plies {
        if let Some(slot) = all_moves.iter_mut().find(|m| m.ply == ply) {
            let meta = BaseMove {
                ply: slot.ply,
                move_number: slot.move_number,
                color: slot.color.clone(),
                san: slot.san.clone(),
                uci: slot.uci.clone(),
                fen_before: slot.fen_before.clone(),
                fen_after: slot.fen_after.clone(),
                clock_seconds: slot.clock_seconds,
                time_spent_seconds: slot.time_spent_seconds,
            };
            let lb = evals.get(&slot.fen_before).map(Vec::as_slice).unwrap_or(&[]);
            let la = evals.get(&slot.fen_after).map(Vec::as_slice).unwrap_or(&[]);
            *slot = build_move_record(&meta, lb, la, false, opening_name, depth);
        }
    }

    let (white_acc, black_acc, white_acpl, black_acpl, mut summary) =
        summarize_moves(&all_moves, review.book_ply, game.white_elo, game.black_elo);
    summary.timing = review.summary.timing.clone();

    store.update_move_reviews(
        review.id,
        &all_moves,
        &summary,
        white_acc,
        black_acc,
        white_acpl,
        black_acpl,
        true,
    )?;

    let updated = store
        .get_latest_review(game.id)?
        .ok_or_else(|| anyhow!("Failed to reload deep-reviewed game."))?;

    for c in extract_drills_from_review(game, &updated, None, 8.0) {
        let _ = store.upsert_drill(&c);
    }

    Ok(updated)
}

fn nag_for_grade(classification: &str) -> Option<&'static str> {
    match classification {
        "brilliant" => Some("$3"),
        "great" => Some("$1"),
        "inaccuracy" => Some("$6"),
        "mistake" | "missed_win" => Some("$2"),
        "blunder" => Some("$4"),
        _ => None,
    }
}

fn fmt_pgn_eval(cp: Option<i32>, mate: Option<i32>) -> Option<String> {
    if let Some(m) = mate {
        return Some(format!("#{}", m));
    }
    cp.map(|c| format!("{:.2}", c as f64 / 100.0))
}

fn sanitize_comment(s: &str) -> String {
    s.replace('{', "(").replace('}', ")").trim().to_string()
}

pub fn export_annotated_pgn(game: &GameRecord, review: &GameReview) -> String {
    let mut headers = vec![
        "[Event \"TotoFish Review\"]".to_string(),
        format!(
            "[Site \"{}\"]",
            game.url
                .as_deref()
                .unwrap_or(game.source.as_str())
                .replace('"', "\\\"")
        ),
    ];
    if let Some(ref pa) = game.played_at {
        if pa.len() >= 10 {
            headers.push(format!("[Date \"{}\"]", pa[..10].replace('-', ".")));
        }
    }
    headers.push(format!("[White \"{}\"]", game.white_player.replace('"', "\\\"")));
    headers.push(format!("[Black \"{}\"]", game.black_player.replace('"', "\\\"")));
    if let Some(e) = game.white_elo {
        headers.push(format!("[WhiteElo \"{}\"]", e));
    }
    if let Some(e) = game.black_elo {
        headers.push(format!("[BlackElo \"{}\"]", e));
    }
    if let Some(ref tc) = game.time_control {
        headers.push(format!("[TimeControl \"{}\"]", tc.replace('"', "\\\"")));
    }
    if let Some(ref eco) = review.eco.as_ref().or(game.eco.as_ref()) {
        if !eco.is_empty() {
            headers.push(format!("[ECO \"{}\"]", eco));
        }
    }
    if let Some(ref op) = review.opening_name.as_ref().or(game.opening_name.as_ref()) {
        if !op.is_empty() {
            headers.push(format!("[Opening \"{}\"]", op.replace('"', "\\\"")));
        }
    }
    headers.push(format!("[Result \"{}\"]", game.result));
    headers.push(format!(
        "[Annotator \"TotoFish ({} d{})\"]",
        review.engine_name, review.depth
    ));

    let mut body = String::new();
    for (idx, m) in review.moves.iter().enumerate() {
        if idx > 0 {
            body.push(' ');
        }
        if m.color == "white" {
            body.push_str(&format!("{}. {}", m.move_number, m.san));
        } else if idx == 0 {
            body.push_str(&format!("{}... {}", m.move_number, m.san));
        } else {
            body.push_str(&m.san);
        }
        if let Some(nag) = nag_for_grade(&m.classification) {
            body.push(' ');
            body.push_str(nag);
        }

        let mut comments = Vec::new();
        if let Some(ev) = fmt_pgn_eval(m.eval_after_cp, m.mate_after) {
            comments.push(format!("[%eval {}]", ev));
        }
        if let Some(clk) = m.clock_seconds {
            comments.push(format!("[%clk {}]", format_pgn_clk(clk)));
        }
        if matches!(
            m.classification.as_str(),
            "brilliant" | "great" | "inaccuracy" | "mistake" | "missed_win" | "blunder"
        ) {
            let note = sanitize_comment(&format!("{}. {}", m.headline, m.explanation));
            if !note.is_empty() {
                comments.push(note);
            }
        }
        if !comments.is_empty() {
            body.push_str(&format!(" {{ {} }}", comments.join(" ")));
        }

        if matches!(
            m.classification.as_str(),
            "inaccuracy" | "mistake" | "missed_win" | "blunder"
        ) && !m.best_pv.is_empty()
            && m.best_pv[0] != m.uci
        {
            if let Ok(mut sim) = parse_fen(&m.fen_before) {
                let mut var_parts = Vec::new();
                for (vi, uci) in m.best_pv.iter().take(6).enumerate() {
                    let Some(bm) = uci_to_move(&sim, uci) else {
                        break;
                    };
                    let is_w = sim.turn() == shakmaty::Color::White;
                    let num = sim.fullmoves().get();
                    let san = move_to_san(&sim, bm);
                    if is_w {
                        var_parts.push(format!("{}. {}", num, san));
                    } else if vi == 0 {
                        var_parts.push(format!("{}... {}", num, san));
                    } else {
                        var_parts.push(san);
                    }
                    sim.play_unchecked(bm);
                }
                if !var_parts.is_empty() {
                    body.push_str(&format!(" ({})", var_parts.join(" ")));
                }
            }
        }
    }
    if !body.is_empty() {
        body.push(' ');
    }
    body.push_str(&game.result);

    format!("{}\n\n{}\n", headers.join("\n"), body)
}
