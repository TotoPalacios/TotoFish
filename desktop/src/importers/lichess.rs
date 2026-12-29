use std::time::Duration;

use anyhow::{anyhow, Context, Result};
use serde_json::Value;

use crate::importers::pgn::{parse_pgn_game, PgnOverrides};
use crate::models::ParsedGame;

const USER_AGENT: &str = "TotoFish/0.3 (https://github.com/TotoPalacios/TotoFish)";

pub fn fetch_lichess_games(username: &str, limit: usize) -> Result<Vec<ParsedGame>> {
    let handle = username.trim();
    if handle.is_empty() {
        return Err(anyhow!("Lichess username is required."));
    }
    let cap = limit.clamp(1, 200);

    let client = reqwest::blocking::Client::builder()
        .user_agent(USER_AGENT)
        .timeout(Duration::from_secs(30))
        .build()?;

    let url = format!("https://lichess.org/api/games/user/{}", handle);
    let resp = client
        .get(&url)
        .header("Accept", "application/x-ndjson")
        .query(&[
            ("max", cap.to_string()),
            ("clocks", "true".to_string()),
            ("opening", "true".to_string()),
            ("pgnInJson", "true".to_string()),
            (
                "perfType",
                "ultraBullet,bullet,blitz,rapid,classical,correspondence".to_string(),
            ),
        ])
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
    let mut collected = Vec::new();
    for line in text.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }
        let Ok(item) = serde_json::from_str::<Value>(trimmed) else {
            continue;
        };
        if item.get("variant").and_then(Value::as_str) != Some("standard") {
            continue;
        }
        let pgn_text = item.get("pgn").and_then(Value::as_str).unwrap_or("");
        if pgn_text.trim().is_empty() {
            continue;
        }
        let game_id = item.get("id").and_then(Value::as_str).map(str::to_string);
        let url = game_id.as_ref().map(|id| format!("https://lichess.org/{}", id));
        let played_at = item
            .get("createdAt")
            .and_then(Value::as_i64)
            .and_then(chrono::DateTime::from_timestamp_millis)
            .map(|dt| dt.format("%Y-%m-%dT%H:%M:%SZ").to_string());
        let opening = item.get("opening");
        let overrides = PgnOverrides {
            external_id: game_id,
            url,
            played_at,
            time_class: item.get("speed").and_then(Value::as_str).map(str::to_string),
            time_control: None,
            rated: Some(item.get("rated").and_then(Value::as_bool).unwrap_or(true)),
            eco: opening
                .and_then(|o| o.get("eco"))
                .and_then(Value::as_str)
                .map(str::to_string),
            opening_name: opening
                .and_then(|o| o.get("name"))
                .and_then(Value::as_str)
                .map(str::to_string),
        };
        if let Some(parsed) = parse_pgn_game(pgn_text, "lichess", Some(overrides)) {
            collected.push(parsed);
        }
    }

    Ok(collected)
}
