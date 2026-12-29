use std::collections::BTreeMap;

use anyhow::{anyhow, Result};
use shakmaty::fen::Fen;
use shakmaty::san::SanPlus;
use shakmaty::uci::UciMove;
use shakmaty::{CastlingMode, Chess, Color, EnPassantMode, Move, Position, Role, Square};

pub fn normalize_fen_key(fen: &str) -> String {
    fen.split_whitespace().take(4).collect::<Vec<_>>().join(" ")
}

pub fn parse_fen(fen: &str) -> Result<Chess> {
    let parsed: Fen = fen
        .trim()
        .parse()
        .map_err(|e| anyhow!("Invalid FEN '{}': {}", fen, e))?;
    parsed
        .into_position(CastlingMode::Standard)
        .map_err(|e| anyhow!("Illegal FEN position '{}': {}", fen, e))
}

pub fn pos_to_fen(pos: &Chess) -> String {
    Fen::from_position(pos, EnPassantMode::Legal).to_string()
}

pub fn pos_to_epd_key(pos: &Chess) -> String {
    normalize_fen_key(&pos_to_fen(pos))
}

pub fn turn_color_str(fen: &str) -> &'static str {
    if fen.split_whitespace().nth(1) == Some("b") {
        "black"
    } else {
        "white"
    }
}

pub fn piece_value(role: Role) -> i32 {
    match role {
        Role::Pawn => 1,
        Role::Knight => 3,
        Role::Bishop => 3,
        Role::Rook => 5,
        Role::Queen => 9,
        Role::King => 0,
    }
}

pub fn piece_name(role: Role) -> &'static str {
    match role {
        Role::Pawn => "pawn",
        Role::Knight => "knight",
        Role::Bishop => "bishop",
        Role::Rook => "rook",
        Role::Queen => "queen",
        Role::King => "king",
    }
}

pub fn count_pieces(fen: &str) -> usize {
    fen.split_whitespace()
        .next()
        .unwrap_or("")
        .chars()
        .filter(|c| c.is_ascii_alphabetic())
        .count()
}

pub fn count_non_king_pieces(fen: &str) -> usize {
    fen.split_whitespace()
        .next()
        .unwrap_or("")
        .chars()
        .filter(|c| {
            c.is_ascii_alphabetic() && !matches!(c.to_ascii_lowercase(), 'k' | 'p')
        })
        .count()
}

pub fn material_diff(fen: &str) -> (i32, i32) {
    let mut w = 0i32;
    let mut b = 0i32;
    for ch in fen.split_whitespace().next().unwrap_or("").chars() {
        let val = match ch.to_ascii_lowercase() {
            'p' => 1,
            'n' | 'b' => 3,
            'r' => 5,
            'q' => 9,
            _ => 0,
        };
        if val > 0 {
            if ch.is_ascii_lowercase() {
                b += val;
            } else {
                w += val;
            }
        }
    }
    ((w - b).max(0), (b - w).max(0))
}

pub fn legal_dests(fen: &str) -> BTreeMap<Square, Vec<Square>> {
    let mut map: BTreeMap<Square, Vec<Square>> = BTreeMap::new();
    let Ok(pos) = parse_fen(fen) else {
        return map;
    };
    for m in pos.legal_moves() {
        if let Some(from) = m.from() {
            let dests = map.entry(from).or_default();
            let to = m.to();
            if !dests.contains(&to) {
                dests.push(to);
            }
        }
    }
    map
}

pub fn is_promotion_move(fen: &str, from: Square, to: Square) -> bool {
    let Ok(pos) = parse_fen(fen) else {
        return false;
    };
    pos.legal_moves().iter().any(|m| {
        m.from() == Some(from) && m.to() == to && m.promotion().is_some()
    })
}

