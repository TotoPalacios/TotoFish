use std::collections::HashMap;
use std::ops::ControlFlow;

use pgn_reader::{RawComment, RawTag, Reader, SanPlus, Skip, Visitor};
use sha2::{Digest, Sha256};
use shakmaty::{Chess, Color, Position};

use crate::chess_util::{move_to_san, parse_fen, pos_to_fen};
use crate::models::{BaseMove, ParsedGame};

pub fn parse_clock_comment(comment: &str) -> Option<f64> {
    let start = comment.find("[%clk")?;
    let after = &comment[start + 5..];
    let end = after.find(']')?;
    let token = after[..end].trim();
    let parts: Vec<&str> = token.split(':').collect();
    match parts.as_slice() {
        [h, m, s] => {
            let hours: f64 = h.trim().parse().ok()?;
            let mins: f64 = m.trim().parse().ok()?;
            let secs: f64 = s.trim().parse().ok()?;
            Some(hours * 3600.0 + mins * 60.0 + secs)
        }
        [m, s] => {
            let mins: f64 = m.trim().parse().ok()?;
            let secs: f64 = s.trim().parse().ok()?;
            Some(mins * 60.0 + secs)
        }
        _ => None,
    }
}

pub fn parse_time_control(raw: Option<&str>) -> (Option<f64>, f64) {
    let Some(tc) = raw.map(str::trim) else {
        return (None, 0.0);
    };
    if tc.is_empty() || tc == "-" || tc == "?" || tc.starts_with("1/") {
        return (None, 0.0);
    }
    let mut parts = tc.splitn(2, '+');
    let base = parts.next().and_then(|v| v.trim().parse::<f64>().ok());
    let inc = parts
        .next()
        .and_then(|v| v.trim().parse::<f64>().ok())
        .unwrap_or(0.0);
    match base {
        Some(b) => (Some(b), inc),
        None => (None, 0.0),
    }
}

pub fn infer_time_class(time_control: Option<&str>) -> Option<String> {
    let tc = time_control.map(str::trim).filter(|s| !s.is_empty())?;
    if tc.starts_with("1/") {
        return Some("daily".to_string());
    }
    let (base, inc) = parse_time_control(Some(tc));
    let base = base?;
    let estimated = base + 40.0 * inc;
    let label = if estimated < 180.0 {
        "bullet"
    } else if estimated < 600.0 {
        "blitz"
    } else if estimated < 3600.0 {
        "rapid"
    } else {
        "classical"
    };
    Some(label.to_string())
}

pub fn compute_pgn_hash(
    moves_uci: &[String],
    white_player: &str,
    black_player: &str,
    stamp: &str,
) -> String {
    let payload = format!(
        "{}|{}|{}|{}",
        moves_uci.join(" "),
        white_player.trim().to_ascii_lowercase(),
        black_player.trim().to_ascii_lowercase(),
        stamp.trim()
    );
    let digest = Sha256::digest(payload.as_bytes());
    let mut hex = String::with_capacity(digest.len() * 2);
    for b in digest {
        use std::fmt::Write;
        let _ = write!(&mut hex, "{:02x}", b);
    }
    hex
}

#[derive(Default)]
struct RawMoveEntry {
    san_plus: Option<SanPlus>,
    comment: String,
}

struct MovetextState {
    headers: HashMap<String, String>,
    entries: Vec<RawMoveEntry>,
    in_variation_depth: usize,
    result_override: Option<String>,
}

struct MainlineVisitor;

impl Visitor for MainlineVisitor {
    type Tags = HashMap<String, String>;
    type Movetext = MovetextState;
    type Output = Option<(HashMap<String, String>, Vec<RawMoveEntry>, Option<String>)>;

    fn begin_tags(&mut self) -> ControlFlow<Self::Output, Self::Tags> {
        ControlFlow::Continue(HashMap::new())
    }

