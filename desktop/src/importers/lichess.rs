use std::collections::HashSet;
use std::time::{Duration, Instant};

use anyhow::{anyhow, Context, Result};
use serde::Deserialize;

use crate::importers::pgn::{parse_pgn_game, PgnOverrides};
use crate::models::ParsedGame;

const USER_AGENT: &str = "TotoFish/0.9 (https://github.com/TotoPalacios/TotoFish)";

#[derive(Debug, Default, Clone, Copy)]
pub struct LichessSyncTimings {
    pub fetch_ms: u64,
    pub parse_ms: u64,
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

pub fn fetch_lichess_games(username: &str, limit: usize) -> Result<Vec<ParsedGame>> {
    let (games, _) = fetch_lichess_games_incremental(username, limit, None, None, true)?;
    Ok(games)
}

/// Fetches recent Lichess standard games.
/// When `force` is false and `since_ms` is available, passes `since` to Lichess so only newer
/// games are streamed, and skips PGN parsing for any already-known `external_id`.
pub fn fetch_lichess_games_incremental(
    username: &str,
    limit: usize,
    known_ids: Option<&HashSet<String>>,
    since_ms: Option<i64>,
    force: bool,
) -> Result<(Vec<ParsedGame>, LichessSyncTimings)> {
    let handle = username.trim();
    if handle.is_empty() {
        return Err(anyhow!("Lichess username is required."));
    }
    let cap = limit.clamp(1, 200);
    let mut timings = LichessSyncTimings::default();

    let client = reqwest::blocking::Client::builder()
        .user_agent(USER_AGENT)
        .connect_timeout(Duration::from_secs(8))
        .timeout(Duration::from_secs(25))
        .build()?;

    let url = format!("https://lichess.org/api/games/user/{}", handle);
    let mut query: Vec<(&str, String)> = vec![
        ("max", cap.to_string()),
        ("clocks", "true".to_string()),
        ("opening", "true".to_string()),
        ("pgnInJson", "true".to_string()),
        (
            "perfType",
            "ultraBullet,bullet,blitz,rapid,classical,correspondence".to_string(),
        ),
    ];
    if !force {
        if let Some(ms) = since_ms {
            query.push(("since", (ms + 1).to_string()));
        }
    }

    let t_fetch = Instant::now();
    let resp = client
        .get(&url)
        .header("Accept", "application/x-ndjson")
        .query(&query)
        .send()
        .context("Failed to reach Lichess API")?;

    let status = resp.status();
    if status.as_u16() == 404 {
        return Err(anyhow!("Lichess user '{}' was not found.", handle));
    }
    if status.as_u16() == 429 {
        return Err(anyhow!("Lichess rate limit reached. Try again in a moment."));
    }
    if !status.is_success() {
        return Err(anyhow!("Lichess returned HTTP {}.", status));
    }

    let text = resp.text().unwrap_or_default();
    timings.fetch_ms = t_fetch.elapsed().as_millis() as u64;

    let t_parse = Instant::now();
    let mut collected = Vec::new();
    for line in text.lines() {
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
            collected.push(parsed);
        }
    }
    timings.parse_ms = t_parse.elapsed().as_millis() as u64;

    Ok((collected, timings))
}
