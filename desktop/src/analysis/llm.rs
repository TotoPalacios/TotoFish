use std::env;
use std::time::Duration;

use anyhow::{anyhow, Context, Result};
use serde_json::{json, Value};

use crate::chess_util::pv_to_san;
use crate::config::EngineSettings;
use crate::models::MoveReview;

fn clean_text(text: &str) -> String {
    text.replace('\u{2014}', "-")
        .replace('\u{2013}', "-")
        .trim()
        .to_string()
}

fn format_score(cp: Option<i32>, mate: Option<i32>) -> String {
    if let Some(m) = mate {
        return if m > 0 {
            format!("M{}", m)
        } else {
            format!("-M{}", m.abs())
        };
    }
    match cp {
        Some(v) => format!("{:+.2}", v as f64 / 100.0),
        None => "0.00".to_string(),
    }
}

fn resolve_api_key(settings: &EngineSettings) -> Option<String> {
    settings
        .llm_api_key
        .clone()
        .filter(|s| !s.trim().is_empty())
        .or_else(|| env::var("TOTOFISH_LLM_API_KEY").ok().filter(|s| !s.is_empty()))
        .or_else(|| env::var("OPENAI_API_KEY").ok().filter(|s| !s.is_empty()))
}

fn build_prompt(mv: &MoveReview, opening_name: Option<&str>) -> String {
    let best_line = pv_to_san(&mv.fen_before, &mv.best_pv, 5).join(" ");
    let played_line = pv_to_san(&mv.fen_before, &mv.played_pv, 5).join(" ");
    let tags = if mv.tactical_tags.is_empty() {
        "none".to_string()
    } else {
        mv.tactical_tags.join(", ")
    };
    let opening = opening_name
        .filter(|s| !s.is_empty())
        .map(|s| format!("Opening: {}\n", s))
        .unwrap_or_default();
    let sep = if mv.color == "white" { "." } else { "..." };
    format!(
        "Rewrite this chess move review into 1-2 short, plain, clinical sentences for a club player. \
Use only the verified Stockfish facts below. Do not invent moves, tactics, or lines. \
Avoid hype, emojis, and em/en dashes.\n\n\
{opening}\
Move played: {}{sep} {}\n\
Grade: {}\n\
Eval (White POV): {} -> {}\n\
Win% drop: {:.1}\n\
Best move: {}\n\
Engine best line: {}\n\
Played line: {}\n\
Detected tags: {tags}\n\
Deterministic summary: {} - {}\n\n\
Output only the concise explanation sentence(s).",
        mv.move_number,
        mv.san,
        mv.classification,
        format_score(mv.eval_before_cp, mv.mate_before),
        format_score(mv.eval_after_cp, mv.mate_after),
        mv.win_loss,
        mv.best_san.as_deref().unwrap_or("n/a"),
        if best_line.is_empty() { "n/a" } else { &best_line },
        if played_line.is_empty() { "n/a" } else { &played_line },
        mv.headline,
        mv.explanation
    )
}

fn call_llm(settings: &EngineSettings, prompt: &str, timeout_secs: u64) -> Result<String> {
    let base = settings.llm_base_url.trim().trim_end_matches('/');
    let client = reqwest::blocking::Client::builder()
        .timeout(Duration::from_secs(timeout_secs))
        .build()?;

    let (url, payload, auth_key) = if settings.llm_provider == "ollama" {
        (
            format!("{}/api/chat", base),
            json!({
                "model": settings.llm_model,
                "stream": false,
                "messages": [
                    { "role": "system", "content": "You are a concise chess analyst grounded strictly in Stockfish data." },
                    { "role": "user", "content": prompt }
                ],
                "options": { "temperature": 0.2 }
            }),
            None,
        )
    } else {
        let u = if base.ends_with("/v1") {
            format!("{}/chat/completions", base)
        } else {
            format!("{}/v1/chat/completions", base)
        };
        (
            u,
            json!({
                "model": settings.llm_model,
                "temperature": 0.2,
                "max_tokens": 140,
                "messages": [
                    { "role": "system", "content": "You are a concise chess analyst grounded strictly in Stockfish data." },
                    { "role": "user", "content": prompt }
                ]
            }),
            resolve_api_key(settings),
        )
    };

    let mut req = client.post(&url).json(&payload);
    if let Some(key) = auth_key {
        req = req.bearer_auth(key);
    }
    let resp = req.send().context("Failed to reach LLM endpoint")?;
    if !resp.status().is_success() {
        return Err(anyhow!("LLM returned HTTP {}", resp.status()));
    }
    let data: Value = resp.json().unwrap_or_default();
    let content = if settings.llm_provider == "ollama" {
        data.get("message")
            .and_then(|m| m.get("content"))
            .and_then(Value::as_str)
            .unwrap_or("")
    } else {
        data.get("choices")
            .and_then(Value::as_array)
            .and_then(|c| c.first())
            .and_then(|c| c.get("message"))
            .and_then(|m| m.get("content"))
            .and_then(Value::as_str)
            .unwrap_or("")
    };
    let cleaned = clean_text(content);
    if cleaned.is_empty() {
        return Err(anyhow!("LLM returned an empty response."));
    }
    Ok(cleaned)
}

pub fn narrate_move(
    settings: &EngineSettings,
    mv: &MoveReview,
    opening_name: Option<&str>,
    strict: bool,
) -> Result<(String, String)> {
    if !settings.llm_enabled && !strict {
        return Ok((mv.headline.clone(), mv.explanation.clone()));
    }
    let prompt = build_prompt(mv, opening_name);
    match call_llm(settings, &prompt, 20) {
        Ok(text) => Ok((mv.headline.clone(), text)),
        Err(err) if strict => Err(err),
        Err(_) => Ok((mv.headline.clone(), mv.explanation.clone())),
    }
}

pub fn test_llm_connection(settings: &EngineSettings) -> Result<String> {
    let reply = call_llm(settings, "Reply with the single word OK.", 12)?;
    Ok(reply.chars().take(80).collect())
}