    fn tag(
        &mut self,
        tags: &mut Self::Tags,
        name: &[u8],
        value: RawTag<'_>,
    ) -> ControlFlow<Self::Output> {
        let key = String::from_utf8_lossy(name).to_string();
        let val = value.decode_utf8_lossy().to_string();
        tags.insert(key, val);
        ControlFlow::Continue(())
    }

    fn begin_movetext(&mut self, tags: Self::Tags) -> ControlFlow<Self::Output, Self::Movetext> {
        ControlFlow::Continue(MovetextState {
            headers: tags,
            entries: Vec::new(),
            in_variation_depth: 0,
            result_override: None,
        })
    }

    fn san(
        &mut self,
        movetext: &mut Self::Movetext,
        san_plus: SanPlus,
    ) -> ControlFlow<Self::Output> {
        if movetext.in_variation_depth == 0 {
            movetext.entries.push(RawMoveEntry {
                san_plus: Some(san_plus),
                comment: String::new(),
            });
        }
        ControlFlow::Continue(())
    }

    fn comment(
        &mut self,
        movetext: &mut Self::Movetext,
        comment: RawComment<'_>,
    ) -> ControlFlow<Self::Output> {
        if movetext.in_variation_depth == 0 {
            if let Some(last) = movetext.entries.last_mut() {
                let text = String::from_utf8_lossy(comment.as_bytes());
                if !last.comment.is_empty() {
                    last.comment.push(' ');
                }
                last.comment.push_str(text.trim());
            }
        }
        ControlFlow::Continue(())
    }

    fn begin_variation(
        &mut self,
        movetext: &mut Self::Movetext,
    ) -> ControlFlow<Self::Output, Skip> {
        movetext.in_variation_depth += 1;
        ControlFlow::Continue(Skip(true))
    }

    fn end_variation(&mut self, movetext: &mut Self::Movetext) -> ControlFlow<Self::Output> {
        movetext.in_variation_depth = movetext.in_variation_depth.saturating_sub(1);
        ControlFlow::Continue(())
    }

    fn outcome(
        &mut self,
        movetext: &mut Self::Movetext,
        outcome: pgn_reader::Outcome,
    ) -> ControlFlow<Self::Output> {
        if movetext.in_variation_depth == 0 {
            movetext.result_override = Some(outcome.to_string());
        }
        ControlFlow::Continue(())
    }

    fn end_game(&mut self, movetext: Self::Movetext) -> Self::Output {
        if movetext.entries.is_empty() {
            return None;
        }
        Some((movetext.headers, movetext.entries, movetext.result_override))
    }
}

fn build_played_at(headers: &HashMap<String, String>) -> Option<String> {
    let date = headers
        .get("UTCDate")
        .or_else(|| headers.get("Date"))
        .map(String::as_str)?;
    if date.is_empty() || date.contains('?') {
        return None;
    }
    let norm_date = date.replace('.', "-");
    let time = headers
        .get("UTCTime")
        .or_else(|| headers.get("StartTime"))
        .map(String::as_str);
    if let Some(t) = time {
        if !t.is_empty() && !t.contains('?') {
            return Some(format!("{}T{}Z", norm_date, t));
        }
    }
    Some(format!("{}T00:00:00Z", norm_date))
}

fn parse_int(val: Option<&String>) -> Option<i32> {
    val.and_then(|s| s.trim().parse::<i32>().ok())
}

fn escape_pgn_header(value: &str) -> String {
    value.replace('\\', "\\\\").replace('"', "\\\"")
}

