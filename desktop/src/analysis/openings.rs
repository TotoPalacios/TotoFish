use std::collections::HashMap;
use std::sync::OnceLock;

use shakmaty::san::SanPlus;
use shakmaty::{Chess, Position};

use crate::chess_util::{pos_to_epd_key, uci_to_move};
use crate::models::{BaseMove, OpeningInfo};

const TSV_A: &str = include_str!("../../assets/openings/a.tsv");
const TSV_B: &str = include_str!("../../assets/openings/b.tsv");
const TSV_C: &str = include_str!("../../assets/openings/c.tsv");
const TSV_D: &str = include_str!("../../assets/openings/d.tsv");
const TSV_E: &str = include_str!("../../assets/openings/e.tsv");

#[derive(Debug, Clone)]
pub struct OpeningMatch {
    pub eco: String,
    pub name: String,
    pub book_ply: usize,
}

pub struct OpeningBook {
    by_epd: HashMap<String, (String, String)>,
}

impl OpeningBook {
    pub fn default_book() -> &'static OpeningBook {
        static BOOK: OnceLock<OpeningBook> = OnceLock::new();
        BOOK.get_or_init(Self::load_embedded)
    }

    fn load_embedded() -> Self {
        let mut by_epd = HashMap::with_capacity(4096);
        for tsv in [TSV_A, TSV_B, TSV_C, TSV_D, TSV_E] {
            for (line_idx, line) in tsv.lines().enumerate() {
                if line_idx == 0 {
                    continue;
                }
                let mut cols = line.split('\t');
                let eco = cols.next().unwrap_or("").trim();
                let name = cols.next().unwrap_or("").trim();
                let pgn_text = cols.next().unwrap_or("").trim();
                if eco.is_empty() || name.is_empty() || pgn_text.is_empty() {
                    continue;
                }
                if let Some(key) = epd_from_opening_movetext(pgn_text) {
                    // keep first shorter/canonical line name on exact EPD collision
                    by_epd
                        .entry(key)
                        .or_insert_with(|| (eco.to_string(), name.to_string()));
                }
            }
        }
        Self { by_epd }
    }

    pub fn lookup_by_fen(&self, fen: &str) -> Option<OpeningInfo> {
        let key = crate::chess_util::normalize_fen_key(fen);
        let (eco, name) = self.by_epd.get(&key)?;
        Some(OpeningInfo {
            eco: eco.clone(),
            name: name.clone(),
        })
    }

    pub fn detect_opening(&self, moves_uci: &[String], max_ply: usize) -> OpeningMatch {
        let mut board = Chess::default();
        let mut best = OpeningMatch {
            eco: String::new(),
            name: String::new(),
            book_ply: 0,
        };
        for (idx, uci) in moves_uci.iter().take(max_ply).enumerate() {
            let Some(mv) = uci_to_move(&board, uci) else {
                break;
            };
            board.play_unchecked(mv);
            let key = pos_to_epd_key(&board);
            if let Some((eco, name)) = self.by_epd.get(&key) {
                best = OpeningMatch {
                    eco: eco.clone(),
                    name: name.clone(),
                    book_ply: idx + 1,
                };
            }
        }
        best
    }
}

fn epd_from_opening_movetext(movetext: &str) -> Option<String> {
    let mut board = Chess::default();
    let mut played = 0usize;
    for raw in movetext.split_whitespace() {
        let tok = raw.trim();
        if tok.is_empty() || tok.ends_with('.') || tok == "*" {
            continue;
        }
        // strip embedded move numbers like "1.e4" if any appear
        let clean = tok
            .rsplit_once('.')
            .map(|(_, rest)| rest)
            .unwrap_or(tok);
        if clean.is_empty() || clean.chars().all(|c| c.is_ascii_digit() || c == '.') {
            continue;
        }
        let san: SanPlus = clean.parse().ok()?;
        let mv = san.san.to_move(&board).ok()?;
        board.play_unchecked(mv);
        played += 1;
    }
    if played == 0 {
        return None;
    }
    Some(pos_to_epd_key(&board))
}

pub fn detect_opening(moves: &[BaseMove]) -> OpeningMatch {
    let ucis: Vec<String> = moves.iter().map(|m| m.uci.clone()).collect();
    OpeningBook::default_book().detect_opening(&ucis, 30)
}

