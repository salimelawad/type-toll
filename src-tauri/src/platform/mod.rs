use std::collections::HashSet;
use std::sync::Arc;

#[cfg(target_os = "windows")]
mod windows;
#[cfg(not(target_os = "windows"))]
mod stub;

/// Starts OS-native listeners for screen lock, sleep, logout, and shutdown.
/// Calls `on_relock(reason)` whenever a reset trigger fires.
pub fn start_session_and_power_hooks(on_relock: Arc<dyn Fn(&'static str) + Send + Sync>) {
    #[cfg(target_os = "windows")]
    windows::start_session_and_power_hooks(on_relock);
    #[cfg(not(target_os = "windows"))]
    stub::start_session_and_power_hooks(on_relock);
}

/// Returns lowercased executable file stems (e.g. `"chrome"`, `"msedge"`, `"firefox"`)
/// for processes that currently own at least one visible, non-cloaked top-level window.
pub fn list_visible_window_executables() -> HashSet<String> {
    #[cfg(target_os = "windows")]
    {
        windows::list_visible_window_executables()
    }
    #[cfg(not(target_os = "windows"))]
    {
        stub::list_visible_window_executables()
    }
}

/// Terminates all running processes whose lowercased executable stem matches any item in `stems`.
pub fn terminate_processes_by_stems(stems: &[String]) -> usize {
    #[cfg(target_os = "windows")]
    {
        windows::terminate_processes_by_stems(stems)
    }
    #[cfg(not(target_os = "windows"))]
    {
        stub::terminate_processes_by_stems(stems)
    }
}

/// Configures launch-on-login for the current user.
pub fn set_autostart(enabled: bool) -> Result<(), String> {
    #[cfg(target_os = "windows")]
    {
        windows::set_autostart(enabled)
    }
    #[cfg(not(target_os = "windows"))]
    {
        stub::set_autostart(enabled)
    }
}
