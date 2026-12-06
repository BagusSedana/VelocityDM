use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};
use tokio::sync::Mutex;
use tokio::time::sleep;

pub struct TokenBucketLimiter {
    limit_bps: AtomicU64,
    state: Mutex<BucketState>,
}

struct BucketState {
    tokens: f64,
    last_refill: Instant,
    last_seen_limit: u64,
}

impl TokenBucketLimiter {
    /// `limit_bps == 0` means unlimited.
    pub fn new(limit_bps: u64) -> Self {
        Self {
            limit_bps: AtomicU64::new(limit_bps),
            state: Mutex::new(BucketState {
                tokens: 0.0,
                last_refill: Instant::now(),
                last_seen_limit: limit_bps,
            }),
        }
    }

    pub fn set_limit(&self, limit_bps: u64) {
        self.limit_bps.store(limit_bps, Ordering::SeqCst);
    }

    pub fn limit(&self) -> u64 {
        self.limit_bps.load(Ordering::SeqCst)
    }

    pub async fn acquire(&self, bytes: usize) {
        let limit = self.limit_bps.load(Ordering::Relaxed);
        if limit == 0 || bytes == 0 {
            return;
        }

        let wait_duration = {
            let mut st = self.state.lock().await;
            let now = Instant::now();
            if st.last_seen_limit != limit {
                // Reset burst credit whenever limit changes live
                st.tokens = 0.0;
                st.last_refill = now;
                st.last_seen_limit = limit;
            }
            let elapsed = now.duration_since(st.last_refill).as_secs_f64();
            st.last_refill = now;
            let rate = limit as f64;
            // Small burst window (0.25s) keeps throttling responsive without long pauses
            let burst = (rate * 0.25).max(16384.0);
            st.tokens = (st.tokens + elapsed * rate).min(burst);
            st.tokens -= bytes as f64;
            if st.tokens < 0.0 {
                let deficit = -st.tokens;
                Some(Duration::from_secs_f64((deficit / rate).min(1.0)))
            } else {
                None
            }
        };

        if let Some(dur) = wait_duration {
            sleep(dur).await;
        }
    }
}

/// Applies both global and per-task rate limits cleanly without pausing active workers.
pub struct CompositeLimiter {
    global: Arc<TokenBucketLimiter>,
    task: Arc<TokenBucketLimiter>,
}

impl CompositeLimiter {
    pub fn new(global: Arc<TokenBucketLimiter>, task: Arc<TokenBucketLimiter>) -> Self {
        Self { global, task }
    }

    pub async fn acquire(&self, bytes: usize) {
        self.global.acquire(bytes).await;
        self.task.acquire(bytes).await;
    }

    pub fn task_limiter(&self) -> &Arc<TokenBucketLimiter> {
        &self.task
    }

    /// Returns the effective bytes-per-second cap (0 = unlimited).
    pub fn effective_limit_bps(&self) -> u64 {
        match (self.global.limit(), self.task.limit()) {
            (0, t) => t,
            (g, 0) => g,
            (g, t) => g.min(t),
        }
    }
}

pub struct EmaSpeedMeter {
    last_bytes: u64,
    last_time: Instant,
    ema_bps: f64,
    alpha: f64,
}

impl EmaSpeedMeter {
    pub fn new(initial_bytes: u64) -> Self {
        Self {
            last_bytes: initial_bytes,
            last_time: Instant::now(),
            ema_bps: 0.0,
            alpha: 0.3,
        }
    }

    /// Returns `(smoothed_speed_bps, eta_seconds)`.
    pub fn sample(&mut self, current_bytes: u64, total_size: Option<u64>) -> (u64, Option<u64>) {
        let now = Instant::now();
        let dt = now.duration_since(self.last_time).as_secs_f64();
        if dt >= 0.05 {
            let delta = current_bytes.saturating_sub(self.last_bytes) as f64;
            let instant_bps = delta / dt;
            if self.ema_bps == 0.0 {
                self.ema_bps = instant_bps;
            } else {
                self.ema_bps = self.alpha * instant_bps + (1.0 - self.alpha) * self.ema_bps;
            }
            self.last_bytes = current_bytes;
            self.last_time = now;
        }

        let speed = self.ema_bps.max(0.0) as u64;
        let eta = match (total_size, speed) {
            (Some(total), s) if s > 0 && total >= current_bytes => Some((total - current_bytes) / s),
            (Some(total), _) if current_bytes >= total => Some(0),
            _ => None,
        };
        (speed, eta)
    }
}