pub fn lookup_opening_by_fen(fen: &str) -> Option<OpeningInfo> {
    OpeningBook::default_book().lookup_by_fen(fen)
}

#[derive(Debug, Clone)]
pub struct OpeningEntry {
    pub eco: String,
    pub name: String,
    pub family: String,
    pub volume: char,
    pub pgn: String,
    pub ply_count: usize,
}

fn parse_entry_moves(movetext: &str) -> Vec<(String, String, String)> {
    let mut board = Chess::default();
    let mut out = Vec::new();
    for raw in movetext.split_whitespace() {
        let tok = raw.trim();
        if tok.is_empty() || tok.ends_with('.') || tok == "*" {
            continue;
        }
        let clean = tok
            .rsplit_once('.')
            .map(|(_, rest)| rest)
            .unwrap_or(tok);
        if clean.is_empty() || clean.chars().all(|c| c.is_ascii_digit() || c == '.') {
            continue;
        }
        let Ok(san_plus) = clean.parse::<SanPlus>() else {
            break;
        };
        let Ok(mv) = san_plus.san.to_move(&board) else {
            break;
        };
        let san = crate::chess_util::move_to_san(&board, mv);
        let uci = mv.to_uci(shakmaty::CastlingMode::Standard).to_string();
        board.play_unchecked(mv);
        let fen_after = crate::chess_util::pos_to_fen(&board);
        out.push((fen_after, uci, san));
    }
    out
}

fn count_movetext_plies(movetext: &str) -> usize {
    movetext
        .split_whitespace()
        .filter(|raw| {
            let tok = raw.trim();
            if tok.is_empty() || tok.ends_with('.') || tok == "*" {
                return false;
            }
            let clean = tok
                .rsplit_once('.')
                .map(|(_, rest)| rest)
                .unwrap_or(tok);
            !clean.is_empty() && !clean.chars().all(|c| c.is_ascii_digit() || c == '.')
        })
        .count()
}

pub fn opening_catalog() -> &'static [OpeningEntry] {
    static CATALOG: OnceLock<Vec<OpeningEntry>> = OnceLock::new();
    CATALOG.get_or_init(|| {
        let mut entries = Vec::with_capacity(4096);
        for tsv in [TSV_A, TSV_B, TSV_C, TSV_D, TSV_E] {
            for (line_idx, line) in tsv.lines().enumerate() {
                if line_idx == 0 {
                    continue;
                }
                let mut cols = line.split('\t');
                let eco = cols.next().unwrap_or("").trim();
                let name = cols.next().unwrap_or("").trim();
                let pgn = cols.next().unwrap_or("").trim();
                if eco.is_empty() || name.is_empty() || pgn.is_empty() {
                    continue;
                }
                let family = name
                    .split_once(':')
                    .map(|(f, _)| f.trim())
                    .unwrap_or(name)
                    .to_string();
                let volume = eco
                    .chars()
                    .next()
                    .map(|c| c.to_ascii_uppercase())
                    .unwrap_or('A');
                let ply_count = count_movetext_plies(pgn);
                entries.push(OpeningEntry {
                    eco: eco.to_string(),
                    name: name.to_string(),
                    family,
                    volume,
                    pgn: pgn.to_string(),
                    ply_count,
                });
            }
        }
        entries.sort_by(|a, b| a.eco.cmp(&b.eco).then_with(|| a.name.cmp(&b.name)));
        entries
    })
}

pub fn opening_families() -> &'static [(String, usize)] {
    static FAMILIES: OnceLock<Vec<(String, usize)>> = OnceLock::new();
    FAMILIES.get_or_init(|| {
        let mut counts: HashMap<String, usize> = HashMap::new();
        for entry in opening_catalog() {
            *counts.entry(entry.family.clone()).or_insert(0) += 1;
        }
        let mut list: Vec<(String, usize)> = counts.into_iter().collect();
        list.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
        list
    })
}

pub fn entry_moves_history(pgn: &str) -> Vec<(String, String, String)> {
    parse_entry_moves(pgn)
}

