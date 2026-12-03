//! In-process host for the shared service. The caller supplies platform signals;
//! no window, timer IPC, or remote Agent Core service is required.
use crate::service::ChatService;
use companion_core::storage::Store;
use std::{sync::Weak, time::Duration};

pub struct HostSample {
    pub utc_ms: i64,
    pub monotonic_ms: i64,
    pub foreground: bool,
    pub timezone: Option<String>,
}

#[derive(Default)]
struct RuntimeClock {
    last: Option<(i64, i64)>,
}

impl RuntimeClock {
    fn advance(&mut self, wall: i64, tick: i64) -> i64 {
        let next = self.last.map_or(wall, |(previous, sample)| {
            let elapsed = tick.saturating_sub(sample).max(0);
            let expected = previous.saturating_add(elapsed);
            // Use wall time for ordinary small drift. Changes to the system
            // clock must not extend a single tick or move the timeline back.
            if wall.abs_diff(expected) <= 2_000 {
                wall.max(previous)
            } else {
                expected
            }
        });
        self.last = Some((next, tick));
        next
    }
}

pub async fn run(
    service: Weak<ChatService>,
    interval: Duration,
    mut observe: impl FnMut() -> Option<HostSample>,
) {
    let mut clock = RuntimeClock::default();
    loop {
        let cycle = std::time::Instant::now();
        let Some(service) = service.upgrade() else {
            break;
        };
        if let Some(sample) = observe() {
            let timeline = clock.advance(sample.utc_ms, sample.monotonic_ms);
            let active = service
                .store
                .lock()
                .ok()
                .and_then(|mut store| {
                    if let Some(zone) = &sample.timezone {
                        let _ = store.remember_iana_timezone(zone);
                    }
                    store
                        .record_life_presence(timeline, sample.foreground)
                        .ok()?;
                    Some(sample.foreground || store.background_companion_enabled().ok()?)
                })
                .unwrap_or(false);
            let result = service
                .life_tick_delayed(timeline, sample.monotonic_ms, active)
                .await;
            if let Ok(store) = service.store.lock() {
                record_result(&store, result.is_ok());
            }
        }
        drop(service);
        tokio::time::sleep(interval.saturating_sub(cycle.elapsed())).await;
    }
}

fn record_result(store: &Store, success: bool) {
    let _ = store.record_companion_worker_result(if success {
        None
    } else {
        Some("LIFE_TICK_FAILED")
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn wall_clock_changes_do_not_accelerate_or_reverse_active_runtime() {
        let mut clock = RuntimeClock::default();
        assert_eq!(clock.advance(1_000_000, 42), 1_000_000);
        assert_eq!(clock.advance(1_060_000, 60_042), 1_060_000);
        assert_eq!(clock.advance(1_180_000 + 86400000, 180_042), 1_180_000);
        assert_eq!(clock.advance(1, 240_042), 1_240_000);
        assert_eq!(
            clock.advance(1_240_000 + 3600000, 3_840_042),
            1_240_000 + 3600000
        );
    }
}
