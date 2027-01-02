use std::collections::HashMap;

use crate::analysis::scoring::clamp_cp_for_acpl;
use crate::models::{
    ActivitySummary, BlownWin, ClockBucketRow, DiagnosticsData, DiagnosticsOverview,
    OpeningBleedRow, PlayerOption, ReviewedBundle, SidePhaseAccuracy, TacticalThemeExample,
    TacticalThemeRow, TimeTroubleData, TimeTroubleMove,
};

const NEGATIVE_GRADES: &[&str] = &["inaccuracy", "mistake", "missed_win", "blunder"];

const CLOCK_BUCKETS: &[(&str, &str)] = &[
    ("gt_3m", "> 3m"),
    ("1_3m", "1-3m"),
    ("30_60s", "30s-1m"),
    ("lt_30s", "< 30s"),
];

const THINK_BUCKETS: &[(&str, &str)] = &[
    ("lt_3s", "< 3s"),
    ("3_15s", "3-15s"),
    ("15_45s", "15-45s"),
    ("gt_45s", "> 45s"),
];

fn clock_bucket(seconds: f64) -> &'static str {
    if seconds > 180.0 {
        "gt_3m"
    } else if seconds > 60.0 {
        "1_3m"
    } else if seconds >= 30.0 {
        "30_60s"
    } else {
        "lt_30s"
    }
}

fn think_bucket(seconds: f64) -> &'static str {
    if seconds < 3.0 {
        "lt_3s"
    } else if seconds < 15.0 {
        "3_15s"
    } else if seconds <= 45.0 {
        "15_45s"
    } else {
        "gt_45s"
    }
}

fn outcome_for_color(result: &str, is_white: bool) -> &'static str {
    match result {
        "1-0" => {
            if is_white {
                "win"
            } else {
                "loss"
            }
        }
        "0-1" => {
            if is_white {
                "loss"
            } else {
                "win"
            }
        }
        "1/2-1/2" => "draw",
        _ => "unknown",
    }
}

fn mover_cp(cp: Option<i32>, mate: Option<i32>, is_white: bool) -> i32 {
    let white_cp = clamp_cp_for_acpl(cp, mate);
    if is_white {
        white_cp
    } else {
        -white_cp
    }
}

fn avg(vals: &[f64]) -> f64 {
    if vals.is_empty() {
        0.0
    } else {
        ((vals.iter().sum::<f64>() / vals.len() as f64) * 10.0).round() / 10.0
    }
}

fn avg_opt(vals: &[f64]) -> Option<f64> {
    if vals.is_empty() {
        None
    } else {
        Some(avg(vals))
    }
}

struct BucketAcc {
    key: String,
    label: String,
    moves: usize,
    blunders: usize,
    mistakes: usize,
    win_losses: Vec<f64>,
}

struct OpeningAcc {
    eco: String,
    opening_name: String,
    color: String,
    games: usize,
    wins: usize,
    draws: usize,
    losses: usize,
    accs: Vec<f64>,
    exit_cps: Vec<f64>,
    exit_wins: Vec<f64>,
    blunders: usize,
    non_book_moves: usize,
}

struct ThemeAcc {
    tag: String,
    count: usize,
    blunder_count: usize,
    win_losses: Vec<f64>,
    examples: Vec<TacticalThemeExample>,
}

