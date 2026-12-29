use std::collections::{HashMap, VecDeque};
use std::sync::{Mutex, OnceLock};
use std::time::Duration;

use crate::analysis::openings::lookup_opening_by_fen;
use crate::chess_util::{count_pieces, normalize_fen_key};
use crate::db::store::Store;
use crate::models::{ExplorerMove, ExplorerResponse, TablebaseMove, TablebaseResponse};

const USER_AGENT: &str = "TotoFish/0.3 (https://github.com/TotoPalacios/TotoFish)";
const MAX_CACHE_ENTRIES: usize = 512;

struct BoundedCache<V> {
    order: VecDeque<String>,
    map: HashMap<String, V>,
}

impl<V: Clone> BoundedCache<V> {
    fn new() -> Self {
        Self {
            order: VecDeque::new(),
            map: HashMap::new(),
        }
    }

    fn get(&self, key: &str) -> Option<V> {
        self.map.get(key).cloned()
    }

    fn insert(&mut self, key: String, val: V) {
        if self.map.contains_key(&key) {
            self.order.retain(|k| k != &key);
        } else if self.map.len() >= MAX_CACHE_ENTRIES {
            if let Some(old) = self.order.pop_front() {
                self.map.remove(&old);
            }
        }
        self.order.push_back(key.clone());
        self.map.insert(key, val);
    }
}

fn explorer_cache() -> &'static Mutex<BoundedCache<ExplorerResponse>> {
    static CACHE: OnceLock<Mutex<BoundedCache<ExplorerResponse>>> = OnceLock::new();
    CACHE.get_or_init(|| Mutex::new(BoundedCache::new()))
}

fn tablebase_cache() -> &'static Mutex<BoundedCache<TablebaseResponse>> {
    static CACHE: OnceLock<Mutex<BoundedCache<TablebaseResponse>>> = OnceLock::new();
    CACHE.get_or_init(|| Mutex::new(BoundedCache::new()))
}

pub fn query_explorer(
    store: &Store,
    fen: &str,
    source: &str,
    player: Option<&str>,
) -> ExplorerResponse {
    if source == "personal" {
        let fen_key = normalize_fen_key(fen);
        let opening = lookup_opening_by_fen(fen);
        return match store.search_personal_position(&fen_key, player, 12) {
            Ok((white, draws, black, moves, recent_games)) => ExplorerResponse {
                available: true,
                source: "personal".to_string(),
                white,
                draws,
                black,
                opening,
                moves,
                recent_games,
                error: None,
            },
            Err(err) => ExplorerResponse {
                available: false,
                source: "personal".to_string(),
                error: Some(err.to_string()),
                ..Default::default()
            },
        };
    }

    let norm_source = if source == "lichess" {
        "lichess"
    } else {
        "masters"
    };
    let cache_key = format!("exp:{}:{}", norm_source, normalize_fen_key(fen));
    if let Some(hit) = explorer_cache()
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .get(&cache_key)
    {
        return hit;
    }

    let url = format!("https://explorer.lichess.ovh/{}", norm_source);
    let client = match reqwest::blocking::Client::builder()
        .user_agent(USER_AGENT)
        .timeout(Duration::from_secs(6))
        .build()
    {
        Ok(c) => c,
        Err(err) => {
            return ExplorerResponse {
                available: false,
                source: norm_source.to_string(),
                error: Some(err.to_string()),
                ..Default::default()
            };
        }
    };

    let resp = match client.get(&url).query(&[("fen", fen), ("moves", "10")]).send() {
        Ok(r) => r,
        Err(err) => {
            return ExplorerResponse {
                available: false,
                source: norm_source.to_string(),
                error: Some(err.to_string()),
                ..Default::default()
            };
        }
    };
    if !resp.status().is_success() {
        return ExplorerResponse {
            available: false,
            source: norm_source.to_string(),
            error: Some(format!("Explorer returned HTTP {}", resp.status())),
            ..Default::default()
        };
    }
    let raw: serde_json::Value = resp.json().unwrap_or_default();
    let moves: Vec<ExplorerMove> = raw
        .get("moves")
        .and_then(|v| v.as_array())
        .map(|arr| {
            arr.iter()
                .filter_map(|m| {
                    let uci = m.get("uci")?.as_str()?.to_string();
                    let san = m.get("san")?.as_str()?.to_string();
                    let white = m.get("white").and_then(|v| v.as_u64()).unwrap_or(0);
                    let draws = m.get("draws").and_then(|v| v.as_u64()).unwrap_or(0);
                    let black = m.get("black").and_then(|v| v.as_u64()).unwrap_or(0);
                    Some(ExplorerMove {
                        uci,
                        san,
                        white,
                        draws,
                        black,
                        total: white + draws + black,
                        average_rating: m
                            .get("averageRating")
                            .and_then(|v| v.as_u64())
                            .map(|v| v as u32),
                        avg_accuracy: None,
                    })
                })
                .collect()
        })
        .unwrap_or_default();

    let opening = raw.get("opening").and_then(|o| {
        let eco = o.get("eco")?.as_str()?.to_string();
        let name = o.get("name")?.as_str()?.to_string();
        Some(crate::models::OpeningInfo { eco, name })
    });

    let result = ExplorerResponse {
        available: true,
        source: norm_source.to_string(),
        white: raw.get("white").and_then(|v| v.as_u64()).unwrap_or(0),
        draws: raw.get("draws").and_then(|v| v.as_u64()).unwrap_or(0),
        black: raw.get("black").and_then(|v| v.as_u64()).unwrap_or(0),
        opening: opening.or_else(|| lookup_opening_by_fen(fen)),
        moves,
        recent_games: Vec::new(),
        error: None,
    };
    explorer_cache()
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .insert(cache_key, result.clone());
    result
}

