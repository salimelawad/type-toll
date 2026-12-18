use std::collections::HashMap;
use std::sync::Arc;
use std::time::{Duration, Instant, SystemTime};

use crate::platform;
use crate::state::AppState;

const WATCHDOG_INTERVAL_MS: u64 = 1500;
const STARTUP_GRACE_SECS: u64 = 7;
const SLEEP_DRIFT_THRESHOLD_SECS: u64 = 15;

pub fn spawn_watchdog_and_timer(state: Arc<AppState>) {
    tokio::spawn(async move {
        let mut first_seen_unverified: HashMap<String, Instant> = HashMap::new();
        let mut last_wall = SystemTime::now();
        let mut interval = tokio::time::interval(Duration::from_millis(WATCHDOG_INTERVAL_MS));

        loop {
            interval.tick().await;

            // Wall-clock jump failsafe for Windows Modern Standby (S0ix) where
            // PBT_APMSUSPEND may be delayed or skipped.
            let now_wall = SystemTime::now();
            if let Ok(elapsed) = now_wall.duration_since(last_wall) {
                if elapsed > Duration::from_secs(SLEEP_DRIFT_THRESHOLD_SECS) {
                    tracing::info!(
                        "Detected wall-clock jump of {}s; re-locking as sleep failsafe",
                        elapsed.as_secs()
                    );
                    state.lock("sleep_detected");
                }
            }
            last_wall = now_wall;

            // Check unlock timer expiration
            state.check_timer_expiry();

            // Cross-browser heartbeat watchdog
            let (onboarding_complete, locked, server_listening, watched_browsers) =
                state.watchdog_context();
            if !onboarding_complete || !locked || !server_listening {
                first_seen_unverified.clear();
                continue;
            }

            let visible_exes = platform::list_visible_window_executables();

            for browser in watched_browsers.iter().filter(|b| b.enabled) {
                let is_visible = browser
                    .executables
                    .iter()
                    .any(|exe| visible_exes.contains(&exe.to_ascii_lowercase()));

                if !is_visible {
                    first_seen_unverified.remove(&browser.id);
                    continue;
                }

                if state.has_fresh_heartbeat(&browser.id) {
                    first_seen_unverified.remove(&browser.id);
                    continue;
                }

                let first_seen = *first_seen_unverified
                    .entry(browser.id.clone())
                    .or_insert_with(Instant::now);

                if first_seen.elapsed() >= Duration::from_secs(STARTUP_GRACE_SECS) {
                    tracing::warn!(
                        "Terminating '{}' ({:?}): visible window with no active extension heartbeat",
                        browser.name,
                        browser.executables
                    );
                    let killed = platform::terminate_processes_by_stems(&browser.executables);
                    tracing::info!("Terminated {} process(es) for '{}'", killed, browser.name);
                    first_seen_unverified.remove(&browser.id);
                }
            }
        }
    });
}