const POPULAR_OPENING_PGNS: &[&str] = &[
    "1. e4 e5 2. Nf3 Nc6 3. Bc4",
    "1. e4 e5 2. Nf3 Nc6 3. Bc4 Bc5",
    "1. e4 e5 2. Nf3 Nc6 3. Bc4 Nf6",
    "1. e4 e5 2. Nf3 Nc6 3. Bc4 Nf6 4. Ng5 d5 5. exd5 Nxd5 6. Nxf7",
    "1. e4 e5 2. Nf3 Nc6 3. Bc4 Bc5 4. b4",
    "1. e4 e5 2. Nf3 Nc6 3. Bb5",
    "1. e4 e5 2. Nf3 Nc6 3. Bb5 a6",
    "1. e4 e5 2. Nf3 Nc6 3. Bb5 Nf6",
    "1. e4 c5",
    "1. e4 c5 2. Nf3 d6 3. d4 cxd4 4. Nxd4 Nf6 5. Nc3 a6",
    "1. e4 c5 2. Nf3 d6 3. d4 cxd4 4. Nxd4 Nf6 5. Nc3 g6",
    "1. e4 c5 2. Nf3 Nc6 3. d4 cxd4 4. Nxd4 g6",
    "1. e4 c5 2. c3",
    "1. e4 c5 2. Nc3",
    "1. e4 c5 2. d4",
    "1. e4 c5 2. Nf3 Nc6 3. Bb5",
    "1. e4 e6",
    "1. e4 e6 2. d4 d5 3. e5",
    "1. e4 e6 2. d4 d5 3. Nc3 Bb4",
    "1. e4 e6 2. d4 d5 3. exd5",
    "1. e4 c6",
    "1. e4 c6 2. d4 d5 3. e5",
    "1. e4 c6 2. d4 d5 3. Nd2 dxe4 4. Nxe4 Bf5",
    "1. e4 c6 2. d4 d5 3. exd5",
    "1. d4 d5 2. c4",
    "1. d4 d5 2. c4 e6",
    "1. d4 d5 2. c4 dxc4",
    "1. d4 d5 2. c4 c6",
    "1. d4 d5 2. c4 c6 3. Nf3 Nf6 4. Nc3 e6",
    "1. d4 d5 2. Bf4",
    "1. d4 d5 2. Nf3 Nf6 3. Bf4",
    "1. d4 d5 2. Nc3 Nf6 3. Bf4",
    "1. d4 Nf6 2. c4 g6 3. Nc3",
    "1. d4 Nf6 2. c4 e6 3. Nc3 Bb4",
    "1. d4 Nf6 2. c4 g6 3. Nc3 d5",
    "1. d4 Nf6 2. c4 e6 3. g3",
    "1. d4 Nf6 2. c4 e6 3. Nf3 b6",
    "1. d4 Nf6 2. c4 e6 3. Nf3 Bb4+",
    "1. c4",
    "1. Nf3 d5 2. c4",
    "1. e4 d5",
    "1. e4 e5 2. Nf3 Nc6 3. d4",
    "1. e4 e5 2. Nc3",
    "1. e4 e5 2. Nc3 Nf6 3. f4",
    "1. e4 e5 2. Nf3 Nf6",
    "1. e4 e5 2. Nf3 Nf6 3. Nxe5 Nc6",
    "1. e4 e5 2. f4",
    "1. e4 e5 2. Nf3 Nc6 3. Nc3 Nf6",
    "1. e4 e5 2. Nf3 d6",
    "1. e4 d6",
    "1. e4 g6",
    "1. e4 Nf6",
    "1. d4 f5",
    "1. d4 Nf6 2. c4 c5",
    "1. d4 Nf6 2. c4 c5 3. d5 b5",
    "1. d4 Nf6 2. Bg5",
    "1. d4 d5 2. Nf3 Nf6 3. e3",
    "1. d4 Nf6 2. c4 e5",
];

pub fn popular_opening_indices() -> &'static [usize] {
    static POPULAR: OnceLock<Vec<usize>> = OnceLock::new();
    POPULAR.get_or_init(|| {
        let catalog = opening_catalog();
        let by_pgn: HashMap<&str, usize> = catalog
            .iter()
            .enumerate()
            .map(|(i, e)| (e.pgn.as_str(), i))
            .collect();
        POPULAR_OPENING_PGNS
            .iter()
            .filter_map(|pgn| by_pgn.get(pgn).copied())
            .collect()
    })
}
