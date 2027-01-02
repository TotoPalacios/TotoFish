pub mod chesscom;
pub mod lichess;
pub mod pgn;

use std::time::Duration;

/// Parses an integer `Retry-After` header in seconds, clamped to 1..=30s.
pub fn parse_retry_after_secs(header_val: Option<&str>) -> Option<u64> {
    let raw = header_val?.trim();
    let secs = raw.parse::<u64>().ok()?;
    Some(secs.clamp(1, 30))
}

/// Computes backoff duration for an HTTP 429 response.
/// Honors `Retry-After` when present; otherwise uses exponential backoff (0.5s, 1s, 2s, 4s, 8s).
pub fn compute_rate_limit_backoff(retry_after: Option<&str>, attempt: u32) -> Duration {
    if let Some(secs) = parse_retry_after_secs(retry_after) {
        return Duration::from_secs(secs);
    }
    let ms = (500_u64 << attempt.min(4)).min(10_000);
    Duration::from_millis(ms)
}

#[derive(Debug)]
pub enum RetryStep<T, E> {
    Ok(T),
    RateLimited(Option<String>),
    Err(E),
}

/// Executes a request closure with retry/backoff on HTTP 429.
/// Returns `Err(None)` if all retries were exhausted due to rate limiting.
pub fn execute_with_429_retry<T, E, FSend, FSleep>(
    max_retries: u32,
    mut send: FSend,
    mut sleep: FSleep,
) -> std::result::Result<T, Option<E>>
where
    FSend: FnMut(u32) -> RetryStep<T, E>,
    FSleep: FnMut(Duration),
{
    let mut attempt = 0u32;
    loop {
        match send(attempt) {
            RetryStep::Ok(val) => return Ok(val),
            RetryStep::Err(err) => return Err(Some(err)),
            RetryStep::RateLimited(retry_after) => {
                if attempt >= max_retries {
                    return Err(None);
                }
                sleep(compute_rate_limit_backoff(retry_after.as_deref(), attempt));
                attempt += 1;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rate_limit_backoff_honors_retry_after_and_exponential_fallback() {
        assert_eq!(
            compute_rate_limit_backoff(Some("3"), 0),
            Duration::from_secs(3)
        );
        // large values clamp safely to 30s, zero clamps to 1s
        assert_eq!(
            compute_rate_limit_backoff(Some("120"), 0),
            Duration::from_secs(30)
        );
        assert_eq!(
            compute_rate_limit_backoff(Some("0"), 0),
            Duration::from_secs(1)
        );
        // exponential fallback when Retry-After is missing or non-numeric
        assert_eq!(
            compute_rate_limit_backoff(None, 0),
            Duration::from_millis(500)
        );
        assert_eq!(
            compute_rate_limit_backoff(Some("invalid"), 1),
            Duration::from_millis(1000)
        );
        assert_eq!(
            compute_rate_limit_backoff(None, 2),
            Duration::from_millis(2000)
        );
        assert_eq!(
            compute_rate_limit_backoff(None, 5),
            Duration::from_millis(8000)
        );
    }

    #[test]
    fn execute_with_429_retry_retries_then_succeeds_or_exhausts() {
        let mut sleeps = Vec::new();
        let res: std::result::Result<&str, Option<&str>> = execute_with_429_retry(
            3,
            |attempt| match attempt {
                0 => RetryStep::RateLimited(Some("2".to_string())),
                1 => RetryStep::RateLimited(None),
                _ => RetryStep::Ok("done"),
            },
            |d| sleeps.push(d),
        );
        assert_eq!(res, Ok("done"));
        assert_eq!(
            sleeps,
            vec![Duration::from_secs(2), Duration::from_millis(1000)]
        );

        let mut sleeps_exhaust = Vec::new();
        let exhausted: std::result::Result<&str, Option<&str>> = execute_with_429_retry(
            2,
            |_| RetryStep::RateLimited(None),
            |d| sleeps_exhaust.push(d),
        );
        assert_eq!(exhausted, Err(None));
        assert_eq!(sleeps_exhaust.len(), 2);
    }
}
