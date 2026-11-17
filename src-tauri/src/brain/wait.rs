//! How long to wait for an AI server. Applied twice: until the reply starts
//! (headers), and between stream chunks, so a long answer that keeps coming
//! is never cut, but a server that goes quiet is. Local models get far more
//! time: on a CPU, reading the prompt alone can take a minute or more.

use super::errors::{is_local, BrainError};
use std::future::Future;
use std::time::Duration;

pub const CLOUD: Duration = Duration::from_secs(60);
pub const LOCAL: Duration = Duration::from_secs(300);

pub fn limit_for(base_url: &str) -> Duration {
    if is_local(base_url) { LOCAL } else { CLOUD }
}

/// `fut`, or BrainError::Timeout once `limit` passes.
pub async fn within<T>(limit: Duration, fut: impl Future<Output = T>) -> Result<T, BrainError> {
    tokio::time::timeout(limit, fut).await.map_err(|_| BrainError::Timeout(limit.as_secs()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cloud_waits_a_minute_local_five() {
        assert_eq!(limit_for("https://generativelanguage.googleapis.com/v1beta/openai"), CLOUD);
        assert_eq!(limit_for("http://localhost:11434/v1"), LOCAL);
        assert_eq!(limit_for("http://127.0.0.1:1234/v1"), LOCAL);
    }

    #[test]
    fn times_out_or_passes_through() {
        tauri::async_runtime::block_on(async {
            let slow = within(Duration::from_millis(20), tokio::time::sleep(Duration::from_secs(5))).await;
            assert_eq!(slow.unwrap_err(), BrainError::Timeout(0));
            assert_eq!(within(Duration::from_secs(1), async { 7 }).await.unwrap(), 7);
        });
    }
}
