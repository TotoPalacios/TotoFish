use shakmaty::{Bitboard, Chess, Color, Move, Position, Role, Square};

use crate::chess_util::{move_to_san, piece_name, piece_value, pv_to_san, uci_to_move};

#[derive(Debug, Clone)]
pub struct MoveExplanation {
    pub headline: String,
    pub detail: String,
    pub tags: Vec<String>,
}

fn material_balance(pos: &Chess, color: Color) -> i32 {
    let mut own = 0i32;
    let mut opp = 0i32;
    for (sq, piece) in pos.board().iter() {
        let _ = sq;
        let val = piece_value(piece.role);
        if piece.color == color {
            own += val;
        } else {
            opp += val;
        }
    }
    own - opp
}

fn material_delta_over_pv(pos: &Chess, pv_uci: &[String], perspective: Color, plies: usize) -> i32 {
    let mut sim = pos.clone();
    let start_bal = material_balance(&sim, perspective);
    for uci in pv_uci.iter().take(plies) {
        let Some(mv) = uci_to_move(&sim, uci) else {
            break;
        };
        sim.play_unchecked(mv);
    }
    material_balance(&sim, perspective) - start_bal
}

fn material_phrase(delta: i32) -> &'static str {
    let mag = delta.abs();
    if mag >= 8 {
        "a queen"
    } else if mag >= 5 {
        "a rook"
    } else if mag == 4 {
        "a rook and pawn"
    } else if mag == 3 {
        "a minor piece"
    } else if mag == 2 {
        "the exchange"
    } else if mag == 1 {
        "a pawn"
    } else {
        "material"
    }
}

fn format_cp(cp: Option<i32>, mate: Option<i32>) -> String {
    if let Some(m) = mate {
        return format!("M{}", m.abs());
    }
    match cp {
        Some(v) => format!("{:+.2}", v as f64 / 100.0),
        None => "0.00".to_string(),
    }
}

fn detect_fork(board_after: &Chess, moved_to: Square, attacker_color: Color) -> Vec<&'static str> {
    let Some(piece) = board_after.board().piece_at(moved_to) else {
        return Vec::new();
    };
    if piece.color != attacker_color {
        return Vec::new();
    }
    let mut targets = Vec::new();
    let attacker_val = piece_value(piece.role);
    let occ = board_after.board().occupied();
    for sq in board_after.board().attacks_from(moved_to) {
        let Some(target) = board_after.board().piece_at(sq) else {
            continue;
        };
        if target.color == attacker_color || target.role == Role::Pawn {
            continue;
        }
        let defended = board_after
            .board()
            .attacks_to(sq, target.color, occ)
            .any();
        if target.role == Role::King || piece_value(target.role) > attacker_val || !defended {
            targets.push(piece_name(target.role));
        }
    }
    targets
}

fn detect_hanging_piece(board_after: &Chess, color: Color) -> Option<&'static str> {
    let opp = !color;
    let occ = board_after.board().occupied();
    let mut best_role: Option<Role> = None;
    let mut best_val = 0i32;

    for role in [Role::Queen, Role::Rook, Role::Bishop, Role::Knight] {
        for sq in board_after.board().by_role(role) & board_after.board().by_color(color) {
            let attackers = board_after.board().attacks_to(sq, opp, occ);
            if attackers.is_empty() {
                continue;
            }
            let defenders = board_after.board().attacks_to(sq, color, occ);
            let min_att = attackers
                .into_iter()
                .filter_map(|a| board_after.board().piece_at(a))
                .map(|p| piece_value(p.role))
                .min()
                .unwrap_or(99);
            let val = piece_value(role);
            if (defenders.is_empty() || min_att < val) && val > best_val {
                best_role = Some(role);
                best_val = val;
            }
        }
    }
    best_role.map(piece_name)
}