pub fn query_tablebase(fen: &str) -> TablebaseResponse {
    if count_pieces(fen) > 7 {
        return TablebaseResponse {
            available: false,
            eligible: false,
            ..Default::default()
        };
    }
    let cache_key = format!("tb:{}", normalize_fen_key(fen));
    if let Some(hit) = tablebase_cache()
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .get(&cache_key)
    {
        return hit;
    }

    let fen_param = fen.replace(' ', "_");
    let client = match reqwest::blocking::Client::builder()
        .user_agent(USER_AGENT)
        .timeout(Duration::from_secs(6))
        .build()
    {
        Ok(c) => c,
        Err(err) => {
            return TablebaseResponse {
                available: false,
                eligible: true,
                error: Some(err.to_string()),
                ..Default::default()
            };
        }
    };

    let resp = match client
        .get("https://tablebase.lichess.ovh/standard")
        .query(&[("fen", fen_param.as_str())])
        .send()
    {
        Ok(r) => r,
        Err(err) => {
            return TablebaseResponse {
                available: false,
                eligible: true,
                error: Some(err.to_string()),
                ..Default::default()
            };
        }
    };
    if !resp.status().is_success() {
        return TablebaseResponse {
            available: false,
            eligible: true,
            error: Some(format!("HTTP {}", resp.status())),
            ..Default::default()
        };
    }
    let raw: serde_json::Value = resp.json().unwrap_or_default();
    let moves: Vec<TablebaseMove> = raw
        .get("moves")
        .and_then(|v| v.as_array())
        .map(|arr| {
            arr.iter()
                .take(10)
                .filter_map(|m| {
                    let uci = m.get("uci")?.as_str()?.to_string();
                    let san = m.get("san")?.as_str()?.to_string();
                    Some(TablebaseMove {
                        uci,
                        san,
                        category: m.get("category").and_then(|v| v.as_str()).map(str::to_string),
                        dtz: m.get("dtz").and_then(|v| v.as_i64()).map(|v| v as i32),
                        dtm: m.get("dtm").and_then(|v| v.as_i64()).map(|v| v as i32),
                    })
                })
                .collect()
        })
        .unwrap_or_default();

    let result = TablebaseResponse {
        available: true,
        eligible: true,
        category: raw
            .get("category")
            .and_then(|v| v.as_str())
            .map(str::to_string),
        dtm: raw.get("dtm").and_then(|v| v.as_i64()).map(|v| v as i32),
        dtz: raw.get("dtz").and_then(|v| v.as_i64()).map(|v| v as i32),
        moves,
        error: None,
    };
    tablebase_cache()
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .insert(cache_key, result.clone());
    result
}