fn build_clean_pgn(
    headers: &HashMap<String, String>,
    moves: &[BaseMove],
    comments: &[String],
    result: &str,
    start_fen: Option<&str>,
) -> String {
    let mut lines: Vec<String> = Vec::new();
    let preferred = [
        "Event",
        "Site",
        "Date",
        "Round",
        "White",
        "Black",
        "Result",
        "UTCDate",
        "UTCTime",
        "WhiteElo",
        "BlackElo",
        "TimeControl",
        "Termination",
        "ECO",
        "Opening",
        "Link",
    ];
    for key in preferred {
        if let Some(val) = headers.get(key) {
            lines.push(format!("[{} \"{}\"]", key, escape_pgn_header(val)));
        }
    }
    if let Some(fen) = start_fen {
        if !headers.contains_key("FEN") {
            lines.push("[SetUp \"1\"]".to_string());
            lines.push(format!("[FEN \"{}\"]", escape_pgn_header(fen)));
        }
    }
    let mut extra_keys: Vec<&String> = headers
        .keys()
        .filter(|k| !preferred.contains(&k.as_str()))
        .collect();
    extra_keys.sort();
    for key in extra_keys {
        if let Some(val) = headers.get(key) {
            lines.push(format!("[{} \"{}\"]", key, escape_pgn_header(val)));
        }
    }
    if !headers.contains_key("Result") {
        lines.push(format!("[Result \"{}\"]", escape_pgn_header(result)));
    }

    let mut movetext = String::new();
    for (idx, mv) in moves.iter().enumerate() {
        if idx > 0 {
            movetext.push(' ');
        }
        if mv.color == "white" {
            movetext.push_str(&format!("{}. {}", mv.move_number, mv.san));
        } else if idx == 0 {
            movetext.push_str(&format!("{}... {}", mv.move_number, mv.san));
        } else {
            movetext.push_str(&mv.san);
        }
        if let Some(c) = comments.get(idx) {
            if !c.trim().is_empty() {
                movetext.push_str(&format!(" {{ {} }}", c.trim()));
            }
        }
    }
    if !movetext.is_empty() {
        movetext.push(' ');
    }
    movetext.push_str(result);

    format!("{}\n\n{}", lines.join("\n"), movetext)
}

#[derive(Debug, Default, Clone)]
pub struct PgnOverrides {
    pub external_id: Option<String>,
    pub url: Option<String>,
    pub played_at: Option<String>,
    pub time_class: Option<String>,
    pub time_control: Option<String>,
    pub rated: Option<bool>,
    pub eco: Option<String>,
    pub opening_name: Option<String>,
}

pub fn parse_pgn_game(
    pgn_text: &str,
    source: &str,
    overrides: Option<PgnOverrides>,
) -> Option<ParsedGame> {
    let mut game = parse_pgn_games(pgn_text, source).into_iter().next()?;
    if let Some(ov) = overrides {
        if let Some(v) = ov.external_id {
            game.external_id = Some(v);
        }
        if let Some(v) = ov.url {
            game.url = Some(v);
        }
        if let Some(v) = ov.played_at {
            game.played_at = Some(v);
        }
        if let Some(v) = ov.time_class {
            game.time_class = Some(v);
        }
        if let Some(v) = ov.time_control {
            game.time_control = Some(v);
        }
        if let Some(v) = ov.rated {
            game.rated = v;
        }
        if let Some(v) = ov.eco {
            game.eco = Some(v);
        }
        if let Some(v) = ov.opening_name {
            game.opening_name = Some(v);
        }
    }
    Some(game)
}