pub fn find_legal_move(pos: &Chess, from: Square, to: Square, promo: Option<Role>) -> Option<Move> {
    pos.legal_moves().into_iter().find(|m| {
        if m.from() != Some(from) || m.to() != to {
            return false;
        }
        match (m.promotion(), promo) {
            (Some(mp), Some(rp)) => mp == rp,
            (Some(mp), None) => mp == Role::Queen,
            (None, _) => true,
        }
    })
}

pub fn uci_to_move(pos: &Chess, uci: &str) -> Option<Move> {
    let parsed: UciMove = uci.trim().parse().ok()?;
    parsed.to_move(pos).ok()
}

pub fn move_to_san(pos: &Chess, mv: Move) -> String {
    SanPlus::from_move(pos.clone(), mv).to_string()
}

pub fn uci_to_san(fen: &str, uci: &str) -> Option<String> {
    let pos = parse_fen(fen).ok()?;
    let mv = uci_to_move(&pos, uci)?;
    Some(move_to_san(&pos, mv))
}

pub fn pv_to_san(fen: &str, pv_uci: &[String], max_plies: usize) -> Vec<String> {
    let Ok(mut pos) = parse_fen(fen) else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for uci in pv_uci.iter().take(max_plies) {
        let Some(mv) = uci_to_move(&pos, uci) else {
            break;
        };
        out.push(move_to_san(&pos, mv));
        pos.play_unchecked(mv);
    }
    out
}

pub fn split_uci(uci: &str) -> Option<(Square, Square)> {
    let s = uci.trim();
    if s.len() < 4 {
        return None;
    }
    let from = Square::from_ascii(s[0..2].as_bytes()).ok()?;
    let to = Square::from_ascii(s[2..4].as_bytes()).ok()?;
    Some((from, to))
}

pub fn terminal_white_score(pos: &Chess) -> (Option<i32>, Option<i32>) {
    match pos.outcome() {
        shakmaty::Outcome::Known(outcome) => match outcome {
            shakmaty::KnownOutcome::Decisive { winner } => {
                if winner == Color::White {
                    (None, Some(1))
                } else {
                    (None, Some(-1))
                }
            }
            shakmaty::KnownOutcome::Draw => (Some(0), None),
        },
        shakmaty::Outcome::Unknown => (Some(0), None),
    }
}

pub fn format_eval(cp: Option<i32>, mate: Option<i32>) -> String {
    if let Some(m) = mate {
        return if m > 0 {
            format!("M{}", m)
        } else {
            format!("-M{}", m.abs())
        };
    }
    match cp {
        Some(v) => {
            let pawns = v as f64 / 100.0;
            if pawns > 0.0 {
                format!("+{:.1}", pawns)
            } else {
                format!("{:.1}", pawns)
            }
        }
        None => "0.0".to_string(),
    }
}

pub fn format_eval_signed_2(cp: Option<i32>, mate: Option<i32>) -> String {
    if let Some(m) = mate {
        return format!("M{}", m.abs());
    }
    match cp {
        Some(v) => format!("{:+.2}", v as f64 / 100.0),
        None => "0.00".to_string(),
    }
}

pub fn format_clock(seconds: Option<f64>) -> String {
    let Some(secs) = seconds else {
        return String::new();
    };
    if secs.is_nan() {
        return String::new();
    }
    let total = secs.max(0.0).floor() as u64;
    let h = total / 3600;
    let m = (total % 3600) / 60;
    let s = total % 60;
    if h > 0 {
        format!("{}:{:02}:{:02}", h, m, s)
    } else {
        format!("{}:{:02}", m, s)
    }
}

pub fn format_pgn_clk(seconds: f64) -> String {
    let total = seconds.max(0.0).round() as u64;
    let h = total / 3600;
    let m = (total % 3600) / 60;
    let s = total % 60;
    format!("{}:{:02}:{:02}", h, m, s)
}

pub fn format_nodes(n: u64) -> String {
    if n >= 1_000_000 {
        format!("{:.1}M", n as f64 / 1_000_000.0)
    } else if n >= 1_000 {
        format!("{}k", n / 1_000)
    } else {
        n.to_string()
    }
}
