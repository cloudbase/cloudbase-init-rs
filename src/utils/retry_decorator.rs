//! Mirrors `cloudbaseinit.utils.retry_decorator`.

use std::time::{Duration, Instant};

/// Retry a fallible action.
///
/// * `max_retry_count`: maximum number of retries. `Some(0)` performs no
///   retry; `None` means no limit.
/// * `timeout`: overall retry deadline; `None` or zero means no limit.
/// * `inc_sleep_time` / `max_sleep_time`: sleep time grows by
///   `inc_sleep_time` on each retry up to `max_sleep_time`.
///
/// The semantics mirror the Python decorator: an action that fails is retried
/// while retries/time remain, sleeping before the next attempt.
pub fn retry<F, T, E>(
    max_retry_count: Option<usize>,
    timeout: Option<Duration>,
    inc_sleep_time: Duration,
    max_sleep_time: Duration,
    mut action: F,
) -> std::result::Result<T, E>
where
    F: FnMut() -> std::result::Result<T, E>,
{
    let mut try_count: usize = 0;
    let mut sleep_time = Duration::ZERO;
    let time_start = Instant::now();

    loop {
        match action() {
            Ok(value) => return Ok(value),
            Err(exc) => {
                let time_elapsed = time_start.elapsed();
                let time_left = timeout.map(|t| t.saturating_sub(time_elapsed));
                let tries_left = max_retry_count.map(|max| max.saturating_sub(try_count));

                let within_time = match timeout {
                    None => true,
                    Some(t) if t.is_zero() => true,
                    Some(_) => time_left.map(|left| !left.is_zero()).unwrap_or(false),
                };
                let within_tries = match tries_left {
                    None => true,
                    Some(left) => left > 0,
                };

                if !(within_tries && within_time) {
                    return Err(exc);
                }

                try_count += 1;
                sleep_time = std::cmp::min(sleep_time + inc_sleep_time, max_sleep_time);
                if let Some(left) = time_left {
                    if timeout.map(|t| !t.is_zero()).unwrap_or(false) {
                        sleep_time = std::cmp::min(sleep_time, left);
                    }
                }
                let _ = &exc;
                log::debug!(
                    "Got expected exception. Retries left: {tries_left:?}. \
                     Retrying in {sleep_time:?}."
                );
                std::thread::sleep(sleep_time);
            }
        }
    }
}
