use std::collections::{HashMap, HashSet};
use std::ops::ControlFlow;

use anyhow::{anyhow, Result};
use chrono::{DateTime, TimeDelta, Utc};
use pgn_reader::{RawComment, RawTag, Reader, SanPlus, Skip, Visitor};
use shakmaty::{CastlingMode, Chess, Position};

use crate::chess_util::{move_to_san, normalize_fen_key, parse_fen, pos_to_fen, uci_to_move};
use crate::config::STARTING_FEN;
use crate::db::store::Store;
use crate::models::{RepertoireNode, RepertoireSummary, SrsUpdate};

pub fn add_repertoire_move(
    store: &Store,
    rep_id: i64,
    fen: &str,
    move_uci: &str,
    comment: &str,
) -> Result<(RepertoireNode, bool)> {
    let mut board = parse_fen(fen)?;
    let mv = uci_to_move(&board, move_uci)
        .ok_or_else(|| anyhow!("Illegal move '{}' for position.", move_uci))?;
    let san = move_to_san(&board, mv);
    let canon_uci = mv.to_uci(CastlingMode::Standard).to_string();
    board.play_unchecked(mv);
    let next_fen = pos_to_fen(&board);
    store.upsert_repertoire_node(rep_id, fen, &canon_uci, &san, &next_fen, comment.trim())
}

pub fn import_opening_entries(
    store: &Store,
    rep_id: i64,
    entries: &[&crate::analysis::openings::OpeningEntry],
) -> Result<usize> {
    let mut dedup: HashMap<(String, String), (String, String, String, String, String)> =
        HashMap::new();
    let mut order: Vec<(String, String)> = Vec::new();

    for entry in entries {
        let moves = crate::analysis::openings::entry_moves_history(&entry.pgn);
        let total = moves.len();
        let mut fen_before = STARTING_FEN.to_string();
        for (idx, (fen_after, uci, san)) in moves.into_iter().enumerate() {
            let fk = normalize_fen_key(&fen_before);
            let key = (fk, uci.clone());
            let comment = if idx + 1 == total {
                format!("{}: {}", entry.eco, entry.name)
            } else {
                String::new()
            };
            match dedup.get_mut(&key) {
                Some(existing) => {
                    if existing.4.is_empty() && !comment.is_empty() {
                        existing.4 = comment;
                    }
                }
                None => {
                    order.push(key.clone());
                    dedup.insert(key, (fen_before.clone(), uci, san, fen_after.clone(), comment));
                }
            }
            fen_before = fen_after;
        }
    }

    let items: Vec<(String, String, String, String, String)> = order
        .into_iter()
        .filter_map(|k| dedup.remove(&k))
        .collect();
    store.upsert_repertoire_nodes_batch(rep_id, &items)
}

struct ParsedRepMove {
    fen_before: String,
    move_uci: String,
    move_san: String,
    next_fen: String,
    comment: String,
}

struct RepFrame {
    saved_cur: Chess,
    saved_prev: Chess,
    saved_last_idx: Option<usize>,
}

struct RepMovetextState {
    cur: Chess,
    prev: Chess,
    stack: Vec<RepFrame>,
    last_idx: Option<usize>,
    moves: Vec<ParsedRepMove>,
}

struct RepertoireVisitor;

impl Visitor for RepertoireVisitor {
    type Tags = HashMap<String, String>;
    type Movetext = RepMovetextState;
    type Output = Vec<ParsedRepMove>;

    fn begin_tags(&mut self) -> ControlFlow<Self::Output, Self::Tags> {
        ControlFlow::Continue(HashMap::new())
    }

    fn tag(
        &mut self,
        tags: &mut Self::Tags,
        name: &[u8],
        value: RawTag<'_>,
    ) -> ControlFlow<Self::Output> {
        tags.insert(
            String::from_utf8_lossy(name).to_string(),
            value.decode_utf8_lossy().to_string(),
        );
        ControlFlow::Continue(())
    }

    fn begin_movetext(&mut self, tags: Self::Tags) -> ControlFlow<Self::Output, Self::Movetext> {
        let board = tags
            .get("FEN")
            .and_then(|f| parse_fen(f).ok())
            .unwrap_or_else(Chess::default);
        ControlFlow::Continue(RepMovetextState {
            prev: board.clone(),
            cur: board,
            stack: Vec::new(),
            last_idx: None,
            moves: Vec::new(),
        })
    }