fn detect_back_rank(board_after: &Chess, opp_pv: &[String], victim_color: Color) -> bool {
    let back_rank = if victim_color == Color::White {
        shakmaty::Rank::First
    } else {
        shakmaty::Rank::Eighth
    };
    let Some(king_sq) = board_after.board().king_of(victim_color) else {
        return false;
    };
    if king_sq.rank() != back_rank {
        return false;
    }
    let mut sim = board_after.clone();
    for uci in opp_pv.iter().take(4) {
        let Some(mv) = uci_to_move(&sim, uci) else {
            break;
        };
        sim.play_unchecked(mv);
        if sim.is_checkmate() {
            if let Some(vk) = sim.board().king_of(victim_color) {
                if vk.rank() == back_rank {
                    return true;
                }
            }
        }
    }
    false
}

fn is_pinned_to_king(pos: &Chess, color: Color, sq: Square) -> bool {
    let Some(king_sq) = pos.board().king_of(color) else {
        return false;
    };
    if king_sq == sq {
        return false;
    }
    let opp = !color;
    let occ = pos.board().occupied();
    let before = pos.board().attacks_to(king_sq, opp, occ);
    let after = pos
        .board()
        .attacks_to(king_sq, opp, occ ^ Bitboard::from_square(sq));
    (after & !before).any()
}

fn detect_pin_created(before: &Chess, after: &Chess, opp_color: Color) -> bool {
    let opp_bb = after.board().by_color(opp_color);
    for role in [Role::Queen, Role::Rook, Role::Bishop, Role::Knight] {
        for sq in after.board().by_role(role) & opp_bb {
            if is_pinned_to_king(after, opp_color, sq) && !is_pinned_to_king(before, opp_color, sq)
            {
                return true;
            }
        }
    }
    false
}

pub fn is_piece_sacrifice(board_before: &Chess, mv: Move, pv_uci: &[String]) -> bool {
    let Some(from) = mv.from() else {
        return false;
    };
    let Some(piece) = board_before.board().piece_at(from) else {
        return false;
    };
    if !matches!(
        piece.role,
        Role::Knight | Role::Bishop | Role::Rook | Role::Queen
    ) {
        return false;
    }
    let mover = board_before.turn();
    let mut after_move = board_before.clone();
    after_move.play_unchecked(mv);
    let occ = after_move.board().occupied();
    let to = mv.to();
    if !after_move.board().attacks_to(to, !mover, occ).any() {
        return false;
    }
    let captured_val = board_before
        .board()
        .piece_at(to)
        .map(|p| piece_value(p.role))
        .unwrap_or(0);
    if piece_value(piece.role) <= captured_val + 1 {
        return false;
    }
    if let Some(reply_uci) = pv_uci.get(1) {
        if let Some(reply) = uci_to_move(&after_move, reply_uci) {
            if reply.to() == to {
                return true;
            }
        }
    }
    after_move.board().attacks_to(to, mover, occ).is_empty()
}

