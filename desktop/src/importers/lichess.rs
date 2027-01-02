use std::collections::HashSet;
use std::io::{BufRead, BufReader};
use std::time::{Duration, Instant};

use anyhow::{anyhow, Context, Result};
use serde::Deserialize;

use crate::importers::pgn::{parse_pgn_game, PgnOverrides};
use crate::importers::{execute_with_429_retry, RetryStep};
use crate::models::ParsedGame;

const USER_AGENT: &str = "TotoFish/0.12 (https://github.com/TotoPalacios/TotoFish)";

#[derive(Debug, Default, Clone, Copy)]
pub struct LichessSyncTimings {
    pub fetch_ms: u64,
    pub parse_ms: u64,
    pub skipped_known: usize,
}

#[derive(Debug, Clone, Copy)]
pub struct LichessProgress {
    pub fetched_games: usize,
    pub skipped_known: usize,
}

#[derive(Deserialize)]
struct RawLichessOpening {
    #[serde(default)]
    eco: Option<String>,
    #[serde(default)]
    name: Option<String>,
}

#[derive(Deserialize)]
struct RawLichessGame {
    #[serde(default)]
    id: Option<String>,
    #[serde(default)]
    variant: Option<String>,
    #[serde(default)]
    pgn: Option<String>,
    #[serde(default, rename = "createdAt")]
    created_at: Option<i64>,
    #[serde(default)]
    speed: Option<String>,
    #[serde(default)]
    rated: Option<bool>,
    #[serde(default)]
    opening: Option<RawLichessOpening>,
}

/// Builds query params for the Lichess games export endpoint.
/// Omits `max` when `limit` is `None` so the full game history streams back.
pub fn build_lichess_query(
    limit: Option<usize>,
    since_ms: Option<i64>,
    force: bool,
) -> Vec<(&'static str, String)> {
    let mut query: Vec<(&'static str, String)> = vec![
        ("clocks", "true".to_string()),
        ("opening", "true".to_string()),
        ("pgnInJson", "true".to_string()),
        (
            "perfType",
            "ultraBullet,bullet,blitz,rapid,classical,correspondence".to_string(),
        ),
    ];
    if let Some(n) = limit {
        query.push(("max", n.max(1).to_string()));
    }
    if !force {
        if let Some(ms) = since_ms {
            query.push(("since", (ms + 1).to_string()));
        }
    }
    query
}

pub fn fetch_lichess_games(username: &str, limit: Option<usize>) -> Result<Vec<ParsedGame>> {
    let (games, _) = fetch_lichess_games_incremental(username, limit, None, None, true)?;
    Ok(games)
}

/// Fetches Lichess standard games, collecting all streamed batches into a Vec.
pub fn fetch_lichess_games_incremental(
    username: &str,
    limit: Option<usize>,
    known_ids: Option<&HashSet<String>>,
    since_ms: Option<i64>,
    force: bool,
) -> Result<(Vec<ParsedGame>, LichessSyncTimings)> {
    let mut all = Vec::new();
    let timings = fetch_lichess_games_stream(
        username,
        limit,
        known_ids,
        since_ms,
        force,
        |batch| {
            all.extend(batch);
            Ok(())
        },
        |_| {},
    )?;
    Ok((all, timings))
}

/// Streams Lichess standard games line-by-line without buffering the full response in RAM.
/// `limit: None` omits `max` and streams the user's entire history.
pub fn fetch_lichess_games_stream<FBatch, FProg>(
    username: &str,
    limit: Option<usize>,
    known_ids: Option<&HashSet<String>>,
    since_ms: Option<i64>,
    force: bool,
    on_batch: FBatch,
    on_progress: FProg,
) -> Result<LichessSyncTimings>
where
    FBatch: FnMut(Vec<ParsedGame>) -> Result<()>,
    FProg: FnMut(LichessProgress),
{
    let handle = username.trim();
    if handle.is_empty() {
        return Err(anyhow!("Lichess username is required."));
    }

    let timeout = if limit.is_none() {
        Duration::from_secs(600)
    } else {
        Duration::from_secs(45)
    };
    let client = reqwest::blocking::Client::builder()
        .user_agent(USER_AGENT)
        .connect_timeout(Duration::from_secs(10))
        .timeout(timeout)
        .build()?;

    let url = format!("https://lichess.org/api/games/user/{}", handle);
    let query = build_lichess_query(limit, since_ms, force);

    let t_fetch = Instant::now();
    let res = execute_with_429_retry(
        4,
        |_| match client
            .get(&url)
            .header("Accept", "application/x-ndjson")
            .query(&query)
            .send()
            .context("Failed to reach Lichess API")
        {
            Ok(resp) if resp.status().as_u16() == 429 => {
                let ra = resp
                    .headers()
                    .get("retry-after")
                    .and_then(|v| v.to_str().ok())
                    .map(str::to_string);
                RetryStep::RateLimited(ra)
            }
            Ok(resp) => RetryStep::Ok(resp),
            Err(e) => RetryStep::Err(e),
        },
        std::thread::sleep,
    );
    let resp = match res {
        Ok(r) => r,
        Err(Some(e)) => return Err(e),
        Err(None) => {
            return Err(anyhow!(
                "Lichess rate limit reached after retries. Try again in a moment."
            ));
        }
    };

    let status = resp.status();
    if status.as_u16() == 404 {
        return Err(anyhow!("Lichess user '{}' was not found.", handle));
    }
    if !status.is_success() {
        return Err(anyhow!("Lichess returned HTTP {}.", status));
    }

    let header_ms = t_fetch.elapsed().as_millis() as u64;
    let reader = BufReader::new(resp);
    let (_total, mut timings) =
        parse_lichess_ndjson_stream(reader, limit, known_ids, 100, on_batch, on_progress)?;
    timings.fetch_ms = header_ms;
    Ok(timings)
}

