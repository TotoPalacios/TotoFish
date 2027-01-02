use std::collections::HashSet;
use std::time::{Duration, Instant};

use anyhow::{anyhow, Context, Result};
use serde::Deserialize;

use crate::importers::pgn::{parse_pgn_game, PgnOverrides};
use crate::models::ParsedGame;

const USER_AGENT: &str = "TotoFish/0.9 (https://github.com/TotoPalacios/TotoFish)";

#[derive(Debug, Default, Clone, Copy)]
pub struct ChessComSyncTimings {
    pub fetch_ms: u64,
    pub parse_ms: u64,
    pub archives_fetched: usize,
    pub skipped_known: usize,
}

#[derive(Deserialize)]
struct ArchivesResponse {
    #[serde(default)]
    archives: Vec<String>,
}

#[derive(Deserialize)]
struct MonthArchive {
    #[serde(default)]
    games: Vec<RawChessComGame>,
}

#[derive(Deserialize)]
struct RawChessComGame {
    #[serde(default)]
    rules: Option<String>,
    #[serde(default)]
    pgn: Option<String>,
    #[serde(default)]
    url: Option<String>,
    #[serde(default)]
    end_time: Option<i64>,
    #[serde(default)]
    time_class: Option<String>,
    #[serde(default)]
    time_control: Option<String>,
    #[serde(default)]
    rated: Option<bool>,
}

fn extract_external_id(url: Option<&str>) -> Option<String> {
    url.and_then(|u| u.trim_end_matches('/').rsplit('/').next())
        .filter(|s| !s.is_empty())
        .map(str::to_string)
}

fn fetch_month_archive(client: &reqwest::blocking::Client, url: &str) -> Result<Vec<RawChessComGame>> {
    let resp = client
        .get(url)
        .header("Accept", "application/json")
        .send()
        .context("Failed to fetch Chess.com archive")?;
    if resp.status().as_u16() == 429 {
        return Err(anyhow!(
            "Chess.com rate limit reached. Try again in a few seconds."
        ));
    }
    if !resp.status().is_success() {
        return Ok(Vec::new());
    }
    let parsed: MonthArchive = resp.json().unwrap_or(MonthArchive { games: Vec::new() });
    Ok(parsed.games)
}

pub fn fetch_chesscom_games(username: &str, limit: usize) -> Result<Vec<ParsedGame>> {
    let (games, _) = fetch_chesscom_games_incremental(username, limit, None, true)?;
    Ok(games)
}

/// Fetches recent Chess.com standard games.
/// When `force` is false and `known_ids` is provided, stops fetching older archives as soon as
/// already-imported games are reached, and skips PGN parsing for any known `external_id`.
pub fn fetch_chesscom_games_incremental(
    username: &str,
    limit: usize,
    known_ids: Option<&HashSet<String>>,
    force: bool,
) -> Result<(Vec<ParsedGame>, ChessComSyncTimings)> {
    let handle = username.trim().to_ascii_lowercase();
    if handle.is_empty() {
        return Err(anyhow!("Chess.com username is required."));
    }
    let cap = limit.clamp(1, 200);
    let mut timings = ChessComSyncTimings::default();

    let client = reqwest::blocking::Client::builder()
        .user_agent(USER_AGENT)
        .connect_timeout(Duration::from_secs(8))
        .timeout(Duration::from_secs(20))
        .pool_max_idle_per_host(4)
        .build()?;

    let t_arch = Instant::now();
    let archives_url = format!("https://api.chess.com/pub/player/{}/games/archives", handle);
    let archives_resp = client
        .get(&archives_url)
        .header("Accept", "application/json")
        .send()
        .context("Failed to reach Chess.com API")?;

    let status = archives_resp.status();
    if status.as_u16() == 404 {
        return Err(anyhow!("Chess.com user '{}' was not found.", username.trim()));
    }
    if status.as_u16() == 429 {
        return Err(anyhow!(
            "Chess.com rate limit reached. Try again in a few seconds."
        ));
    }
    if !status.is_success() {
        return Err(anyhow!("Chess.com returned HTTP {}.", status));
    }

    let body: ArchivesResponse = archives_resp
        .json()
        .unwrap_or(ArchivesResponse { archives: Vec::new() });
    timings.fetch_ms += t_arch.elapsed().as_millis() as u64;

    let archives_rev: Vec<String> = body.archives.into_iter().rev().collect();
    let mut collected = Vec::new();
    let mut idx = 0usize;

    // On incremental sync, check 1 archive first (usually all new games are in the latest month).
    // On cold/force sync (or when multiple archives are needed), fetch in parallel batches of 3.
    let initial_batch = if !force && known_ids.map(|s| !s.is_empty()).unwrap_or(false) {
        1
    } else {
        3
    };
    let mut batch_size = initial_batch;

    while idx < archives_rev.len() && collected.len() < cap {
        let end = (idx + batch_size).min(archives_rev.len());
        let slice = &archives_rev[idx..end];
        idx = end;
        batch_size = 3;

        let t_fetch = Instant::now();
        let batch_results: Vec<Result<Vec<RawChessComGame>>> = if slice.len() == 1 {
            vec![fetch_month_archive(&client, &slice[0])]
        } else {
            std::thread::scope(|s| {
                let handles: Vec<_> = slice
                    .iter()
                    .map(|url| {
                        let c = &client;
                        s.spawn(move || fetch_month_archive(c, url))
                    })
                    .collect();
                handles
                    .into_iter()
                    .map(|h| h.join().unwrap_or_else(|_| Ok(Vec::new())))
                    .collect()
            })
        };
        timings.fetch_ms += t_fetch.elapsed().as_millis() as u64;
        timings.archives_fetched += slice.len();

        let mut hit_known_boundary = false;
        let t_parse = Instant::now();
        for res in batch_results {
            let games = res?;
            for item in games.into_iter().rev() {
                if collected.len() >= cap {
                    break;
                }
                if item.rules.as_deref() != Some("chess") {
                    continue;
                }
                let external_id = extract_external_id(item.url.as_deref());
                if let (Some(known), Some(ref ext)) = (known_ids, &external_id) {
                    if known.contains(ext) {
                        timings.skipped_known += 1;
                        if !force {
                            hit_known_boundary = true;
                            break;
                        }
                        continue;
                    }
                }
                let Some(pgn_text) = item.pgn.as_deref() else {
                    continue;
                };
                if pgn_text.trim().is_empty() {
                    continue;
                }
                let played_at = item
                    .end_time
                    .and_then(|ts| chrono::DateTime::from_timestamp(ts, 0))
                    .map(|dt| dt.format("%Y-%m-%dT%H:%M:%SZ").to_string());
                let overrides = PgnOverrides {
                    external_id,
                    url: item.url,
                    played_at,
                    time_class: item.time_class,
                    time_control: item.time_control,
                    rated: Some(item.rated.unwrap_or(true)),
                    eco: None,
                    opening_name: None,
                };
                if let Some(parsed) = parse_pgn_game(pgn_text, "chesscom", Some(overrides)) {
                    collected.push(parsed);
                }
            }
            if collected.len() >= cap || hit_known_boundary {
                break;
            }
        }
        timings.parse_ms += t_parse.elapsed().as_millis() as u64;

        if hit_known_boundary {
            break;
        }
    }

    Ok((collected, timings))
}