#[allow(clippy::too_many_arguments)]
pub fn explain_move(
    board_before: &Chess,
    played_move: Move,
    best_move: Option<Move>,
    best_pv: &[String],
    played_pv: &[String],
    classification: &str,
    eval_before_cp: Option<i32>,
    mate_before: Option<i32>,
    eval_after_cp: Option<i32>,
    mate_after: Option<i32>,
    win_loss: f64,
    pv_gap_win: f64,
    opening_name: Option<&str>,
) -> MoveExplanation {
    let mover = board_before.turn();
    let played_san = move_to_san(board_before, played_move);
    let best_san = best_move.map(|bm| move_to_san(board_before, bm));
    let mut board_after = board_before.clone();
    board_after.play_unchecked(played_move);
    let fen_before = crate::chess_util::pos_to_fen(board_before);

    if classification == "book" {
        let detail = match opening_name.filter(|s| !s.is_empty()) {
            Some(name) => format!("Follows theory in the {}.", name),
            None => "Standard opening theory.".to_string(),
        };
        return MoveExplanation {
            headline: "Book move".to_string(),
            detail,
            tags: vec!["opening".to_string()],
        };
    }

    let mut tags: Vec<String> = Vec::new();
    let played_san_pv = pv_to_san(&fen_before, played_pv, 4);
    let best_san_pv = pv_to_san(&fen_before, best_pv, 4);

    if mate_after.map(|m| m < 0).unwrap_or(false) && mate_before.map(|m| m >= 0).unwrap_or(true) {
        tags.push("mate_allowed".to_string());
        let opp_pv = if played_pv.len() > 1 {
            &played_pv[1..]
        } else {
            &[]
        };
        if detect_back_rank(&board_after, opp_pv, mover) {
            tags.push("back_rank".to_string());
        }
        let n = mate_after.unwrap().abs();
        let seq = played_san_pv
            .get(1)
            .map(|r| format!(" after {}", r))
            .unwrap_or_default();
        let alt = match best_san.as_deref() {
            Some(bs) if bs != played_san => format!(" {} stayed safe.", bs),
            _ => String::new(),
        };
        return MoveExplanation {
            headline: format!("Allows mate in {}", n),
            detail: format!("{} walks into forced mate in {}{}.{}", played_san, n, seq, alt),
            tags,
        };
    }

    if mate_before.map(|m| m > 0).unwrap_or(false) && mate_after.map(|m| m <= 0).unwrap_or(true) {
        tags.push("mate_missed".to_string());
        let mb = mate_before.unwrap();
        let alt = best_san
            .as_deref()
            .map(|bs| format!(" {} forced mate in {}.", bs, mb))
            .unwrap_or_default();
        return MoveExplanation {
            headline: format!("Missed mate in {}", mb),
            detail: format!("{} gave up a forced checkmate.{}", played_san, alt),
            tags,
        };
    }

    if classification == "brilliant" {
        tags.push("sacrifice".to_string());
        if !detect_fork(&board_after, played_move.to(), mover).is_empty() {
            tags.push("fork".to_string());
        }
        let line: Vec<&str> = best_san_pv.iter().take(3).map(String::as_str).collect();
        let mut detail = format!("{} sacrifices material for a decisive advantage", played_san);
        if !line.is_empty() {
            detail.push_str(&format!(" ({}).", line.join(" ")));
        } else {
            detail.push('.');
        }
        return MoveExplanation {
            headline: "Brilliant sacrifice".to_string(),
            detail,
            tags,
        };
    }

    if classification == "great" {
        tags.push("only_move".to_string());
        return MoveExplanation {
            headline: "Critical find".to_string(),
            detail: format!(
                "{} is the clear best choice, ahead of the next option by {:.0} win%.",
                played_san, pv_gap_win
            ),
            tags,
        };
    }

    if matches!(classification, "best" | "excellent" | "good") {
        if detect_pin_created(board_before, &board_after, !mover) {
            tags.push("pin".to_string());
        }
        let fork_targets = detect_fork(&board_after, played_move.to(), mover);
        if fork_targets.len() >= 2 {
            tags.push("fork".to_string());
        }
        if classification == "best" {
            let detail = if fork_targets.len() >= 2 {
                format!(
                    "{} is best and forks the {} and {}.",
                    played_san, fork_targets[0], fork_targets[1]
                )
            } else if tags.iter().any(|t| t == "pin") {
                format!("{} is best and introduces a pin.", played_san)
            } else {
                format!(
                    "{} matches the engine's top choice ({}).",
                    played_san,
                    format_cp(eval_after_cp, mate_after)
                )
            };
            return MoveExplanation {
                headline: "Best move".to_string(),
                detail,
                tags,
            };
        }
        if classification == "excellent" {
            return MoveExplanation {
                headline: "Strong move".to_string(),
                detail: format!(
                    "{} keeps nearly all the value of {} ({:.1}% drop).",
                    played_san,
                    best_san.as_deref().unwrap_or("the top move"),
                    win_loss
                ),
                tags,
            };
        }
        return MoveExplanation {
            headline: "Solid move".to_string(),
            detail: format!(
                "{} is playable; {} edged it slightly ({:.1}% drop).",
                played_san,
                best_san.as_deref().unwrap_or("another move"),
                win_loss
            ),
            tags,
        };
    }

    let base_headline = match classification {
        "inaccuracy" => "Inaccuracy",
        "mistake" => "Mistake",
        "missed_win" => "Missed win",
        _ => "Blunder",
    };
    let mut details: Vec<String> = Vec::new();

    let opp_fork_targets = if let Some(reply_uci) = played_pv.get(1) {
        if let Some(reply_mv) = uci_to_move(&board_after, reply_uci) {
            let mut after_reply = board_after.clone();
            after_reply.play_unchecked(reply_mv);
            detect_fork(&after_reply, reply_mv.to(), !mover)
        } else {
            Vec::new()
        }
    } else {
        Vec::new()
    };

    if opp_fork_targets.len() >= 2 {
        tags.push("fork".to_string());
        let reply_san = played_san_pv
            .get(1)
            .map(String::as_str)
            .unwrap_or("the reply");
        details.push(format!(
            "{} allows a fork with {}, hitting the {} and {}.",
            played_san, reply_san, opp_fork_targets[0], opp_fork_targets[1]
        ));
    }

    let opp_pv = if played_pv.len() > 1 {
        &played_pv[1..]
    } else {
        &[]
    };
    if detect_back_rank(&board_after, opp_pv, mover) {
        tags.push("back_rank".to_string());
        details.push("It leaves the back rank vulnerable.".to_string());
    }

    let played_delta = material_delta_over_pv(board_before, played_pv, mover, 6);
    let best_delta = if !best_pv.is_empty() {
        material_delta_over_pv(board_before, best_pv, mover, 6)
    } else {
        0
    };

    let hanging = detect_hanging_piece(&board_after, mover);
    if let Some(h) = hanging {
        if details.is_empty() {
            tags.push("hanging_piece".to_string());
            details.push(format!("{} leaves a {} hanging or poorly defended.", played_san, h));
        }
    } else if played_delta <= -1 && details.is_empty() {
        tags.push("material_loss".to_string());
        details.push(format!(
            "{} drops {} along the main line.",
            played_san,
            material_phrase(played_delta)
        ));
    } else if best_delta >= 1 && played_delta < best_delta && best_san.is_some() && details.is_empty() {
        tags.push("missed_tactic".to_string());
        details.push(format!(
            "{} misses {}, which wins {}.",
            played_san,
            best_san.as_deref().unwrap_or(""),
            material_phrase(best_delta)
        ));
    }

    if details.is_empty() {
        if classification == "missed_win" {
            tags.push("missed_win".to_string());
            details.push(format!(
                "{} gives up a winning edge ({:.1}% drop).",
                played_san, win_loss
            ));
        } else {
            tags.push("positional".to_string());
            details.push(format!(
                "{} shifts the eval from {} to {} ({:.1}% drop).",
                played_san,
                format_cp(eval_before_cp, mate_before),
                format_cp(eval_after_cp, mate_after),
                win_loss
            ));
        }
    }

    if let Some(bs) = best_san.as_deref() {
        if bs != played_san {
            let pv_hint = if best_san_pv.len() > 1 {
                let slice: Vec<&str> = best_san_pv.iter().take(3).map(String::as_str).collect();
                format!(" ({})", slice.join(" "))
            } else {
                String::new()
            };
            details.push(format!("Best was {}{}.", bs, pv_hint));
        }
    }

    let headline = if tags.iter().any(|t| t == "fork") {
        format!("{} - allows fork", base_headline)
    } else if tags.iter().any(|t| t == "hanging_piece") {
        format!("{} - hangs piece", base_headline)
    } else if tags.iter().any(|t| t == "material_loss") {
        format!("{} - drops {}", base_headline, material_phrase(played_delta))
    } else if tags.iter().any(|t| t == "missed_tactic") {
        format!("{} - missed tactic", base_headline)
    } else {
        base_headline.to_string()
    };

    MoveExplanation {
        headline,
        detail: details.join(" "),
        tags,
    }
}
