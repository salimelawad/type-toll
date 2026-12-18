use std::collections::HashSet;
use std::sync::Arc;

pub fn start_session_and_power_hooks(_on_relock: Arc<dyn Fn(&'static str) + Send + Sync>) {
    tracing::info!("Platform hooks stub active (non-Windows OS)");
}

pub fn list_visible_window_executables() -> HashSet<String> {
    HashSet::new()
}

pub fn terminate_processes_by_stems(_stems: &[String]) -> usize {
    0
}

pub fn set_autostart(_enabled: bool) -> Result<(), String> {
    Ok(())
}
