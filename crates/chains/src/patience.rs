//! How long to wait before asking a busy server again.

use std::time::{Duration, SystemTime, UNIX_EPOCH};

use reqwest::{Response, StatusCode, header::RETRY_AFTER};

/// Attempts after the first one.
pub const RETRIES: u32 = 4;
const LONGEST: Duration = Duration::from_secs(5);

/// The server declined to look at the request, so asking again is safe for every request, sending included.
pub fn is_busy(response: &Response) -> bool {
    response.status() == StatusCode::TOO_MANY_REQUESTS
}

/// What the server asks for, or twice as long each time. Guardians start at the same moment, so each waits a little
/// longer or shorter than the others.
pub fn wait(tries: u32, response: Option<&Response>) -> Duration {
    let asked = response
        .and_then(|r| r.headers().get(RETRY_AFTER)?.to_str().ok()?.parse().ok())
        .map(Duration::from_secs);
    let spread = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |t| u64::from(t.subsec_micros()) % 1000);
    let base = asked.unwrap_or(Duration::from_millis(500 << tries.min(RETRIES)));
    base.min(LONGEST) + Duration::from_millis(spread)
}
