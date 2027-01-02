use std::collections::HashSet;
use std::time::{Duration, Instant};

use anyhow::{anyhow, Context, Result};
use serde::Deserialize;

use crate::importers::pgn::{parse_pgn_game, PgnOverrides};
use crate::importers::{execute_with_429_retry, RetryStep};
use crate::models::ParsedGame;

const USER_AGENT: &str = "TotoFish/0.12 (https://github.com/TotoPalacios/TotoFish)";

#[derive(Debug, Default, Clone, Copy)]
pub struct ChessComSyncTimings {
    pub fetch_ms: u64,
    pub parse_ms: u64,
    pub archives_fetched: usize,
    pub skipped_known: usize,
}

#[derive(Debug, Clone, Copy)]
pub struct ChessComProgress {
    pub archives_done: usize,
    pub archives_total: usize,
    pub fetched_games: usize,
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

#[derive(Debug, Clone, Deserialize)]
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

fn retry_after_header(resp: &reqwest::blocking::Response) -> Option<String> {
    resp.headers()
        .get("retry-after")
        .and_then(|v| v.to_str().ok())
        .map(str::to_string)
}

fn fetch_month_archive(
    client: &reqwest::blocking::Client,
    url: &str,
) -> Result<Vec<RawChessComGame>> {
    let res = execute_with_429_retry(
        4,
        |_| match client
            .get(url)
            .header("Accept", "application/json")
            .send()
            .context("Failed to fetch Chess.com archive")
        {
            Ok(resp) if resp.status().as_u16() == 429 => {
                RetryStep::RateLimited(retry_after_header(&resp))
            }
            Ok(resp) if !resp.status().is_success() => RetryStep::Ok(Vec::new()),
            Ok(resp) => {
                let parsed: MonthArchive =
                    resp.json().unwrap_or(MonthArchive { games: Vec::new() });
                RetryStep::Ok(parsed.games)
            }
            Err(e) => RetryStep::Err(e),
        },
        std::thread::sleep,
    );
    match res {
        Ok(games) => Ok(games),
        Err(Some(e)) => Err(e),
        Err(None) => Err(anyhow!(
            "Chess.com rate limit reached after retries. Try again in a moment."
        )),
    }
}

pub fn fetch_chesscom_games(username: &str, limit: Option<usize>) -> Result<Vec<ParsedGame>> {
    let (games, _) = fetch_chesscom_games_incremental(username, limit, None, true)?;
    Ok(games)
}

/// Fetches Chess.com standard games, collecting all batches into a Vec.
/// `limit: None` fetches the user's entire archive history without capping.
pub fn fetch_chesscom_games_incremental(
    username: &str,
    limit: Option<usize>,
    known_ids: Option<&HashSet<String>>,
    force: bool,
) -> Result<(Vec<ParsedGame>, ChessComSyncTimings)> {
    let mut all = Vec::new();
    let timings = fetch_chesscom_games_stream(
        username,
        limit,
        known_ids,
        force,
        |batch| {
            all.extend(batch);
            Ok(())
        },
        |_| {},
    )?;
    Ok((all, timings))
}

/// Streams Chess.com standard games batch-by-batch as monthly archives are fetched.
/// When `force` is false and `known_ids` is provided, stops fetching older archives as soon as
/// already-imported games are reached, and skips PGN parsing for any known `external_id`.
pub fn fetch_chesscom_games_stream<FBatch, FProg>(
    username: &str,
    limit: Option<usize>,
    known_ids: Option<&HashSet<String>>,
    force: bool,
    on_batch: FBatch,
    on_progress: FProg,
) -> Result<ChessComSyncTimings>
where
    FBatch: FnMut(Vec<ParsedGame>) -> Result<()>,
    FProg: FnMut(ChessComProgress),
{
    let handle = username.trim().to_ascii_lowercase();
    if handle.is_empty() {
        return Err(anyhow!("Chess.com username is required."));
    }

    let client = reqwest::blocking::Client::builder()
        .user_agent(USER_AGENT)
        .connect_timeout(Duration::from_secs(10))
        .timeout(Duration::from_secs(30))
        .pool_max_idle_per_host(4)
        .build()?;

    let t_arch = Instant::now();
    let archives_url = format!("https://api.chess.com/pub/player/{}/games/archives", handle);
    let archives_res = execute_with_429_retry(
        4,
        |_| match client
            .get(&archives_url)
            .header("Accept", "application/json")
            .send()
            .context("Failed to reach Chess.com API")
        {
            Ok(resp) if resp.status().as_u16() == 429 => {
                RetryStep::RateLimited(retry_after_header(&resp))
            }
            Ok(resp) => RetryStep::Ok(resp),
            Err(e) => RetryStep::Err(e),
        },
        std::thread::sleep,
    );
    let archives_resp = match archives_res {
        Ok(r) => r,
        Err(Some(e)) => return Err(e),
        Err(None) => {
            return Err(anyhow!(
                "Chess.com rate limit reached after retries. Try again in a moment."
            ));
        }
    };

    let status = archives_resp.status();
    if status.as_u16() == 404 {
        return Err(anyhow!("Chess.com user '{}' was not found.", username.trim()));
    }
    if !status.is_success() {
        return Err(anyhow!("Chess.com returned HTTP {}.", status));
    }

    let body: ArchivesResponse = archives_resp
        .json()
        .unwrap_or(ArchivesResponse { archives: Vec::new() });
    let initial_fetch_ms = t_arch.elapsed().as_millis() as u64;

    let archives_rev: Vec<String> = body.archives.into_iter().rev().collect();
    let mut timings = walk_chesscom_archives(
        &archives_rev,
        limit,
        known_ids,
        force,
        |slice| {
            if slice.len() == 1 {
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
            }
        },
        on_batch,
        on_progress,
    )?;
    timings.fetch_ms += initial_fetch_ms;
    Ok(timings)
}

fn walk_chesscom_archives<FFetch, FBatch, FProg>(
    archives_rev: &[String],
    limit: Option<usize>,
    known_ids: Option<&HashSet<String>>,
    force: bool,
    mut fetch_batch: FFetch,
    mut on_batch: FBatch,
    mut on_progress: FProg,
) -> Result<ChessComSyncTimings>
where
    FFetch: FnMut(&[String]) -> Vec<Result<Vec<RawChessComGame>>>,
    FBatch: FnMut(Vec<ParsedGame>) -> Result<()>,
    FProg: FnMut(ChessComProgress),
{
    let cap = limit.map(|n| n.max(1));
    let mut timings = ChessComSyncTimings::default();
    let mut total_collected = 0usize;
    let mut idx = 0usize;
    let archives_total = archives_rev.len();

    // On incremental sync, check 1 archive first (usually all new games are in the latest month).
    // For unbounded full-history pulls, use gentle batches of 2 to stay friendly to rate limits.
    let steady_batch = if cap.is_none() { 2 } else { 3 };
    let initial_batch = if !force && known_ids.map(|s| !s.is_empty()).unwrap_or(false) {
        1
    } else {
        steady_batch
    };
    let mut batch_size = initial_batch;

    while idx < archives_total && cap.map(|c| total_collected < c).unwrap_or(true) {
        let end = (idx + batch_size).min(archives_total);
        let slice = &archives_rev[idx..end];
        idx = end;
        batch_size = steady_batch;

        let t_fetch = Instant::now();
        let batch_results = fetch_batch(slice);
        timings.fetch_ms += t_fetch.elapsed().as_millis() as u64;
        timings.archives_fetched += slice.len();

        let mut hit_known_boundary = false;
        let mut batch_games = Vec::new();
        let t_parse = Instant::now();
        for res in batch_results {
            let games = res?;
            for item in games.into_iter().rev() {
                if cap.map(|c| total_collected + batch_games.len() >= c).unwrap_or(false) {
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
                    batch_games.push(parsed);
                }
            }
            if cap.map(|c| total_collected + batch_games.len() >= c).unwrap_or(false)
                || hit_known_boundary
            {
                break;
            }
        }
        timings.parse_ms += t_parse.elapsed().as_millis() as u64;

        if !batch_games.is_empty() {
            total_collected += batch_games.len();
            on_batch(batch_games)?;
        }
        on_progress(ChessComProgress {
            archives_done: idx,
            archives_total,
            fetched_games: total_collected,
            skipped_known: timings.skipped_known,
        });

        if hit_known_boundary {
            break;
        }
    }

    Ok(timings)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fake_raw_game(id: usize) -> RawChessComGame {
        RawChessComGame {
            rules: Some("chess".to_string()),
            pgn: Some(format!(
                "[Event \"Live Chess\"]\n[White \"palaci0s\"]\n[Black \"opp{}\"]\n[Result \"1-0\"]\n\n1. e4 e5 2. Nf3 Nc6 1-0",
                id
            )),
            url: Some(format!("https://www.chess.com/game/live/{}", id)),
            end_time: Some(1_700_000_000 + id as i64),
            time_class: Some("blitz".to_string()),
            time_control: Some("180".to_string()),
            rated: Some(true),
        }
    }

    #[test]
    fn unbounded_walk_fetches_past_50_games_across_archives_and_respects_cap() {
        let archives = vec![
            "2026/03".to_string(),
            "2026/02".to_string(),
            "2026/01".to_string(),
        ];
        let load = |url: &str| -> Vec<RawChessComGame> {
            let base = match url {
                "2026/03" => 50,
                "2026/02" => 25,
                _ => 0,
            };
            (base..base + 25).map(fake_raw_game).collect()
        };

        let mut batches = Vec::new();
        let mut progress = Vec::new();
        let mut all = Vec::new();
        let timings = walk_chesscom_archives(
            &archives,
            None,
            None,
            true,
            |slice| slice.iter().map(|u| Ok(load(u))).collect(),
            |b| {
                batches.push(b.len());
                all.extend(b);
                Ok(())
            },
            |p| progress.push(p),
        )
        .unwrap();
        assert_eq!(all.len(), 75);
        assert_eq!(timings.archives_fetched, 3);
        assert!(batches.len() >= 2);
        assert_eq!(progress.last().unwrap().fetched_games, 75);
        assert_eq!(progress.last().unwrap().archives_done, 3);

        // explicit cap stops cleanly at 20 games
        let mut capped = Vec::new();
        walk_chesscom_archives(
            &archives,
            Some(20),
            None,
            true,
            |slice| slice.iter().map(|u| Ok(load(u))).collect(),
            |b| {
                capped.extend(b);
                Ok(())
            },
            |_| {},
        )
        .unwrap();
        assert_eq!(capped.len(), 20);
    }

    #[test]
    fn incremental_walk_skips_known_ids_and_stops_at_boundary_unless_forced() {
        let archives = vec!["2026/03".to_string(), "2026/02".to_string()];
        let load = |url: &str| -> Vec<RawChessComGame> {
            if url == "2026/03" {
                vec![fake_raw_game(10), fake_raw_game(11), fake_raw_game(12)]
            } else {
                vec![fake_raw_game(1), fake_raw_game(2)]
            }
        };
        let known: HashSet<String> = ["11".to_string()].into_iter().collect();

        // incremental (!force): imports 12, hits 11, stops without fetching 2026/02
        let mut inc_games = Vec::new();
        let inc_t = walk_chesscom_archives(
            &archives,
            None,
            Some(&known),
            false,
            |slice| slice.iter().map(|u| Ok(load(u))).collect(),
            |b| {
                inc_games.extend(b);
                Ok(())
            },
            |_| {},
        )
        .unwrap();
        assert_eq!(inc_games.len(), 1);
        assert_eq!(inc_games[0].external_id.as_deref(), Some("12"));
        assert_eq!(inc_t.archives_fetched, 1);
        assert_eq!(inc_t.skipped_known, 1);

        // force: skips 11 without stopping early, imports 12, 10, 2, 1
        let mut force_games = Vec::new();
        let force_t = walk_chesscom_archives(
            &archives,
            None,
            Some(&known),
            true,
            |slice| slice.iter().map(|u| Ok(load(u))).collect(),
            |b| {
                force_games.extend(b);
                Ok(())
            },
            |_| {},
        )
        .unwrap();
        assert_eq!(force_games.len(), 4);
        assert_eq!(force_t.archives_fetched, 2);
        assert_eq!(force_t.skipped_known, 1);
    }
}
