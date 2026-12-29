pub const CP_CLAMP_WIN_PCT: i32 = 4000;
pub const CP_CLAMP_ACPL: i32 = 1000;

pub fn eval_to_win_pct(cp: Option<i32>, mate: Option<i32>) -> f64 {
    if let Some(m) = mate {
        if m > 0 {
            return 100.0;
        }
        if m < 0 {
            return 0.0;
        }
        return 50.0;
    }
    let Some(c) = cp else {
        return 50.0;
    };
    let clamped = c.clamp(-CP_CLAMP_WIN_PCT, CP_CLAMP_WIN_PCT) as f64;
    50.0 + 50.0 * (2.0 / (1.0 + (-0.00368208 * clamped).exp()) - 1.0)
}

pub fn mover_win_pct(white_win_pct: f64, is_white: bool) -> f64 {
    if is_white {
        white_win_pct
    } else {
        100.0 - white_win_pct
    }
}

pub fn move_accuracy(win_before: f64, win_after: f64) -> f64 {
    let delta = win_before - win_after;
    if delta <= 1e-6 {
        return 100.0;
    }
    let raw = 103.1668 * (-0.04354 * delta).exp() - 3.1669;
    raw.clamp(0.0, 100.0)
}

fn window_volatility(win_pcts: &[f64], index: usize, radius: usize) -> f64 {
    let lo = index.saturating_sub(radius);
    let hi = (index + radius + 1).min(win_pcts.len());
    let window = &win_pcts[lo..hi];
    if window.len() <= 1 {
        return 2.0;
    }
    let mean = window.iter().sum::<f64>() / window.len() as f64;
    let variance = window
        .iter()
        .map(|v| (v - mean) * (v - mean))
        .sum::<f64>()
        / window.len() as f64;
    variance.sqrt().clamp(0.5, 12.0)
}

pub fn game_accuracy(win_pcts: &[f64], move_accuracies: &[f64]) -> f64 {
    if move_accuracies.is_empty() {
        return 0.0;
    }
    let mut total_w = 0.0;
    let mut weighted_sum = 0.0;
    let mut harmonic_denom = 0.0;
    for (i, &acc) in move_accuracies.iter().enumerate() {
        let w = window_volatility(win_pcts, i, 2);
        total_w += w;
        weighted_sum += w * acc;
        // clamp floor at 1.0 so one 0% blunder doesn't collapse the harmonic mean
        harmonic_denom += 1.0 / acc.max(1.0);
    }
    let weighted_mean = if total_w > 0.0 {
        weighted_sum / total_w
    } else {
        0.0
    };
    let harmonic_mean = if harmonic_denom > 0.0 {
        move_accuracies.len() as f64 / harmonic_denom
    } else {
        0.0
    };
    let blended = (0.5 * (weighted_mean + harmonic_mean)).clamp(0.0, 100.0);
    (blended * 10.0).round() / 10.0
}

pub fn clamp_cp_for_acpl(cp: Option<i32>, mate: Option<i32>) -> i32 {
    if let Some(m) = mate {
        if m > 0 {
            return CP_CLAMP_ACPL;
        }
        if m < 0 {
            return -CP_CLAMP_ACPL;
        }
        return 0;
    }
    cp.unwrap_or(0).clamp(-CP_CLAMP_ACPL, CP_CLAMP_ACPL)
}

pub fn compute_acpl(cp_losses: &[i32]) -> f64 {
    if cp_losses.is_empty() {
        return 0.0;
    }
    let sum: i64 = cp_losses
        .iter()
        .map(|&l| l.clamp(0, CP_CLAMP_ACPL) as i64)
        .sum();
    let avg = sum as f64 / cp_losses.len() as f64;
    (avg * 10.0).round() / 10.0
}

#[allow(clippy::too_many_arguments)]
pub fn classify_move(
    played_uci: &str,
    best_uci: Option<&str>,
    mover_win_before: f64,
    mover_win_after: f64,
    mate_before: Option<i32>,
    mate_after: Option<i32>,
    pv_gap_win: f64,
    is_book: bool,
    is_sacrifice: bool,
) -> &'static str {
    if is_book {
        return "book";
    }

    let win_loss = (mover_win_before - mover_win_after).max(0.0);
    let is_top = best_uci.map(|b| b == played_uci).unwrap_or(false);

    if (is_top || win_loss <= 1.5)
        && is_sacrifice
        && mover_win_before < 85.0
        && mover_win_after >= 55.0
        && pv_gap_win >= 5.0
    {
        return "brilliant";
    }

    if (is_top || win_loss <= 1.5) && pv_gap_win >= 12.0 && mover_win_before < 90.0 {
        return "great";
    }

    // trust Stockfish's own top choice even if horizon noise shifted eval slightly
    if is_top {
        return "best";
    }

    // allowing a forced mate when none existed before is always a blunder
    if mate_after.map(|m| m < 0).unwrap_or(false) && mate_before.map(|m| m >= 0).unwrap_or(true) {
        return "blunder";
    }

    if mover_win_before >= 75.0 && (35.0..58.0).contains(&mover_win_after) && win_loss >= 15.0 {
        return "missed_win";
    }

    if win_loss > 20.0 {
        "blunder"
    } else if win_loss > 10.0 {
        "mistake"
    } else if win_loss > 5.0 {
        "inaccuracy"
    } else if win_loss > 2.5 {
        "good"
    } else if win_loss > 0.5 {
        "excellent"
    } else {
        "best"
    }
}