    fn san(
        &mut self,
        st: &mut Self::Movetext,
        san_plus: SanPlus,
    ) -> ControlFlow<Self::Output> {
        if let Ok(mv) = san_plus.san.to_move(&st.cur) {
            let fen_before = pos_to_fen(&st.cur);
            let san = move_to_san(&st.cur, mv);
            let uci = mv.to_uci(CastlingMode::Standard).to_string();
            st.prev = st.cur.clone();
            st.cur.play_unchecked(mv);
            let next_fen = pos_to_fen(&st.cur);
            st.moves.push(ParsedRepMove {
                fen_before,
                move_uci: uci,
                move_san: san,
                next_fen,
                comment: String::new(),
            });
            st.last_idx = Some(st.moves.len() - 1);
        }
        ControlFlow::Continue(())
    }

    fn comment(
        &mut self,
        st: &mut Self::Movetext,
        comment: RawComment<'_>,
    ) -> ControlFlow<Self::Output> {
        if let Some(idx) = st.last_idx {
            let text = String::from_utf8_lossy(comment.as_bytes());
            let trimmed = text.trim();
            if !trimmed.is_empty() {
                if !st.moves[idx].comment.is_empty() {
                    st.moves[idx].comment.push(' ');
                }
                st.moves[idx].comment.push_str(trimmed);
            }
        }
        ControlFlow::Continue(())
    }

    fn begin_variation(
        &mut self,
        st: &mut Self::Movetext,
    ) -> ControlFlow<Self::Output, Skip> {
        st.stack.push(RepFrame {
            saved_cur: st.cur.clone(),
            saved_prev: st.prev.clone(),
            saved_last_idx: st.last_idx,
        });
        st.cur = st.prev.clone();
        st.last_idx = None;
        ControlFlow::Continue(Skip(false))
    }

    fn end_variation(&mut self, st: &mut Self::Movetext) -> ControlFlow<Self::Output> {
        if let Some(frame) = st.stack.pop() {
            st.cur = frame.saved_cur;
            st.prev = frame.saved_prev;
            st.last_idx = frame.saved_last_idx;
        }
        ControlFlow::Continue(())
    }

    fn end_game(&mut self, st: Self::Movetext) -> Self::Output {
        st.moves
    }
}

pub fn import_repertoire_pgn(
    store: &Store,
    rep_id: i64,
    pgn_text: &str,
) -> Result<(usize, usize, usize)> {
    let trimmed = pgn_text.trim();
    if trimmed.is_empty() {
        return Ok((0, 0, 0));
    }
    let mut reader = Reader::new(trimmed.as_bytes());
    let mut visitor = RepertoireVisitor;
    let mut games = 0usize;
    let mut seen = 0usize;
    let mut added = 0usize;

    while let Ok(Some(moves)) = reader.read_game(&mut visitor) {
        games += 1;
        for m in moves {
            let (_, created) = store.upsert_repertoire_node(
                rep_id,
                &m.fen_before,
                &m.move_uci,
                &m.move_san,
                &m.next_fen,
                m.comment.trim(),
            )?;
            seen += 1;
            if created {
                added += 1;
            }
        }
    }

    Ok((games, seen, added))
}

fn sanitize_pgn_comment(text: &str) -> String {
    text.replace('{', "(").replace('}', ")").trim().to_string()
}

fn write_rep_branch(
    out: &mut String,
    by_fen: &HashMap<String, Vec<&RepertoireNode>>,
    fen: &str,
    depth: usize,
    max_depth: usize,
    path_keys: &mut HashSet<String>,
    force_move_number: bool,
) {
    if depth >= max_depth {
        return;
    }
    let fk = normalize_fen_key(fen);
    if path_keys.contains(&fk) {
        return;
    }
    let Some(children) = by_fen.get(&fk) else {
        return;
    };
    if children.is_empty() {
        return;
    }
    let Ok(board) = parse_fen(fen) else {
        return;
    };

    path_keys.insert(fk.clone());

    let main_child = children[0];
    let siblings = &children[1..];
    let is_white = board.turn() == shakmaty::Color::White;
    let move_num = board.fullmoves().get();

    if !out.is_empty() && !out.ends_with('(') {
        out.push(' ');
    }
    if is_white {
        out.push_str(&format!("{}. {}", move_num, main_child.move_san));
    } else if force_move_number {
        out.push_str(&format!("{}... {}", move_num, main_child.move_san));
    } else {
        out.push_str(&main_child.move_san);
    }
    let c = sanitize_pgn_comment(&main_child.comment);
    if !c.is_empty() {
        out.push_str(&format!(" {{ {} }}", c));
    }

    // emit sideline variations immediately after the mainline move (standard PGN)
    for sib in siblings {
        out.push_str(" (");
        if is_white {
            out.push_str(&format!("{}. {}", move_num, sib.move_san));
        } else {
            out.push_str(&format!("{}... {}", move_num, sib.move_san));
        }
        let sc = sanitize_pgn_comment(&sib.comment);
        if !sc.is_empty() {
            out.push_str(&format!(" {{ {} }}", sc));
        }
        write_rep_branch(out, by_fen, &sib.next_fen, depth + 1, max_depth, path_keys, false);
        out.push(')');
    }

    write_rep_branch(
        out,
        by_fen,
        &main_child.next_fen,
        depth + 1,
        max_depth,
        path_keys,
        !siblings.is_empty(),
    );

    path_keys.remove(&fk);
}