fn parse_lichess_ndjson_stream<R, FBatch, FProg>(
    reader: R,
    limit: Option<usize>,
    known_ids: Option<&HashSet<String>>,
    batch_size: usize,
    mut on_batch: FBatch,
    mut on_progress: FProg,
) -> Result<(usize, LichessSyncTimings)>
where
    R: BufRead,
    FBatch: FnMut(Vec<ParsedGame>) -> Result<()>,
    FProg: FnMut(LichessProgress),
{
    let cap = limit.map(|n| n.max(1));
    let flush_at = batch_size.max(1);
    let mut timings = LichessSyncTimings::default();
    let mut batch = Vec::new();
    let mut total = 0usize;

    let t_parse = Instant::now();
    for line_res in reader.lines() {
        if cap.map(|c| total + batch.len() >= c).unwrap_or(false) {
            break;
        }
        let line = line_res.context("Failed reading Lichess stream")?;
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }
        let Ok(item) = serde_json::from_str::<RawLichessGame>(trimmed) else {
            continue;
        };
        if item.variant.as_deref() != Some("standard") {
            continue;
        }
        if let (Some(known), Some(ref id)) = (known_ids, &item.id) {
            if known.contains(id) {
                timings.skipped_known += 1;
                continue;
            }
        }
        let Some(pgn_text) = item.pgn.as_deref() else {
            continue;
        };
        if pgn_text.trim().is_empty() {
            continue;
        }
        let url = item
            .id
            .as_ref()
            .map(|id| format!("https://lichess.org/{}", id));
        let played_at = item
            .created_at
            .and_then(chrono::DateTime::from_timestamp_millis)
            .map(|dt| dt.format("%Y-%m-%dT%H:%M:%SZ").to_string());
        let (eco, opening_name) = match item.opening {
            Some(o) => (o.eco, o.name),
            None => (None, None),
        };
        let overrides = PgnOverrides {
            external_id: item.id,
            url,
            played_at,
            time_class: item.speed,
            time_control: None,
            rated: Some(item.rated.unwrap_or(true)),
            eco,
            opening_name,
        };
        if let Some(parsed) = parse_pgn_game(pgn_text, "lichess", Some(overrides)) {
            batch.push(parsed);
            if batch.len() >= flush_at {
                total += batch.len();
                on_batch(std::mem::take(&mut batch))?;
                on_progress(LichessProgress {
                    fetched_games: total,
                    skipped_known: timings.skipped_known,
                });
            }
        }
    }

    if !batch.is_empty() {
        total += batch.len();
        on_batch(batch)?;
        on_progress(LichessProgress {
            fetched_games: total,
            skipped_known: timings.skipped_known,
        });
    }
    timings.parse_ms = t_parse.elapsed().as_millis() as u64;
    Ok((total, timings))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Cursor;

    #[test]
    fn build_lichess_query_omits_max_when_unbounded() {
        let unbounded = build_lichess_query(None, None, true);
        assert!(unbounded.iter().all(|(k, _)| *k != "max"));
        assert!(unbounded.iter().all(|(k, _)| *k != "since"));

        let bounded = build_lichess_query(Some(50), Some(1000), false);
        assert!(bounded.iter().any(|(k, v)| *k == "max" && v == "50"));
        assert!(bounded.iter().any(|(k, v)| *k == "since" && v == "1001"));
    }

    #[test]
    fn ndjson_stream_parses_past_50_skips_known_and_respects_cap() {
        let mut lines = String::new();
        for i in 0..65usize {
            let line = format!(
                "{{\"id\":\"g{}\",\"variant\":\"standard\",\"createdAt\":{},\"speed\":\"blitz\",\"rated\":true,\"pgn\":\"[White \\\"a\\\"]\\n[Black \\\"b{}\\\"]\\n[Result \\\"1-0\\\"]\\n\\n1. e4 e5 1-0\"}}\n",
                i,
                1_700_000_000_000_i64 + i as i64,
                i
            );
            lines.push_str(&line);
        }

        let known: HashSet<String> = ["g0".to_string(), "g1".to_string(), "g2".to_string()]
            .into_iter()
            .collect();
        let mut batches = Vec::new();
        let mut games = Vec::new();
        let (total, timings) = parse_lichess_ndjson_stream(
            Cursor::new(lines.as_bytes()),
            None,
            Some(&known),
            20,
            |b| {
                batches.push(b.len());
                games.extend(b);
                Ok(())
            },
            |_| {},
        )
        .unwrap();
        assert_eq!(total, 62);
        assert_eq!(games.len(), 62);
        assert_eq!(timings.skipped_known, 3);
        assert_eq!(batches, vec![20, 20, 20, 2]);

        let mut capped = Vec::new();
        let (cap_total, _) = parse_lichess_ndjson_stream(
            Cursor::new(lines.as_bytes()),
            Some(12),
            None,
            20,
            |b| {
                capped.extend(b);
                Ok(())
            },
            |_| {},
        )
        .unwrap();
        assert_eq!(cap_total, 12);
        assert_eq!(capped.len(), 12);
    }
}