pub fn compute_diagnostics(
    total_games: usize,
    bundles: &[ReviewedBundle],
    player: Option<&str>,
    color_filter: Option<&str>,
    time_class: Option<&str>,
    players: Vec<PlayerOption>,
    activity: ActivitySummary,
) -> DiagnosticsData {
    let target = player
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_ascii_lowercase);
    let tc_filter = time_class
        .map(str::trim)
        .filter(|s| !s.is_empty() && *s != "all")
        .map(str::to_ascii_lowercase);
    let c_filter = color_filter
        .map(str::trim)
        .filter(|s| matches!(*s, "white" | "black"));

    let mut wins = 0usize;
    let mut draws = 0usize;
    let mut losses = 0usize;
    let mut white_accs: Vec<f64> = Vec::new();
    let mut black_accs: Vec<f64> = Vec::new();
    let mut white_acpls: Vec<f64> = Vec::new();
    let mut black_acpls: Vec<f64> = Vec::new();
    let mut grade_counts: HashMap<String, usize> = HashMap::new();
    let mut player_blunders = 0usize;
    let mut reviewed_matched = 0usize;

    let mut opening_stats: HashMap<(String, String, String), OpeningAcc> = HashMap::new();
    let mut clock_stats: HashMap<&str, BucketAcc> = CLOCK_BUCKETS
        .iter()
        .map(|&(k, lbl)| {
            (
                k,
                BucketAcc {
                    key: k.to_string(),
                    label: lbl.to_string(),
                    moves: 0,
                    blunders: 0,
                    mistakes: 0,
                    win_losses: Vec::new(),
                },
            )
        })
        .collect();
    let mut think_stats: HashMap<&str, BucketAcc> = THINK_BUCKETS
        .iter()
        .map(|&(k, lbl)| {
            (
                k,
                BucketAcc {
                    key: k.to_string(),
                    label: lbl.to_string(),
                    moves: 0,
                    blunders: 0,
                    mistakes: 0,
                    win_losses: Vec::new(),
                },
            )
        })
        .collect();
    let mut worst_time_trouble: Vec<TimeTroubleMove> = Vec::new();
    let mut blown_wins: Vec<BlownWin> = Vec::new();
    let mut theme_stats: HashMap<String, ThemeAcc> = HashMap::new();

    let mut w_phase_o = Vec::new();
    let mut w_phase_m = Vec::new();
    let mut w_phase_e = Vec::new();
    let mut b_phase_o = Vec::new();
    let mut b_phase_m = Vec::new();
    let mut b_phase_e = Vec::new();

    for bundle in bundles {
        let game = &bundle.game;
        let review = &bundle.review;
        let moves = &review.moves;
        if moves.is_empty() {
            continue;
        }
        if let Some(ref tc) = tc_filter {
            let gtc = game
                .time_class
                .as_deref()
                .unwrap_or("")
                .to_ascii_lowercase();
            if gtc != *tc {
                continue;
            }
        }

        let mut colors: Vec<&str> = if let Some(ref tgt) = target {
            if game.white_player.to_ascii_lowercase() == *tgt {
                vec!["white"]
            } else if game.black_player.to_ascii_lowercase() == *tgt {
                vec!["black"]
            } else {
                continue;
            }
        } else {
            vec!["white", "black"]
        };

        if let Some(cf) = c_filter {
            colors.retain(|c| *c == cf);
            if colors.is_empty() {
                continue;
            }
        }

        reviewed_matched += 1;
        let match_white = colors.contains(&"white");
        let match_black = colors.contains(&"black");
        if match_white {
            white_accs.push(review.white_accuracy);
            white_acpls.push(review.white_acpl);
        }
        if match_black {
            black_accs.push(review.black_accuracy);
            black_acpls.push(review.black_acpl);
        }

        if let Some(ref pa) = review.summary.phase_accuracy {
            if match_white {
                if let Some(v) = pa.white.opening {
                    w_phase_o.push(v);
                }
                if let Some(v) = pa.white.middlegame {
                    w_phase_m.push(v);
                }
                if let Some(v) = pa.white.endgame {
                    w_phase_e.push(v);
                }
            }
            if match_black {
                if let Some(v) = pa.black.opening {
                    b_phase_o.push(v);
                }
                if let Some(v) = pa.black.middlegame {
                    b_phase_m.push(v);
                }
                if let Some(v) = pa.black.endgame {
                    b_phase_e.push(v);
                }
            }
        }

        for side in &colors {
            let is_white = *side == "white";
            let outcome = outcome_for_color(&game.result, is_white);
            if target.is_some() || colors.len() == 1 {
                match outcome {
                    "win" => wins += 1,
                    "draw" => draws += 1,
                    "loss" => losses += 1,
                    _ => {}
                }
            }

            let side_moves: Vec<_> = moves.iter().filter(|m| m.color == *side).collect();
            if side_moves.is_empty() {
                continue;
            }
            let opponent = if is_white {
                &game.black_player
            } else {
                &game.white_player
            };

            for m in &side_moves {
                *grade_counts.entry(m.classification.clone()).or_insert(0) += 1;
                if m.classification == "blunder" {
                    player_blunders += 1;
                }
                if m.classification != "book" {
                    if let Some(clk) = m.clock_seconds {
                        if let Some(cb) = clock_stats.get_mut(clock_bucket(clk)) {
                            cb.moves += 1;
                            cb.win_losses.push(m.win_loss);
                            if m.classification == "blunder" {
                                cb.blunders += 1;
                            } else if matches!(m.classification.as_str(), "mistake" | "missed_win") {
                                cb.mistakes += 1;
                            }
                        }
                        if clk < 60.0
                            && matches!(
                                m.classification.as_str(),
                                "blunder" | "mistake" | "missed_win"
                            )
                        {
                            worst_time_trouble.push(TimeTroubleMove {
                                game_id: game.id,
                                ply: m.ply,
                                move_number: m.move_number,
                                color: side.to_string(),
                                san: m.san.clone(),
                                classification: m.classification.clone(),
                                clock_seconds: (clk * 10.0).round() / 10.0,
                                win_loss: (m.win_loss * 10.0).round() / 10.0,
                                headline: m.headline.clone(),
                                opponent: opponent.clone(),
                                fen_before: m.fen_before.clone(),
                            });
                        }
                    }
                    if let Some(spent) = m.time_spent_seconds {
                        if let Some(tb) = think_stats.get_mut(think_bucket(spent)) {
                            tb.moves += 1;
                            tb.win_losses.push(m.win_loss);
                            if m.classification == "blunder" {
                                tb.blunders += 1;
                            }
                        }
                    }
                }

                if NEGATIVE_GRADES.contains(&m.classification.as_str()) {
                    for tag in &m.tactical_tags {
                        let entry = theme_stats.entry(tag.clone()).or_insert_with(|| ThemeAcc {
                            tag: tag.clone(),
                            count: 0,
                            blunder_count: 0,
                            win_losses: Vec::new(),
                            examples: Vec::new(),
                        });
                        entry.count += 1;
                        if m.classification == "blunder" {
                            entry.blunder_count += 1;
                        }
                        entry.win_losses.push(m.win_loss);
                        if entry.examples.len() < 3 {
                            entry.examples.push(TacticalThemeExample {
                                game_id: game.id,
                                ply: m.ply,
                                move_number: m.move_number,
                                color: side.to_string(),
                                san: m.san.clone(),
                                classification: m.classification.clone(),
                                win_loss: (m.win_loss * 10.0).round() / 10.0,
                                headline: m.headline.clone(),
                                opponent: opponent.clone(),
                            });
                        }
                    }
                }
            }

            let eco = review
                .eco
                .as_deref()
                .filter(|s| !s.is_empty())
                .or(game.eco.as_deref().filter(|s| !s.is_empty()))
                .unwrap_or("???")
                .to_string();
            let opening_name = review
                .opening_name
                .as_deref()
                .filter(|s| !s.is_empty())
                .or(game.opening_name.as_deref().filter(|s| !s.is_empty()))
                .unwrap_or("Unknown Opening")
                .to_string();
            let exit_ply = review.book_ply.max(10).min(moves.len());
            let exit_move = &moves[exit_ply - 1];
            let exit_cp = mover_cp(exit_move.eval_after_cp, exit_move.mate_after, is_white) as f64;
            let mut exit_win = exit_move.win_pct_after;
            if exit_move.color != *side {
                exit_win = 100.0 - exit_win;
            }

            let okey = (eco.clone(), opening_name.clone(), side.to_string());
            let o_entry = opening_stats.entry(okey).or_insert_with(|| OpeningAcc {
                eco,
                opening_name: opening_name.clone(),
                color: side.to_string(),
                games: 0,
                wins: 0,
                draws: 0,
                losses: 0,
                accs: Vec::new(),
                exit_cps: Vec::new(),
                exit_wins: Vec::new(),
                blunders: 0,
                non_book_moves: 0,
            });
            o_entry.games += 1;
            match outcome {
                "win" => o_entry.wins += 1,
                "draw" => o_entry.draws += 1,
                "loss" => o_entry.losses += 1,
                _ => {}
            }
            o_entry.accs.push(if is_white {
                review.white_accuracy
            } else {
                review.black_accuracy
            });
            o_entry.exit_cps.push(exit_cp);
            o_entry.exit_wins.push(exit_win);
            o_entry.blunders += side_moves
                .iter()
                .filter(|m| m.classification == "blunder")
                .count();
            o_entry.non_book_moves += side_moves
                .iter()
                .filter(|m| m.classification != "book")
                .count();

            if matches!(outcome, "draw" | "loss") {
                if let Some(peak_move) = side_moves
                    .iter()
                    .max_by(|a, b| a.win_pct_before.total_cmp(&b.win_pct_before))
                {
                    if peak_move.win_pct_before >= 80.0 {
                        let slip = side_moves
                            .iter()
                            .max_by(|a, b| a.win_loss.total_cmp(&b.win_loss))
                            .unwrap_or(peak_move);
                        let mut win_curve = Vec::with_capacity(moves.len() + 1);
                        if let Some(first) = moves.first() {
                            let start_pct = if first.color == *side {
                                first.win_pct_before
                            } else {
                                100.0 - first.win_pct_before
                            };
                            win_curve.push(start_pct.clamp(0.0, 100.0) as f32);
                        }
                        for m in moves {
                            let pct = if m.color == *side {
                                m.win_pct_after
                            } else {
                                100.0 - m.win_pct_after
                            };
                            win_curve.push(pct.clamp(0.0, 100.0) as f32);
                        }
                        blown_wins.push(BlownWin {
                            game_id: game.id,
                            opponent: opponent.clone(),
                            color: side.to_string(),
                            result: game.result.clone(),
                            outcome: outcome.to_string(),
                            opening_name,
                            peak_ply: peak_move.ply,
                            peak_win_pct: (peak_move.win_pct_before * 10.0).round() / 10.0,
                            peak_eval_cp: peak_move.eval_before_cp,
                            peak_mate: peak_move.mate_before,
                            slip_ply: slip.ply,
                            slip_san: slip.san.clone(),
                            slip_win_loss: (slip.win_loss * 10.0).round() / 10.0,
                            slip_headline: slip.headline.clone(),
                            fen_at_peak: peak_move.fen_before.clone(),
                            played_at: game.played_at.clone(),
                            win_curve,
                        });
                    }
                }
            }
        }
    }

    let mut opening_bleed: Vec<OpeningBleedRow> = opening_stats
        .into_values()
        .map(|e| {
            let nb = e.non_book_moves.max(1) as f64;
            OpeningBleedRow {
                eco: e.eco,
                opening_name: e.opening_name,
                color: e.color,
                games: e.games,
                wins: e.wins,
                draws: e.draws,
                losses: e.losses,
                avg_accuracy: avg(&e.accs),
                avg_eval_cp_at_exit: avg(&e.exit_cps),
                avg_win_pct_at_exit: avg(&e.exit_wins),
                blunder_rate_pct: ((e.blunders as f64 / nb) * 1000.0).round() / 10.0,
            }
        })
        .collect();
    opening_bleed.sort_by(|a, b| {
        a.avg_eval_cp_at_exit
            .total_cmp(&b.avg_eval_cp_at_exit)
            .then_with(|| b.games.cmp(&a.games))
    });

    let clock_out: Vec<ClockBucketRow> = CLOCK_BUCKETS
        .iter()
        .map(|&(k, _)| {
            let b = &clock_stats[k];
            let rate = if b.moves > 0 {
                ((b.blunders as f64 / b.moves as f64) * 1000.0).round() / 10.0
            } else {
                0.0
            };
            ClockBucketRow {
                key: b.key.clone(),
                label: b.label.clone(),
                moves: b.moves,
                blunders: b.blunders,
                mistakes: b.mistakes,
                blunder_rate_pct: rate,
                avg_win_loss: avg(&b.win_losses),
            }
        })
        .collect();

    let think_out: Vec<ClockBucketRow> = THINK_BUCKETS
        .iter()
        .map(|&(k, _)| {
            let b = &think_stats[k];
            let rate = if b.moves > 0 {
                ((b.blunders as f64 / b.moves as f64) * 1000.0).round() / 10.0
            } else {
                0.0
            };
            ClockBucketRow {
                key: b.key.clone(),
                label: b.label.clone(),
                moves: b.moves,
                blunders: b.blunders,
                mistakes: 0,
                blunder_rate_pct: rate,
                avg_win_loss: avg(&b.win_losses),
            }
        })
        .collect();

    let mut themes_out: Vec<TacticalThemeRow> = theme_stats
        .into_values()
        .map(|e| TacticalThemeRow {
            tag: e.tag,
            count: e.count,
            blunder_count: e.blunder_count,
            avg_win_loss: avg(&e.win_losses),
            examples: e.examples,
        })
        .collect();
    themes_out.sort_by(|a, b| {
        b.count
            .cmp(&a.count)
            .then_with(|| b.avg_win_loss.total_cmp(&a.avg_win_loss))
    });
    themes_out.truncate(12);

    worst_time_trouble.sort_by(|a, b| {
        b.win_loss
            .total_cmp(&a.win_loss)
            .then_with(|| a.clock_seconds.total_cmp(&b.clock_seconds))
    });
    worst_time_trouble.truncate(8);

    blown_wins.sort_by(|a, b| {
        b.peak_win_pct
            .total_cmp(&a.peak_win_pct)
            .then_with(|| b.slip_win_loss.total_cmp(&a.slip_win_loss))
    });
    blown_wins.truncate(15);

    let denom = reviewed_matched.max(1) as f64;
    let unreviewed_games = total_games.saturating_sub(bundles.len());
    DiagnosticsData {
        overview: DiagnosticsOverview {
            total_games,
            reviewed_games: reviewed_matched,
            unreviewed_games,
            wins,
            draws,
            losses,
            white_accuracy: avg(&white_accs),
            black_accuracy: avg(&black_accs),
            white_acpl: avg(&white_acpls),
            black_acpl: avg(&black_acpls),
            avg_blunders_per_game: if reviewed_matched > 0 {
                ((player_blunders as f64 / denom) * 100.0).round() / 100.0
            } else {
                0.0
            },
            grade_counts,
        },
        phase_accuracy: SidePhaseAccuracy {
            white: crate::models::PhaseAccuracy {
                opening: avg_opt(&w_phase_o),
                middlegame: avg_opt(&w_phase_m),
                endgame: avg_opt(&w_phase_e),
            },
            black: crate::models::PhaseAccuracy {
                opening: avg_opt(&b_phase_o),
                middlegame: avg_opt(&b_phase_m),
                endgame: avg_opt(&b_phase_e),
            },
        },
        opening_bleed,
        time_trouble: TimeTroubleData {
            clock_buckets: clock_out,
            think_buckets: think_out,
            worst_moves: worst_time_trouble,
        },
        blown_wins,
        tactical_themes: themes_out,
        players,
        activity,
    }
}
