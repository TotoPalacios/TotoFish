use std::time::Duration;

use anyhow::{anyhow, Context, Result};
use serde_json::Value;

use crate::importers::pgn::{parse_pgn_game, PgnOverrides};
use crate::models::ParsedGame;

const USER_AGENT: &str = "TotoFish/0.3 (https://github.com/TotoPalacios/TotoFish)";

pub fn fetch_chesscom_games(username: &str, limit: usize) -> Result<Vec<ParsedGame>> {
    let handle = username.trim().to_ascii_lowercase();
    if handle.is_empty() {
        return Err(anyhow!("Chess.com username is required."));
    }
    let cap = limit.clamp(1, 200);

    let client = reqwest::blocking::Client::builder()
        .user_agent(USER_AGENT)
        .timeout(Duration::from_secs(25))
        .build()?;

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
        return Err(anyhow!("Chess.com rate limit reached. Try again in a few seconds."));
    }
    if !status.is_success() {
        return Err(anyhow!("Chess.com returned HTTP {}.", status));
    }

    let body: Value = archives_resp.json().unwrap_or_default();
    let archives: Vec<String> = body
        .get("archives")
        .and_then(Value::as_array)
        .map(|arr| {
            arr.iter()
                .filter_map(|v| v.as_str().map(str::to_string))
                .collect()
        })
        .unwrap_or_default();

    let mut collected = Vec::new();
    for archive_url in archives.into_iter().rev() {
        if collected.len() >= cap {
            break;
        }
        let Ok(resp) = client
            .get(&archive_url)
            .header("Accept", "application/json")
            .send()
        else {
            continue;
        };
        if resp.status().as_u16() == 429 {
            return Err(anyhow!("Chess.com rate limit reached. Try again in a few seconds."));
        }
        if !resp.status().is_success() {
            continue;
        }
        let data: Value = resp.json().unwrap_or_default();
        let Some(games) = data.get("games").and_then(Value::as_array) else {
            continue;
        };
        for item in games.iter().rev() {
            if collected.len() >= cap {
                break;
            }
            if item.get("rules").and_then(Value::as_str) != Some("chess") {
                continue;
            }
            let pgn_text = item.get("pgn").and_then(Value::as_str).unwrap_or("");
            if pgn_text.trim().is_empty() {
                continue;
            }
            let url = item.get("url").and_then(Value::as_str).map(str::to_string);
            let external_id = url
                .as_deref()
                .and_then(|u| u.trim_end_matches('/').rsplit('/').next())
                .map(str::to_string);
            let played_at = item
                .get("end_time")
                .and_then(Value::as_i64)
                .and_then(|ts| chrono::DateTime::from_timestamp(ts, 0))
                .map(|dt| dt.format("%Y-%m-%dT%H:%M:%SZ").to_string());
            let overrides = PgnOverrides {
                external_id,
                url,
                played_at,
                time_class: item
                    .get("time_class")
                    .and_then(Value::as_str)
                    .map(str::to_string),
                time_control: item
                    .get("time_control")
                    .and_then(Value::as_str)
                    .map(str::to_string),
                rated: Some(item.get("rated").and_then(Value::as_bool).unwrap_or(true)),
                eco: None,
                opening_name: None,
            };
            if let Some(parsed) = parse_pgn_game(pgn_text, "chesscom", Some(overrides)) {
                collected.push(parsed);
            }
        }
    }

    Ok(collected)
}