pub fn export_repertoire_pgn(rep: &RepertoireSummary, nodes: &[RepertoireNode]) -> String {
    let mut by_fen: HashMap<String, Vec<&RepertoireNode>> = HashMap::new();
    for n in nodes {
        by_fen.entry(n.fen_key.clone()).or_default().push(n);
    }

    let mut headers = vec![
        format!("[Event \"{}\"]", rep.name.replace('"', "\\\"")),
        "[Site \"TotoFish Repertoire\"]".to_string(),
        format!(
            "[White \"{}\"]",
            if rep.color == "white" {
                rep.name.replace('"', "\\\"")
            } else {
                "?".to_string()
            }
        ),
        format!(
            "[Black \"{}\"]",
            if rep.color == "black" {
                rep.name.replace('"', "\\\"")
            } else {
                "?".to_string()
            }
        ),
        "[Result \"*\"]".to_string(),
    ];
    if rep.root_fen != STARTING_FEN {
        headers.push("[SetUp \"1\"]".to_string());
        headers.push(format!("[FEN \"{}\"]", rep.root_fen));
    }

    let mut movetext = String::new();
    let mut visited = HashSet::new();
    write_rep_branch(&mut movetext, &by_fen, &rep.root_fen, 0, 40, &mut visited, true);
    if !movetext.is_empty() {
        movetext.push(' ');
    }
    movetext.push('*');

    format!("{}\n\n{}\n", headers.join("\n"), movetext)
}

pub fn compute_repertoire_srs(
    reps: i32,
    interval_days: f64,
    ease_factor: f64,
    lapses: i32,
    rating: u8,
    now: Option<DateTime<Utc>>,
) -> SrsUpdate {
    let ts = now.unwrap_or_else(Utc::now);
    let ef = ease_factor.max(1.3);
    let score = rating.clamp(1, 4);

    let (next_reps, next_interval, next_ef, next_lapses, due_dt) = match score {
        1 => (
            0,
            0.0,
            ((ef - 0.2).max(1.3) * 100.0).round() / 100.0,
            lapses + 1,
            ts + TimeDelta::minutes(10),
        ),
        2 => {
            let iv = if interval_days > 0.0 {
                (interval_days * 1.2).max(0.5)
            } else {
                0.5
            };
            let iv = (iv * 100.0).round() / 100.0;
            (
                reps.max(1),
                iv,
                ((ef - 0.12).max(1.3) * 100.0).round() / 100.0,
                lapses,
                ts + TimeDelta::seconds((iv * 86_400.0).round() as i64),
            )
        }
        3 => {
            let iv = if reps == 0 {
                1.0
            } else if reps == 1 {
                6.0
            } else {
                let v = (interval_days * ef).max(1.0);
                (v * 100.0).round() / 100.0
            };
            (
                reps + 1,
                iv,
                (ef * 100.0).round() / 100.0,
                lapses,
                ts + TimeDelta::seconds((iv * 86_400.0).round() as i64),
            )
        }
        _ => {
            let iv = if reps == 0 {
                4.0
            } else {
                let v = (interval_days * ef * 1.3).max(4.0);
                (v * 100.0).round() / 100.0
            };
            (
                reps + 1,
                iv,
                ((ef + 0.15).min(3.5) * 100.0).round() / 100.0,
                lapses,
                ts + TimeDelta::seconds((iv * 86_400.0).round() as i64),
            )
        }
    };

    SrsUpdate {
        reps: next_reps,
        interval_days: next_interval,
        ease_factor: next_ef,
        lapses: next_lapses,
        due_at: due_dt.format("%Y-%m-%dT%H:%M:%SZ").to_string(),
    }
}
