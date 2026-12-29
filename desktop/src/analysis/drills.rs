use std::collections::HashMap;

use chrono::{DateTime, TimeDelta, Utc};

use crate::chess_util::{move_to_san, parse_fen, uci_to_move};
use crate::models::{DrillCandidate, GameRecord, GameReview, SrsUpdate, WoodpeckerCycle, WoodpeckerGroup, WoodpeckerGroupRow};

const DRILL_GRADES: &[&str] = &["blunder", "mistake", "missed_win"];

pub fn extract_drills_from_review(
    game: &GameRecord,
    review: &GameReview,
    player: Option<&str>,
    min_pv_gap_win: f64,
) -> Vec<DrillCandidate> {
    let handle = player
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_ascii_lowercase);
    let mut drills = Vec::new();

    for m in &review.moves {
        if !DRILL_GRADES.contains(&m.classification.as_str()) {
            continue;
        }
        if let Some(ref h) = handle {
            let side_player = if m.color == "white" {
                &game.white_player
            } else {
                &game.black_player
            };
            if side_player.to_ascii_lowercase() != *h {
                continue;
            }
        }
        let Some(ref best_uci) = m.best_uci else {
            continue;
        };
        if best_uci == &m.uci {
            continue;
        }
        let Some(second_win) = m.second_best_win_pct else {
            continue;
        };
        let pv_gap = m.win_pct_before - second_win;
        if pv_gap < min_pv_gap_win {
            continue;
        }
        let Ok(board) = parse_fen(&m.fen_before) else {
            continue;
        };
        let Some(best_mv) = uci_to_move(&board, best_uci) else {
            continue;
        };

        let mut solution_pv: Vec<String> = m.best_pv.iter().take(6).cloned().collect();
        if solution_pv.first().map(String::as_str) != Some(best_uci.as_str()) {
            solution_pv = vec![best_uci.clone()];
        }
        let best_san = m
            .best_san
            .clone()
            .unwrap_or_else(|| move_to_san(&board, best_mv));

        drills.push(DrillCandidate {
            game_id: game.id,
            ply: m.ply,
            fen: m.fen_before.clone(),
            solution_uci: best_uci.clone(),
            solution_pv,
            pv_gap_win: (pv_gap * 10.0).round() / 10.0,
            tactical_tags: m.tactical_tags.clone(),
            player_color: m.color.clone(),
            played_uci: Some(m.uci.clone()),
            played_san: Some(m.san.clone()),
            best_san: Some(best_san),
            classification: Some(m.classification.clone()),
            headline: Some(m.headline.clone()),
        });
    }
    drills
}

pub fn compute_sm2(
    reps: i32,
    interval_days: f64,
    ease_factor: f64,
    lapses: i32,
    solved: bool,
    elapsed_ms: u64,
    now: Option<DateTime<Utc>>,
) -> SrsUpdate {
    let ts = now.unwrap_or_else(Utc::now);
    let ef = ease_factor.max(1.3);
    if solved {
        let quality = if elapsed_ms > 0 && elapsed_ms <= 15_000 {
            5.0
        } else {
            4.0
        };
        let next_interval = if reps == 0 {
            1.0
        } else if reps == 1 {
            6.0
        } else {
            let v = (interval_days * ef).max(1.0);
            (v * 100.0).round() / 100.0
        };
        let raw_ef = ef + (0.1 - (5.0 - quality) * (0.08 + (5.0 - quality) * 0.02));
        let next_ef = (raw_ef.max(1.3) * 100.0).round() / 100.0;
        let due_dt = ts + TimeDelta::seconds((next_interval * 86_400.0).round() as i64);
        SrsUpdate {
            reps: reps + 1,
            interval_days: next_interval,
            ease_factor: next_ef,
            lapses,
            due_at: due_dt.format("%Y-%m-%dT%H:%M:%SZ").to_string(),
        }
    } else {
        let next_ef = ((ef - 0.2).max(1.3) * 100.0).round() / 100.0;
        let due_dt = ts + TimeDelta::hours(4);
        SrsUpdate {
            reps: 0,
            interval_days: 0.0,
            ease_factor: next_ef,
            lapses: lapses + 1,
            due_at: due_dt.format("%Y-%m-%dT%H:%M:%SZ").to_string(),
        }
    }
}

pub fn summarize_woodpecker_groups(cycles: &[WoodpeckerCycle]) -> Vec<WoodpeckerGroup> {
    let mut order: Vec<String> = Vec::new();
    let mut grouped: HashMap<String, Vec<&WoodpeckerCycle>> = HashMap::new();
    for c in cycles {
        if !grouped.contains_key(&c.name) {
            order.push(c.name.clone());
        }
        grouped.entry(c.name.clone()).or_default().push(c);
    }

    let mut out = Vec::new();
    for name in order {
        let Some(mut items) = grouped.remove(&name) else {
            continue;
        };
        items.sort_by_key(|c| c.cycle_number);
        let mut baseline_spp: Option<f64> = None;
        let mut rows = Vec::new();
        for c in &items {
            let attempts = c.solved_count + c.failed_count;
            let acc = if attempts > 0 {
                ((c.solved_count as f64 / attempts as f64) * 1000.0).round() / 10.0
            } else {
                0.0
            };
            let spp = if attempts > 0 {
                (((c.total_elapsed_ms as f64 / 1000.0) / attempts as f64) * 10.0).round() / 10.0
            } else {
                0.0
            };
            if baseline_spp.is_none() && spp > 0.0 {
                baseline_spp = Some(spp);
            }
            let speedup = match baseline_spp {
                Some(base) if spp > 0.0 && (base - spp).abs() > f64::EPSILON => {
                    (((base - spp) / base) * 1000.0).round() / 10.0
                }
                _ => 0.0,
            };
            rows.push(WoodpeckerGroupRow {
                id: c.id,
                cycle_number: c.cycle_number,
                status: c.status.clone(),
                attempts,
                total_puzzles: c.drill_ids.len(),
                accuracy_pct: acc,
                total_elapsed_ms: c.total_elapsed_ms,
                sec_per_puzzle: spp,
                speedup_pct: speedup,
            });
        }
        out.push(WoodpeckerGroup {
            name,
            theme_tag: items.first().and_then(|c| c.theme_tag.clone()),
            cycles: rows,
        });
    }
    out
}