pub fn parse_pgn_games(pgn_text: &str, source: &str) -> Vec<ParsedGame> {
    let trimmed = pgn_text.trim();
    if trimmed.is_empty() {
        return Vec::new();
    }
    let mut reader = Reader::new(trimmed.as_bytes());
    let mut visitor = MainlineVisitor;
    let mut parsed: Vec<ParsedGame> = Vec::new();

    while let Ok(Some(maybe_game)) = reader.read_game(&mut visitor) {
        let Some((headers, entries, outcome_override)) = maybe_game else {
            continue;
        };

        let setup_fen = if headers.get("SetUp").map(String::as_str) == Some("1") {
            headers.get("FEN").map(String::as_str)
        } else {
            headers.get("FEN").map(String::as_str)
        };
        let mut board = setup_fen
            .and_then(|f| parse_fen(f).ok())
            .unwrap_or_else(Chess::default);

        let time_control = headers.get("TimeControl").cloned();
        let (base_sec, inc_sec) = parse_time_control(time_control.as_deref());
        let mut last_white_clk = base_sec;
        let mut last_black_clk = base_sec;

        let mut moves: Vec<BaseMove> = Vec::new();
        let mut moves_uci: Vec<String> = Vec::new();
        let mut comments: Vec<String> = Vec::new();
        let mut ply = 0usize;

        for entry in entries {
            let Some(san_plus) = entry.san_plus else {
                continue;
            };
            let Ok(mv) = san_plus.san.to_move(&board) else {
                break;
            };
            ply += 1;
            let is_white = board.turn() == Color::White;
            let color = if is_white { "white" } else { "black" };
            let san = move_to_san(&board, mv);
            let uci = mv.to_uci(shakmaty::CastlingMode::Standard).to_string();
            let fen_before = pos_to_fen(&board);
            board.play_unchecked(mv);
            let fen_after = pos_to_fen(&board);

            let clock = parse_clock_comment(&entry.comment);
            let mut time_spent: Option<f64> = None;
            let prev_clk = if is_white {
                last_white_clk
            } else {
                last_black_clk
            };
            if let Some(clk) = clock {
                if let Some(prev) = prev_clk {
                    let mut raw_spent = prev + inc_sec - clk;
                    // first move on Chess.com sometimes leaves clock unchanged before decrement
                    if ply <= 2 && raw_spent < 0.0 {
                        raw_spent = 0.0;
                    }
                    let clamped = raw_spent.max(0.0);
                    time_spent = Some((clamped * 10.0).round() / 10.0);
                }
                if is_white {
                    last_white_clk = Some(clk);
                } else {
                    last_black_clk = Some(clk);
                }
            }

            moves.push(BaseMove {
                ply,
                move_number: (ply + 1) / 2,
                color: color.to_string(),
                san,
                uci: uci.clone(),
                fen_before,
                fen_after,
                clock_seconds: clock,
                time_spent_seconds: time_spent,
            });
            moves_uci.push(uci);
            comments.push(entry.comment);
        }

        if moves.is_empty() {
            continue;
        }

        let white = headers
            .get("White")
            .cloned()
            .unwrap_or_else(|| "White".to_string());
        let black = headers
            .get("Black")
            .cloned()
            .unwrap_or_else(|| "Black".to_string());
        let played_at = build_played_at(&headers);
        let stamp = played_at.clone().unwrap_or_else(|| {
            format!(
                "{}:{}",
                headers.get("Event").map(String::as_str).unwrap_or(""),
                headers.get("Round").map(String::as_str).unwrap_or("")
            )
        });
        let result = headers
            .get("Result")
            .cloned()
            .or(outcome_override)
            .unwrap_or_else(|| "*".to_string());
        let external_id = if source != "pgn" {
            headers.get("Link").or_else(|| headers.get("Site")).cloned()
        } else {
            None
        };
        let url = headers
            .get("Link")
            .filter(|l| l.starts_with("http"))
            .cloned();
        let clean_pgn = build_clean_pgn(&headers, &moves, &comments, &result, setup_fen);

        parsed.push(ParsedGame {
            source: source.to_string(),
            external_id,
            pgn_hash: compute_pgn_hash(&moves_uci, &white, &black, &stamp),
            url,
            played_at,
            white_player: white,
            black_player: black,
            white_elo: parse_int(headers.get("WhiteElo")),
            black_elo: parse_int(headers.get("BlackElo")),
            result,
            termination: headers.get("Termination").cloned(),
            time_control: time_control.clone(),
            time_class: infer_time_class(time_control.as_deref()),
            rated: true,
            eco: headers.get("ECO").cloned(),
            opening_name: headers.get("Opening").cloned(),
            pgn: clean_pgn,
            ply_count: moves.len(),
            moves,
        });
    }

    parsed
}
