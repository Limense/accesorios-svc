//! Per-address throttle: after too many hits from one address, wait a while.
//! Used for login failures and for public order creation.
//!
//! Kept in memory on purpose. A restart forgets the counters, which is fine
//! for a single small shop; the point is to make guessing passwords slow.

use std::collections::HashMap;
use std::sync::Mutex;
use std::time::{Duration, Instant};

pub const MAX_FAILURES: u32 = 5;
pub const WINDOW: Duration = Duration::from_secs(15 * 60);
/// When the table grows past this, forget expired entries.
const PRUNE_AT: usize = 1_000;

struct Entry {
    failures: u32,
    window_start: Instant,
}

pub struct LoginLimiter {
    entries: Mutex<HashMap<String, Entry>>,
    max: u32,
    window: Duration,
}

impl Default for LoginLimiter {
    fn default() -> Self {
        Self::with_limits(MAX_FAILURES, WINDOW)
    }
}

impl LoginLimiter {
    /// The login defaults: 5 failures per 15 minutes.
    pub fn new() -> Self {
        Self::default()
    }

    pub fn with_limits(max: u32, window: Duration) -> Self {
        Self {
            entries: Mutex::new(HashMap::new()),
            max,
            window,
        }
    }

    /// Seconds to wait when `key` is blocked, `None` when it may try.
    pub fn blocked_for(&self, key: &str, now: Instant) -> Option<u64> {
        let map = self.entries.lock().expect("limiter lock poisoned");
        let entry = map.get(key)?;
        let elapsed = now.saturating_duration_since(entry.window_start);
        if elapsed >= self.window || entry.failures < self.max {
            return None;
        }
        Some((self.window - elapsed).as_secs().max(1))
    }

    pub fn record_failure(&self, key: &str, now: Instant) {
        let mut map = self.entries.lock().expect("limiter lock poisoned");
        if map.len() >= PRUNE_AT {
            map.retain(|_, e| now.saturating_duration_since(e.window_start) < self.window);
        }
        let entry = map.entry(key.to_string()).or_insert(Entry {
            failures: 0,
            window_start: now,
        });
        if now.saturating_duration_since(entry.window_start) >= self.window {
            entry.failures = 0;
            entry.window_start = now;
        }
        entry.failures += 1;
    }

    pub fn clear(&self, key: &str) {
        self.entries
            .lock()
            .expect("limiter lock poisoned")
            .remove(key);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn blocks_after_max_failures_and_frees_after_the_window() {
        let limiter = LoginLimiter::new();
        let t0 = Instant::now();
        for _ in 0..MAX_FAILURES - 1 {
            limiter.record_failure("1.2.3.4", t0);
            assert!(limiter.blocked_for("1.2.3.4", t0).is_none());
        }
        limiter.record_failure("1.2.3.4", t0);
        assert!(limiter.blocked_for("1.2.3.4", t0).is_some());
        assert!(
            limiter.blocked_for("5.6.7.8", t0).is_none(),
            "other addresses are unaffected"
        );
        assert!(limiter.blocked_for("1.2.3.4", t0 + WINDOW).is_none());
    }

    #[test]
    fn success_clears_the_counter() {
        let limiter = LoginLimiter::new();
        let t0 = Instant::now();
        for _ in 0..MAX_FAILURES {
            limiter.record_failure("ip", t0);
        }
        limiter.clear("ip");
        assert!(limiter.blocked_for("ip", t0).is_none());
    }

    #[test]
    fn an_old_window_restarts_the_count() {
        let limiter = LoginLimiter::new();
        let t0 = Instant::now();
        for _ in 0..MAX_FAILURES - 1 {
            limiter.record_failure("ip", t0);
        }
        // One more failure, but long after: it is failure #1 of a new window.
        limiter.record_failure("ip", t0 + WINDOW + Duration::from_secs(1));
        assert!(
            limiter
                .blocked_for("ip", t0 + WINDOW + Duration::from_secs(1))
                .is_none()
        );
    }
}
