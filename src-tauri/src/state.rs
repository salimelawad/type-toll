use std::collections::HashMap;
use std::sync::{Arc, RwLock};
use std::time::{Duration, Instant};

use chrono::{DateTime, Duration as ChronoDuration, Local, Utc};
use rand::seq::SliceRandom;
use rand::Rng;
use serde::{Deserialize, Serialize};
use tokio::sync::broadcast;
use uuid::Uuid;

use crate::config::{
    save_config, AppConfig, BlockedSite, McqAttempt, McqQuestion, Passage, PendingChallenge,
    PendingChallengeKind, VoiceConfig, WatchedBrowser,
};
use crate::mcq::{parse_mcq_line, McqOption};
use crate::stats::{
    build_mcq_stats_report, build_mcq_stats_summary, resolve_group_name, McqStatsReport,
    McqStatsSummary,
};
use crate::typing::{evaluate_attempt, normalize_for_typing, TypingEvaluation};
use crate::voice::ipa_aligner::AlignmentProgress;
use crate::voice::VoiceManager;

pub const HEARTBEAT_TIMEOUT_SECS: u64 = 5;
pub const MAX_MINUTES_PER_UNLOCK: u32 = 5;

#[derive(Debug, Clone)]
pub enum LockMode {
    Locked,
    UnlockedUntil(DateTime<Utc>),
}

#[derive(Debug, Clone)]
pub struct BrowserHeartbeat {
    pub last_seen: Instant,
    pub last_seen_at: DateTime<Utc>,
    pub extension_version: String,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ConnectedBrowserInfo {
    pub browser_id: String,
    pub connected: bool,
    pub last_seen_at: Option<DateTime<Utc>>,
    pub extension_version: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ExtensionRule {
    pub host: String,
    pub path_prefix: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SyncPayload {
    #[serde(rename = "type")]
    pub kind: &'static str,
    pub locked: bool,
    pub unlocked_until_ms: Option<i64>,
    pub unlimited: bool,
    pub server_port: u16,
    pub rules: Vec<ExtensionRule>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AppSnapshot {
    pub locked: bool,
    pub unlocked_until_ms: Option<i64>,
    pub unlimited: bool,
    pub remaining_seconds: Option<i64>,
    pub last_lock_reason: Option<String>,
    pub onboarding_complete: bool,
    pub autostart: bool,
    pub server_port: u16,
    pub server_listening: bool,
    pub server_error: Option<String>,
    pub blocked_sites: Vec<BlockedSite>,
    pub passages: Vec<Passage>,
    pub mcq_questions: Vec<McqQuestion>,
    pub mcq_stats_summary: McqStatsSummary,
    pub watched_browsers: Vec<WatchedBrowser>,
    pub connected_browsers: Vec<ConnectedBrowserInfo>,
    pub watchdog_active: bool,
    pub voice_config: VoiceConfig,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct BulkAddSitesResult {
    pub added: Vec<BlockedSite>,
    pub skipped_duplicates: Vec<String>,
    pub errors: Vec<String>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct BulkAddPassagesResult {
    pub added_count: usize,
    pub skipped_duplicates: usize,
    pub skipped_too_short: usize,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct BulkAddMcqResult {
    pub added_count: usize,
    pub skipped_duplicates: usize,
    pub errors: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum IssuedChallenge {
    #[serde(rename_all = "camelCase")]
    Passage {
        challenge_id: String,
        passage_title: String,
        passage_text: String,
        target_len: usize,
        max_allowed_errors: usize,
    },
    #[serde(rename_all = "camelCase")]
    Mcq {
        challenge_id: String,
        question: String,
        options: Vec<String>,
        correct_count: usize,
        #[serde(skip_serializing_if = "Option::is_none")]
        group_label: Option<String>,
        #[serde(default)]
        answered_wrong: bool,
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        selected_indices: Vec<usize>,
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        correct_indices: Vec<usize>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        explanation: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        target_len: Option<usize>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        max_allowed_errors: Option<usize>,
    },
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct McqAnswerResult {
    pub correct: bool,
    pub unlocked: bool,
    pub added_minutes: u32,
    pub remaining_seconds: Option<i64>,
    pub correct_indices: Vec<usize>,
    pub explanation: String,
    pub target_len: usize,
    pub max_allowed_errors: usize,
}

struct InnerState {
    config: AppConfig,
    lock_mode: LockMode,
    last_lock_reason: Option<String>,
    active_server_port: u16,
    server_listening: bool,
    server_error: Option<String>,
    heartbeats: HashMap<String, BrowserHeartbeat>,
    last_completed_source_id: Option<String>,
    ui_change_callback: Option<Box<dyn Fn() + Send + Sync>>,
}

pub struct AppState {
    inner: RwLock<InnerState>,
    sync_tx: broadcast::Sender<SyncPayload>,
    voice: Arc<VoiceManager>,
}

impl AppState {
    pub fn new(config: AppConfig) -> Self {
        let initial_port = config.server_port;
        let (sync_tx, _) = broadcast::channel(64);
        Self {
            inner: RwLock::new(InnerState {
                config,
                // Always defaults to locked on boot
                lock_mode: LockMode::Locked,
                last_lock_reason: Some("boot".into()),
                active_server_port: initial_port,
                server_listening: false,
                server_error: None,
                heartbeats: HashMap::new(),
                last_completed_source_id: None,
                ui_change_callback: None,
            }),
            sync_tx,
            voice: VoiceManager::new(),
        }
    }

    pub fn voice_manager(&self) -> Arc<VoiceManager> {
        Arc::clone(&self.voice)
    }

    pub fn voice_config(&self) -> VoiceConfig {
        self.inner.read().unwrap().config.voice.clone()
    }

    pub fn set_voice_config(
        &self,
        device_id: Option<String>,
        accuracy_percent: Option<u32>,
        preferred_mode: Option<String>,
    ) -> Result<VoiceConfig, String> {
        let updated = {
            let mut guard = self.inner.write().unwrap();
            if let Some(dev) = device_id {
                let clean = dev.trim().to_string();
                guard.config.voice.device_id = if clean.is_empty() { "auto".into() } else { clean };
            }
            if let Some(acc) = accuracy_percent {
                guard.config.voice.accuracy_percent = acc.clamp(70, 98);
            }
            if let Some(mode) = preferred_mode {
                let m = mode.trim().to_ascii_lowercase();
                if m == "type" || m == "read" {
                    guard.config.voice.preferred_mode = m;
                }
            }
            save_config(&guard.config)?;
            guard.config.voice.clone()
        };
        self.notify_ui();
        Ok(updated)
    }

    fn pending_source_id(pending: &PendingChallenge) -> &str {
        match &pending.kind {
            PendingChallengeKind::Passage { passage_id, .. } => passage_id,
            PendingChallengeKind::Mcq { question_id, .. } => question_id,
        }
    }

    fn is_pending_challenge_valid(cfg: &AppConfig, pending: &PendingChallenge) -> bool {
        match &pending.kind {
            PendingChallengeKind::Passage { passage_id, .. } => {
                cfg.passages.iter().any(|p| p.id == *passage_id)
            }
            PendingChallengeKind::Mcq { question_id, .. } => {
                cfg.mcq_questions.iter().any(|q| q.id == *question_id)
            }
        }
    }

    fn prune_orphaned_pending_challenge(cfg: &mut AppConfig) {
        if let Some(pending) = cfg.pending_challenge.as_ref() {
            if !Self::is_pending_challenge_valid(cfg, pending) {
                cfg.pending_challenge = None;
            }
        }
    }

    fn pending_to_issued(pending: &PendingChallenge) -> IssuedChallenge {
        match &pending.kind {
            PendingChallengeKind::Passage {
                passage_title,
                passage_text,
                ..
            } => {
                let target_len = passage_text.chars().count();
                let max_allowed_errors = (target_len * 5) / 100;
                IssuedChallenge::Passage {
                    challenge_id: pending.challenge_id.clone(),
                    passage_title: passage_title.clone(),
                    passage_text: passage_text.clone(),
                    target_len,
                    max_allowed_errors,
                }
            }
            PendingChallengeKind::Mcq {
                question,
                group_label,
                options,
                explanation,
                answered_wrong,
                selected_indices,
                ..
            } => {
                let correct_count = options.iter().filter(|o| o.correct).count();
                let option_texts: Vec<String> = options.iter().map(|o| o.text.clone()).collect();
                if *answered_wrong {
                    let correct_indices: Vec<usize> = options
                        .iter()
                        .enumerate()
                        .filter_map(|(i, o)| if o.correct { Some(i) } else { None })
                        .collect();
                    let exp_len = explanation.chars().count();
                    let max_err = (exp_len * 5) / 100;
                    IssuedChallenge::Mcq {
                        challenge_id: pending.challenge_id.clone(),
                        question: question.clone(),
                        options: option_texts,
                        correct_count,
                        group_label: group_label.clone(),
                        answered_wrong: true,
                        selected_indices: selected_indices.clone(),
                        correct_indices,
                        explanation: Some(explanation.clone()),
                        target_len: Some(exp_len),
                        max_allowed_errors: Some(max_err),
                    }
                } else {
                    IssuedChallenge::Mcq {
                        challenge_id: pending.challenge_id.clone(),
                        question: question.clone(),
                        options: option_texts,
                        correct_count,
                        group_label: group_label.clone(),
                        answered_wrong: false,
                        selected_indices: Vec::new(),
                        correct_indices: Vec::new(),
                        explanation: None,
                        target_len: None,
                        max_allowed_errors: None,
                    }
                }
            }
        }
    }

    pub fn get_active_challenge_text(&self, challenge_id: &str) -> Result<String, String> {
        let guard = self.inner.read().unwrap();
        let challenge = guard
            .config
            .pending_challenge
            .as_ref()
            .filter(|c| c.challenge_id == challenge_id)
            .ok_or_else(|| {
                "This challenge was already completed or is no longer active. Reload to load the current challenge.".to_string()
            })?;
        match &challenge.kind {
            PendingChallengeKind::Passage { passage_text, .. } => Ok(passage_text.clone()),
            PendingChallengeKind::Mcq {
                explanation,
                answered_wrong,
                ..
            } => {
                if !*answered_wrong {
                    return Err("Answer the multiple choice question first.".into());
                }
                Ok(explanation.clone())
            }
        }
    }

    /// Server-authoritative unlock called exclusively by the local Rust voice aligner
    /// once a user finishes reading the active passage above the configured accuracy threshold.
    pub fn complete_voice_challenge(
        &self,
        challenge_id: &str,
        duration_minutes: u32,
    ) -> Result<(u32, Option<i64>), String> {
        let (added, rem) = {
            let mut guard = self.inner.write().unwrap();
            let completed_source_id = match guard
                .config
                .pending_challenge
                .as_ref()
                .filter(|c| c.challenge_id == challenge_id)
            {
                Some(ch) => match &ch.kind {
                    PendingChallengeKind::Passage { passage_id, .. } => Some(passage_id.clone()),
                    PendingChallengeKind::Mcq {
                        question_id,
                        answered_wrong,
                        ..
                    } if *answered_wrong => Some(question_id.clone()),
                    _ => None,
                },
                None => None,
            };
            let Some(source_id) = completed_source_id else {
                return Err(
                    "Challenge already completed or invalid. Reload for the current challenge."
                        .into(),
                );
            };
            guard.last_completed_source_id = Some(source_id);
            guard.config.pending_challenge = None;
            if let Err(e) = save_config(&guard.config) {
                tracing::warn!("Failed to clear persisted pending challenge: {}", e);
            }
            let mins = Self::apply_unlock_minutes(&mut guard, Some(duration_minutes));
            let rem = match guard.lock_mode {
                LockMode::UnlockedUntil(until) => Some((until - Utc::now()).num_seconds().max(0)),
                LockMode::Locked => None,
            };
            (mins, rem)
        };
        tracing::info!(
            "Read-Aloud challenge passed! Added +{} minute(s) to unlock timer",
            added
        );
        self.notify_all();
        Ok((added, rem))
    }

    pub fn start_voice_reading(
        self: &Arc<Self>,
        challenge_id: &str,
        duration_minutes: Option<u32>,
    ) -> Result<(String, AlignmentProgress), String> {
        let passage_text = self.get_active_challenge_text(challenge_id)?;
        let voice_cfg = self.voice_config();
        let clamped_mins = duration_minutes
            .unwrap_or(MAX_MINUTES_PER_UNLOCK)
            .clamp(1, MAX_MINUTES_PER_UNLOCK);

        let state_cb = Arc::clone(self);
        let on_unlock = Arc::new(move |cid: &str, mins: u32| {
            state_cb.complete_voice_challenge(cid, mins)
        });

        self.voice.start_reading_session(
            challenge_id.to_string(),
            passage_text,
            clamped_mins,
            voice_cfg.accuracy_percent,
            voice_cfg.device_id,
            on_unlock,
        )
    }

    pub fn stop_voice_reading(&self, challenge_id: Option<&str>) {
        self.voice.stop_session(challenge_id);
    }

    pub fn set_ui_change_callback<F>(&self, cb: F)
    where
        F: Fn() + Send + Sync + 'static,
    {
        if let Ok(mut guard) = self.inner.write() {
            guard.ui_change_callback = Some(Box::new(cb));
        }
    }

    pub fn subscribe_sync(&self) -> broadcast::Receiver<SyncPayload> {
        self.sync_tx.subscribe()
    }

    fn notify_ui(&self) {
        if let Ok(guard) = self.inner.read() {
            if let Some(cb) = guard.ui_change_callback.as_ref() {
                cb();
            }
        }
    }

    fn notify_all(&self) {
        let payload = self.sync_payload();
        let _ = self.sync_tx.send(payload);
        self.notify_ui();
    }

    pub fn server_port(&self) -> u16 {
        self.inner.read().map(|g| g.active_server_port).unwrap_or(47823)
    }

    pub fn configured_server_port(&self) -> u16 {
        self.inner.read().map(|g| g.config.server_port).unwrap_or(47823)
    }

    pub fn set_server_listening(&self, listening: bool, active_port: Option<u16>, error: Option<String>) {
        let changed = {
            let mut guard = self.inner.write().unwrap();
            let port_changed = match active_port {
                Some(p) if p != guard.active_server_port => {
                    guard.active_server_port = p;
                    true
                }
                _ => false,
            };
            let diff =
                port_changed || guard.server_listening != listening || guard.server_error != error;
            guard.server_listening = listening;
            guard.server_error = error;
            diff
        };
        if changed {
            if let Ok(guard) = self.inner.read() {
                if let Some(cb) = guard.ui_change_callback.as_ref() {
                    cb();
                }
            }
        }
    }

    pub fn is_locked(&self) -> bool {
        let guard = self.inner.read().unwrap();
        match guard.lock_mode {
            LockMode::Locked => true,
            LockMode::UnlockedUntil(until) => Utc::now() >= until,
        }
    }

    pub fn remaining_seconds(&self) -> Option<i64> {
        let guard = self.inner.read().unwrap();
        match guard.lock_mode {
            LockMode::Locked => None,
            LockMode::UnlockedUntil(until) => {
                let now = Utc::now();
                if now >= until {
                    None
                } else {
                    Some((until - now).num_seconds().max(0))
                }
            }
        }
    }

    pub fn check_timer_expiry(&self) -> bool {
        let expired = {
            let mut guard = self.inner.write().unwrap();
            match guard.lock_mode {
                LockMode::UnlockedUntil(until) if Utc::now() >= until => {
                    guard.lock_mode = LockMode::Locked;
                    guard.last_lock_reason = Some("timer_expired".into());
                    true
                }
                _ => false,
            }
        };
        if expired {
            self.notify_all();
        }
        expired
    }

    pub fn lock(&self, reason: &str) {
        self.voice.stop_session(None);
        let changed = {
            let mut guard = self.inner.write().unwrap();
            let was_unlocked = !matches!(guard.lock_mode, LockMode::Locked);
            guard.lock_mode = LockMode::Locked;
            guard.last_lock_reason = Some(reason.to_string());
            was_unlocked
        };
        if changed {
            tracing::info!("Type Toll locked (reason: {})", reason);
            self.notify_all();
        }
    }

    pub fn record_heartbeat(&self, browser_id: &str, version: &str) {
        let normalized = normalize_browser_id(browser_id);
        let notify = {
            let mut guard = self.inner.write().unwrap();
            let was_connected = guard
                .heartbeats
                .get(&normalized)
                .map(|hb| hb.last_seen.elapsed() <= Duration::from_secs(HEARTBEAT_TIMEOUT_SECS))
                .unwrap_or(false);
            guard.heartbeats.insert(
                normalized,
                BrowserHeartbeat {
                    last_seen: Instant::now(),
                    last_seen_at: Utc::now(),
                    extension_version: version.to_string(),
                },
            );
            !was_connected
        };
        if notify {
            if let Ok(guard) = self.inner.read() {
                if let Some(cb) = guard.ui_change_callback.as_ref() {
                    cb();
                }
            }
        }
    }

    pub fn has_fresh_heartbeat(&self, browser_id: &str) -> bool {
        let normalized = normalize_browser_id(browser_id);
        let guard = self.inner.read().unwrap();
        guard
            .heartbeats
            .get(&normalized)
            .map(|hb| hb.last_seen.elapsed() <= Duration::from_secs(HEARTBEAT_TIMEOUT_SECS))
            .unwrap_or(false)
    }

    pub fn issue_challenge(&self) -> Result<IssuedChallenge, String> {
        let mut guard = self.inner.write().unwrap();
        let passage_count = guard.config.passages.len();
        let total = passage_count + guard.config.mcq_questions.len();
        if total == 0 {
            if guard.config.pending_challenge.take().is_some() {
                let _ = save_config(&guard.config);
            }
            return Err(
                "No passages or MC questions configured yet. Add one in Type Toll first.".into(),
            );
        }

        // Reuse the single persisted active challenge across all tabs, browsers,
        // the desktop app, and restarts until the user actually completes it.
        if let Some(pending) = guard.config.pending_challenge.as_ref() {
            if Self::is_pending_challenge_valid(&guard.config, pending) {
                return Ok(Self::pending_to_issued(pending));
            }
            guard.config.pending_challenge = None;
        }

        let mut rng = rand::thread_rng();
        let last_id = guard.last_completed_source_id.as_deref();
        let mut candidates: Vec<usize> = (0..total).collect();
        if total > 1 {
            if let Some(avoid_id) = last_id {
                let filtered: Vec<usize> = candidates
                    .iter()
                    .copied()
                    .filter(|&idx| {
                        let source_id = if idx < passage_count {
                            guard.config.passages[idx].id.as_str()
                        } else {
                            guard.config.mcq_questions[idx - passage_count].id.as_str()
                        };
                        source_id != avoid_id
                    })
                    .collect();
                if !filtered.is_empty() {
                    candidates = filtered;
                }
            }
        }

        let pick = candidates[rng.gen_range(0..candidates.len())];
        let challenge_id = Uuid::new_v4().to_string();

        let pending = if pick < passage_count {
            let passage = guard.config.passages[pick].clone();
            PendingChallenge {
                challenge_id,
                kind: PendingChallengeKind::Passage {
                    passage_id: passage.id,
                    passage_title: passage.title,
                    passage_text: passage.text,
                },
            }
        } else {
            let mcq_idx = pick - passage_count;
            let mcq = guard.config.mcq_questions[mcq_idx].clone();
            let mut shuffled = mcq.options.clone();
            shuffled.shuffle(&mut rng);
            PendingChallenge {
                challenge_id,
                kind: PendingChallengeKind::Mcq {
                    question_id: mcq.id,
                    question: mcq.question,
                    group_label: mcq.batch_label,
                    options: shuffled,
                    explanation: mcq.explanation,
                    answered_wrong: false,
                    selected_indices: Vec::new(),
                },
            }
        };

        let issued = Self::pending_to_issued(&pending);
        guard.config.pending_challenge = Some(pending);
        if let Err(e) = save_config(&guard.config) {
            tracing::warn!("Failed to persist active challenge: {}", e);
        }
        Ok(issued)
    }

    fn apply_unlock_minutes(guard: &mut InnerState, duration_minutes: Option<u32>) -> u32 {
        let mins = duration_minutes
            .unwrap_or(MAX_MINUTES_PER_UNLOCK)
            .clamp(1, MAX_MINUTES_PER_UNLOCK);
        let now = Utc::now();
        let base = match guard.lock_mode {
            LockMode::UnlockedUntil(until) if until > now => until,
            _ => now,
        };
        guard.lock_mode = LockMode::UnlockedUntil(base + ChronoDuration::minutes(mins as i64));
        guard.last_lock_reason = None;
        mins
    }

    /// Evaluates a single multiple-choice submission (single or multi-select).
    /// - Exact set match with all correct answers -> immediately adds up to 5 minutes.
    /// - Wrong -> locks out further MC guesses on this challenge and reveals explanation to type.
    pub fn submit_mcq_answer(
        &self,
        challenge_id: &str,
        selected_indices: Vec<usize>,
        duration_minutes: Option<u32>,
    ) -> Result<McqAnswerResult, String> {
        let mut notify = false;
        let result = {
            let mut guard = self.inner.write().unwrap();
            let Some(challenge) = guard
                .config
                .pending_challenge
                .as_mut()
                .filter(|c| c.challenge_id == challenge_id)
            else {
                return Err(
                    "This challenge was already completed or is no longer active. Reload to load the current question.".into(),
                );
            };

            let PendingChallengeKind::Mcq {
                question_id,
                group_label,
                options,
                explanation,
                answered_wrong,
                selected_indices: saved_selected_indices,
                ..
            } = &mut challenge.kind
            else {
                return Err("This challenge is a typing passage, not a multiple-choice question.".into());
            };

            if *answered_wrong {
                return Err("Already answered incorrectly. Type or read the explanation below to unlock.".into());
            }

            if selected_indices.is_empty() {
                return Err("Select at least one answer.".into());
            }

            let mut selected_sorted: Vec<usize> = selected_indices;
            selected_sorted.sort_unstable();
            selected_sorted.dedup();
            if selected_sorted.iter().any(|&idx| idx >= options.len()) {
                return Err("Selected answer index out of range.".into());
            }

            let correct_indices: Vec<usize> = options
                .iter()
                .enumerate()
                .filter_map(|(i, o)| if o.correct { Some(i) } else { None })
                .collect();
            let is_correct = selected_sorted == correct_indices;
            let explanation_text = explanation.clone();
            let recorded_question_id = question_id.clone();
            let recorded_group_label = group_label.clone();
            let target_len = explanation_text.chars().count();
            let max_allowed_errors = (target_len * 5) / 100;

            if !is_correct {
                *answered_wrong = true;
                *saved_selected_indices = selected_sorted;
            }

            // Record every MCQ attempt for accuracy tracking & weakest-question analysis
            guard.config.mcq_attempts.push(McqAttempt {
                id: Uuid::new_v4().to_string(),
                question_id: recorded_question_id.clone(),
                group_label: recorded_group_label,
                correct: is_correct,
                answered_at: Utc::now(),
                local_date: Local::now().format("%Y-%m-%d").to_string(),
            });

            if is_correct {
                guard.last_completed_source_id = Some(recorded_question_id);
                guard.config.pending_challenge = None;
            }

            if let Err(e) = save_config(&guard.config) {
                tracing::warn!("Failed to persist MCQ attempt and challenge state: {}", e);
            }

            if is_correct {
                let added = Self::apply_unlock_minutes(&mut guard, duration_minutes);
                let rem = match guard.lock_mode {
                    LockMode::UnlockedUntil(until) => {
                        Some((until - Utc::now()).num_seconds().max(0))
                    }
                    LockMode::Locked => None,
                };
                notify = true;
                tracing::info!("MC question answered correctly! Added +{} minute(s)", added);
                McqAnswerResult {
                    correct: true,
                    unlocked: true,
                    added_minutes: added,
                    remaining_seconds: rem,
                    correct_indices,
                    explanation: explanation_text,
                    target_len,
                    max_allowed_errors,
                }
            } else {
                let rem = match guard.lock_mode {
                    LockMode::UnlockedUntil(until) if until > Utc::now() => {
                        Some((until - Utc::now()).num_seconds().max(0))
                    }
                    _ => None,
                };
                McqAnswerResult {
                    correct: false,
                    unlocked: false,
                    added_minutes: 0,
                    remaining_seconds: rem,
                    correct_indices,
                    explanation: explanation_text,
                    target_len,
                    max_allowed_errors,
                }
            }
        };

        if notify {
            self.notify_all();
        } else {
            self.notify_ui();
        }
        Ok(result)
    }

    /// Validates a typed passage (or MC explanation fallback after a wrong guess) and adds
    /// up to 5 minutes to the global unlock timer (stacking onto any remaining unlock time).
    pub fn submit_challenge(
        &self,
        challenge_id: &str,
        typed_text: &str,
        duration_minutes: Option<u32>,
    ) -> Result<TypingEvaluation, String> {
        let target_text = {
            let guard = self.inner.read().unwrap();
            let challenge = guard
                .config
                .pending_challenge
                .as_ref()
                .filter(|c| c.challenge_id == challenge_id)
                .ok_or_else(|| {
                    "This challenge was already completed or is no longer active. Reload to load the current challenge.".to_string()
                })?;
            match &challenge.kind {
                PendingChallengeKind::Passage { passage_text, .. } => passage_text.clone(),
                PendingChallengeKind::Mcq {
                    explanation,
                    answered_wrong,
                    ..
                } => {
                    if !*answered_wrong {
                        return Err("Answer the multiple choice question first.".into());
                    }
                    explanation.clone()
                }
            }
        };

        let eval = evaluate_attempt(&target_text, typed_text);
        if eval.passed {
            self.voice.stop_session(Some(challenge_id));
            let mut guard = self.inner.write().unwrap();
            let Some(active) = guard
                .config
                .pending_challenge
                .as_ref()
                .filter(|c| c.challenge_id == challenge_id)
            else {
                return Err(
                    "This challenge was already completed in another tab or window. Reload for the next challenge.".into(),
                );
            };
            guard.last_completed_source_id = Some(Self::pending_source_id(active).to_string());
            guard.config.pending_challenge = None;
            if let Err(e) = save_config(&guard.config) {
                tracing::warn!("Failed to clear persisted pending challenge: {}", e);
            }
            let mins = Self::apply_unlock_minutes(&mut guard, duration_minutes);
            drop(guard);
            tracing::info!("Typing challenge passed! Added +{} minute(s) to unlock timer", mins);
            self.notify_all();
        }
        Ok(eval)
    }

    fn can_relax(guard: &InnerState) -> bool {
        if !guard.config.onboarding_complete {
            return true;
        }
        match guard.lock_mode {
            LockMode::Locked => false,
            LockMode::UnlockedUntil(until) => Utc::now() < until,
        }
    }

    pub fn add_blocked_site(&self, raw: &str) -> Result<BlockedSite, String> {
        let site = {
            let mut guard = self.inner.write().unwrap();
            let site = guard.config.add_blocked_site(raw)?;
            save_config(&guard.config)?;
            site
        };
        self.notify_all();
        Ok(site)
    }

    fn default_batch_label(custom: Option<&str>) -> String {
        if let Some(label) = custom.map(str::trim).filter(|s| !s.is_empty()) {
            label.to_string()
        } else {
            format!("Bulk import ({})", Local::now().format("%b %d, %I:%M %p"))
        }
    }

    pub fn add_blocked_sites_bulk(
        &self,
        raw_input: &str,
        batch_label: Option<&str>,
    ) -> Result<BulkAddSitesResult, String> {
        let tokens: Vec<&str> = raw_input
            .split(|c: char| c == '\n' || c == '\r' || c == ',' || c == ';' || c.is_whitespace())
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .collect();

        if tokens.is_empty() {
            return Err("Enter at least one site to block.".into());
        }

        let is_batch = tokens.len() > 1 || batch_label.map(|s| !s.trim().is_empty()).unwrap_or(false);
        let batch_id = if is_batch {
            Some(Uuid::new_v4().to_string())
        } else {
            None
        };
        let resolved_label = if is_batch {
            Some(Self::default_batch_label(batch_label))
        } else {
            None
        };

        let mut added = Vec::new();
        let mut skipped_duplicates = Vec::new();
        let mut errors = Vec::new();

        {
            let mut guard = self.inner.write().unwrap();
            for token in tokens {
                match guard.config.add_blocked_site(token) {
                    Ok(mut site) => {
                        if let Some(last) = guard.config.blocked_sites.last_mut() {
                            last.batch_id = batch_id.clone();
                            last.batch_label = resolved_label.clone();
                        }
                        site.batch_id = batch_id.clone();
                        site.batch_label = resolved_label.clone();
                        added.push(site);
                    }
                    Err(err) if err.contains("already on your blocklist") => {
                        skipped_duplicates.push(token.to_string());
                    }
                    Err(err) => errors.push(err),
                }
            }
            if !added.is_empty() {
                save_config(&guard.config)?;
            }
        }

        if !added.is_empty() {
            self.notify_all();
        }

        Ok(BulkAddSitesResult {
            added,
            skipped_duplicates,
            errors,
        })
    }

    pub fn remove_blocked_site_batch(&self, batch_id: &str) -> Result<usize, String> {
        let removed = {
            let mut guard = self.inner.write().unwrap();
            if !Self::can_relax(&guard) {
                return Err("Unlock Type Toll first to remove blocked sites.".into());
            }
            let before = guard.config.blocked_sites.len();
            guard
                .config
                .blocked_sites
                .retain(|s| s.batch_id.as_deref() != Some(batch_id));
            let count = before - guard.config.blocked_sites.len();
            if count == 0 {
                return Err("Batch not found".into());
            }
            save_config(&guard.config)?;
            count
        };
        self.notify_all();
        Ok(removed)
    }

    pub fn remove_all_blocked_sites(&self) -> Result<usize, String> {
        let removed = {
            let mut guard = self.inner.write().unwrap();
            if !Self::can_relax(&guard) {
                return Err("Unlock Type Toll first to clear blocked sites.".into());
            }
            let count = guard.config.blocked_sites.len();
            if count == 0 {
                return Ok(0);
            }
            guard.config.blocked_sites.clear();
            save_config(&guard.config)?;
            count
        };
        self.notify_all();
        Ok(removed)
    }

    pub fn remove_blocked_site(&self, id: &str) -> Result<(), String> {
        {
            let mut guard = self.inner.write().unwrap();
            if !Self::can_relax(&guard) {
                return Err("Unlock Type Toll first to remove blocked sites.".into());
            }
            let before = guard.config.blocked_sites.len();
            guard.config.blocked_sites.retain(|s| s.id != id);
            if guard.config.blocked_sites.len() == before {
                return Err("Blocked site not found".into());
            }
            save_config(&guard.config)?;
        }
        self.notify_all();
        Ok(())
    }

    pub fn add_passage(&self, title: &str, text: &str) -> Result<Passage, String> {
        let passage = {
            let mut guard = self.inner.write().unwrap();
            let passage = guard.config.add_passage(title, text)?;
            save_config(&guard.config)?;
            passage
        };
        self.notify_all();
        Ok(passage)
    }

    pub fn add_passages_bulk(
        &self,
        raw_input: &str,
        batch_label: Option<&str>,
    ) -> Result<BulkAddPassagesResult, String> {
        let lines: Vec<String> = raw_input
            .lines()
            .map(normalize_for_typing)
            .filter(|l| !l.is_empty())
            .collect();

        if lines.is_empty() {
            return Err("Paste at least one line to import.".into());
        }

        let batch_id = Uuid::new_v4().to_string();
        let resolved_label = Self::default_batch_label(batch_label);
        let mut added_count = 0usize;
        let mut skipped_duplicates = 0usize;
        let mut skipped_too_short = 0usize;

        {
            let mut guard = self.inner.write().unwrap();
            let mut existing: std::collections::HashSet<String> = guard
                .config
                .passages
                .iter()
                .map(|p| normalize_for_typing(&p.text))
                .collect();

            for line in lines {
                if line.chars().count() < 20 {
                    skipped_too_short += 1;
                    continue;
                }
                if !existing.insert(line.clone()) {
                    skipped_duplicates += 1;
                    continue;
                }
                guard.config.add_passage("", &line)?;
                if let Some(last) = guard.config.passages.last_mut() {
                    last.batch_id = Some(batch_id.clone());
                    last.batch_label = Some(resolved_label.clone());
                }
                added_count += 1;
            }

            if added_count > 0 {
                save_config(&guard.config)?;
            }
        }

        if added_count > 0 {
            self.notify_all();
        }

        Ok(BulkAddPassagesResult {
            added_count,
            skipped_duplicates,
            skipped_too_short,
        })
    }

    pub fn remove_passage_batch(&self, batch_id: &str) -> Result<usize, String> {
        let removed = {
            let mut guard = self.inner.write().unwrap();
            if !Self::can_relax(&guard) {
                return Err("Unlock Type Toll first to delete passages.".into());
            }
            let matching = guard
                .config
                .passages
                .iter()
                .filter(|p| p.batch_id.as_deref() == Some(batch_id))
                .count();
            if matching == 0 {
                return Err("Batch not found".into());
            }
            guard
                .config
                .passages
                .retain(|p| p.batch_id.as_deref() != Some(batch_id));
            Self::prune_orphaned_pending_challenge(&mut guard.config);
            save_config(&guard.config)?;
            matching
        };
        self.notify_all();
        Ok(removed)
    }

    pub fn remove_all_passages(&self) -> Result<usize, String> {
        let removed = {
            let mut guard = self.inner.write().unwrap();
            if !Self::can_relax(&guard) {
                return Err("Unlock Type Toll first to delete passages.".into());
            }
            let count = guard.config.passages.len();
            if count == 0 {
                return Ok(0);
            }
            guard.config.passages.clear();
            Self::prune_orphaned_pending_challenge(&mut guard.config);
            save_config(&guard.config)?;
            count
        };
        self.notify_all();
        Ok(removed)
    }

    pub fn update_passage(&self, id: &str, title: &str, text: &str) -> Result<Passage, String> {
        let passage = {
            let mut guard = self.inner.write().unwrap();
            if !Self::can_relax(&guard) {
                return Err("Unlock Type Toll first to edit existing passages.".into());
            }
            let passage = guard.config.update_passage(id, title, text)?;
            if let Some(PendingChallenge {
                kind:
                    PendingChallengeKind::Passage {
                        passage_id,
                        passage_title,
                        passage_text,
                    },
                ..
            }) = guard.config.pending_challenge.as_mut()
            {
                if passage_id == id {
                    *passage_title = passage.title.clone();
                    *passage_text = passage.text.clone();
                }
            }
            save_config(&guard.config)?;
            passage
        };
        self.notify_all();
        Ok(passage)
    }

    pub fn remove_passage(&self, id: &str) -> Result<(), String> {
        {
            let mut guard = self.inner.write().unwrap();
            if !Self::can_relax(&guard) {
                return Err("Unlock Type Toll first to delete passages.".into());
            }
            let before = guard.config.passages.len();
            guard.config.passages.retain(|p| p.id != id);
            if guard.config.passages.len() == before {
                return Err("Passage not found".into());
            }
            Self::prune_orphaned_pending_challenge(&mut guard.config);
            save_config(&guard.config)?;
        }
        self.notify_all();
        Ok(())
    }

    pub fn add_mcq_question(
        &self,
        question: &str,
        options: Vec<McqOption>,
        explanation: &str,
        batch_label: Option<&str>,
    ) -> Result<McqQuestion, String> {
        let item = {
            let mut guard = self.inner.write().unwrap();
            let item = guard
                .config
                .add_mcq_question(question, options, explanation, batch_label)?;
            save_config(&guard.config)?;
            item
        };
        self.notify_all();
        Ok(item)
    }

    pub fn add_mcq_questions_bulk(
        &self,
        raw_input: &str,
        batch_label: Option<&str>,
    ) -> Result<BulkAddMcqResult, String> {
        let lines: Vec<&str> = raw_input
            .lines()
            .map(str::trim)
            .filter(|l| !l.is_empty())
            .collect();

        if lines.is_empty() {
            return Err("Paste at least one MC question line to import.".into());
        }

        let batch_id = Uuid::new_v4().to_string();
        let resolved_label = Self::default_batch_label(batch_label);
        let mut added_count = 0usize;
        let mut skipped_duplicates = 0usize;
        let mut errors = Vec::new();

        {
            let mut guard = self.inner.write().unwrap();
            let mut existing: std::collections::HashSet<String> = guard
                .config
                .mcq_questions
                .iter()
                .map(|q| normalize_for_typing(&q.question).to_ascii_lowercase())
                .collect();

            for (idx, line) in lines.iter().enumerate() {
                match parse_mcq_line(line) {
                    Ok(parsed) => {
                        let key = parsed.question.to_ascii_lowercase();
                        if !existing.insert(key) {
                            skipped_duplicates += 1;
                            continue;
                        }
                        guard.config.add_mcq_question(
                            &parsed.question,
                            parsed.options,
                            &parsed.explanation,
                            Some(&resolved_label),
                        )?;
                        if let Some(last) = guard.config.mcq_questions.last_mut() {
                            last.batch_id = Some(batch_id.clone());
                            last.batch_label = Some(resolved_label.clone());
                        }
                        added_count += 1;
                    }
                    Err(err) => {
                        errors.push(format!("Line {}: {}", idx + 1, err));
                    }
                }
            }

            if added_count > 0 {
                save_config(&guard.config)?;
            }
        }

        if added_count > 0 {
            self.notify_all();
        }

        Ok(BulkAddMcqResult {
            added_count,
            skipped_duplicates,
            errors,
        })
    }

    pub fn remove_mcq_batch(&self, batch_id: &str) -> Result<usize, String> {
        let removed = {
            let mut guard = self.inner.write().unwrap();
            if !Self::can_relax(&guard) {
                return Err("Unlock Type Toll first to delete MC questions.".into());
            }
            let matching = guard
                .config
                .mcq_questions
                .iter()
                .filter(|q| q.batch_id.as_deref() == Some(batch_id))
                .count();
            if matching == 0 {
                return Err("Batch not found".into());
            }
            guard
                .config
                .mcq_questions
                .retain(|q| q.batch_id.as_deref() != Some(batch_id));
            Self::prune_orphaned_pending_challenge(&mut guard.config);
            save_config(&guard.config)?;
            matching
        };
        self.notify_all();
        Ok(removed)
    }

    pub fn remove_all_mcq_questions(&self) -> Result<usize, String> {
        let removed = {
            let mut guard = self.inner.write().unwrap();
            if !Self::can_relax(&guard) {
                return Err("Unlock Type Toll first to delete MC questions.".into());
            }
            let count = guard.config.mcq_questions.len();
            if count == 0 {
                return Ok(0);
            }
            guard.config.mcq_questions.clear();
            Self::prune_orphaned_pending_challenge(&mut guard.config);
            save_config(&guard.config)?;
            count
        };
        self.notify_all();
        Ok(removed)
    }

    pub fn remove_mcq_question(&self, id: &str) -> Result<(), String> {
        {
            let mut guard = self.inner.write().unwrap();
            if !Self::can_relax(&guard) {
                return Err("Unlock Type Toll first to delete MC questions.".into());
            }
            let before = guard.config.mcq_questions.len();
            guard.config.mcq_questions.retain(|q| q.id != id);
            if guard.config.mcq_questions.len() == before {
                return Err("MC question not found".into());
            }
            Self::prune_orphaned_pending_challenge(&mut guard.config);
            save_config(&guard.config)?;
        }
        self.notify_all();
        Ok(())
    }

    pub fn get_mcq_stats(&self, group: Option<&str>, days: u32) -> McqStatsReport {
        let guard = self.inner.read().unwrap();
        build_mcq_stats_report(&guard.config.mcq_questions, &guard.config.mcq_attempts, group, days)
    }

    pub fn reset_mcq_stats(&self, group: Option<&str>) -> Result<usize, String> {
        let removed = {
            let mut guard = self.inner.write().unwrap();
            let before = guard.config.mcq_attempts.len();
            if before == 0 {
                return Ok(0);
            }
            if let Some(target_group) = group.map(str::trim).filter(|s| !s.is_empty()) {
                let questions_by_id: HashMap<String, Option<String>> = guard
                    .config
                    .mcq_questions
                    .iter()
                    .map(|q| (q.id.clone(), q.batch_label.clone()))
                    .collect();
                guard.config.mcq_attempts.retain(|a| {
                    let resolved = if let Some(q_label) = questions_by_id.get(&a.question_id) {
                        resolve_group_name(q_label.as_deref())
                    } else {
                        resolve_group_name(a.group_label.as_deref())
                    };
                    resolved != target_group
                });
            } else {
                guard.config.mcq_attempts.clear();
            }
            let count = before - guard.config.mcq_attempts.len();
            if count > 0 {
                save_config(&guard.config)?;
            }
            count
        };
        if removed > 0 {
            self.notify_ui();
        }
        Ok(removed)
    }

    pub fn set_browser_watched(&self, browser_id: &str, enabled: bool) -> Result<(), String> {
        {
            let mut guard = self.inner.write().unwrap();
            if !enabled && !Self::can_relax(&guard) {
                return Err("Unlock Type Toll first to stop watching a browser.".into());
            }
            let browser = guard
                .config
                .watched_browsers
                .iter_mut()
                .find(|b| b.id == browser_id)
                .ok_or_else(|| "Browser not found".to_string())?;
            browser.enabled = enabled;
            save_config(&guard.config)?;
        }
        self.notify_all();
        Ok(())
    }

    pub fn set_autostart_config(&self, enabled: bool) -> Result<(), String> {
        {
            let mut guard = self.inner.write().unwrap();
            if !enabled && !Self::can_relax(&guard) {
                return Err("Unlock Type Toll first to disable launch on login.".into());
            }
            crate::platform::set_autostart(enabled)?;
            guard.config.autostart = enabled;
            save_config(&guard.config)?;
        }
        self.notify_all();
        Ok(())
    }

    pub fn complete_onboarding(&self) -> Result<(), String> {
        {
            let mut guard = self.inner.write().unwrap();
            if guard.config.passages.is_empty() && guard.config.mcq_questions.is_empty() {
                return Err("Add at least one passage or MC question before enabling protection.".into());
            }
            guard.config.onboarding_complete = true;
            guard.lock_mode = LockMode::Locked;
            guard.last_lock_reason = Some("onboarding_complete".into());
            let _ = crate::platform::set_autostart(guard.config.autostart);
            save_config(&guard.config)?;
        }
        self.notify_all();
        Ok(())
    }

    pub fn watchdog_context(&self) -> (bool, bool, bool, Vec<WatchedBrowser>) {
        let guard = self.inner.read().unwrap();
        let locked = match guard.lock_mode {
            LockMode::Locked => true,
            LockMode::UnlockedUntil(until) => Utc::now() >= until,
        };
        (
            guard.config.onboarding_complete,
            locked,
            guard.server_listening,
            guard.config.watched_browsers.clone(),
        )
    }

    pub fn sync_payload(&self) -> SyncPayload {
        let guard = self.inner.read().unwrap();
        let (locked, unlocked_until_ms, unlimited) = match guard.lock_mode {
            LockMode::Locked => (true, None, false),
            LockMode::UnlockedUntil(until) => {
                if Utc::now() >= until {
                    (true, None, false)
                } else {
                    (false, Some(until.timestamp_millis()), false)
                }
            }
        };

        SyncPayload {
            kind: "state",
            locked,
            unlocked_until_ms,
            unlimited,
            server_port: guard.active_server_port,
            rules: guard
                .config
                .blocked_sites
                .iter()
                .map(|s| ExtensionRule {
                    host: s.host.clone(),
                    path_prefix: s.path_prefix.clone(),
                })
                .collect(),
        }
    }

    pub fn snapshot(&self) -> AppSnapshot {
        let guard = self.inner.read().unwrap();
        let now = Utc::now();
        let (locked, unlocked_until_ms, unlimited, remaining_seconds) = match guard.lock_mode {
            LockMode::Locked => (true, None, false, None),
            LockMode::UnlockedUntil(until) => {
                if now >= until {
                    (true, None, false, None)
                } else {
                    let rem = (until - now).num_seconds().max(0);
                    (false, Some(until.timestamp_millis()), false, Some(rem))
                }
            }
        };

        let connected_browsers = guard
            .config
            .watched_browsers
            .iter()
            .map(|wb| {
                if let Some(hb) = guard.heartbeats.get(&wb.id) {
                    let fresh = hb.last_seen.elapsed() <= Duration::from_secs(HEARTBEAT_TIMEOUT_SECS);
                    ConnectedBrowserInfo {
                        browser_id: wb.id.clone(),
                        connected: fresh,
                        last_seen_at: Some(hb.last_seen_at),
                        extension_version: Some(hb.extension_version.clone()),
                    }
                } else {
                    ConnectedBrowserInfo {
                        browser_id: wb.id.clone(),
                        connected: false,
                        last_seen_at: None,
                        extension_version: None,
                    }
                }
            })
            .collect();

        let mcq_stats_summary =
            build_mcq_stats_summary(&guard.config.mcq_attempts, Local::now().date_naive());

        AppSnapshot {
            locked,
            unlocked_until_ms,
            unlimited,
            remaining_seconds,
            last_lock_reason: guard.last_lock_reason.clone(),
            onboarding_complete: guard.config.onboarding_complete,
            autostart: guard.config.autostart,
            server_port: guard.active_server_port,
            server_listening: guard.server_listening,
            server_error: guard.server_error.clone(),
            blocked_sites: guard.config.blocked_sites.clone(),
            passages: guard.config.passages.clone(),
            mcq_questions: guard.config.mcq_questions.clone(),
            mcq_stats_summary,
            watched_browsers: guard.config.watched_browsers.clone(),
            connected_browsers,
            watchdog_active: guard.config.onboarding_complete && locked && guard.server_listening,
            voice_config: guard.config.voice.clone(),
        }
    }
}

pub fn normalize_browser_id(raw: &str) -> String {
    let lower = raw.trim().to_ascii_lowercase();
    match lower.as_str() {
        "msedge" | "microsoft edge" | "edge" => "edge".into(),
        "google chrome" | "chrome" | "chromium" => "chrome".into(),
        "mozilla firefox" | "firefox" => "firefox".into(),
        "brave" | "brave browser" => "brave".into(),
        "opera" | "opera_gx" | "opera gx" => "opera".into(),
        "vivaldi" => "vivaldi".into(),
        "arc" => "arc".into(),
        "librewolf" => "librewolf".into(),
        "waterfox" => "waterfox".into(),
        "zen" | "zen browser" => "zen".into(),
        other => other.to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn test_config(onboarding_complete: bool) -> AppConfig {
        let mut cfg = AppConfig::default();
        cfg.onboarding_complete = onboarding_complete;
        cfg.add_blocked_site("youtube.com/shorts").unwrap();
        cfg
    }

    #[test]
    fn defaults_locked_and_enforces_stricter_only_when_locked() {
        let state = AppState::new(test_config(true));
        assert!(state.is_locked());

        let site_id = state.snapshot().blocked_sites[0].id.clone();
        let passage_id = state.snapshot().passages[0].id.clone();

        // Relaxing operations must fail while locked
        assert!(state.remove_blocked_site(&site_id).is_err());
        assert!(state.remove_passage(&passage_id).is_err());
        assert!(state.update_passage(&passage_id, "New", "Shortened passage text here.").is_err());
        assert!(state.set_browser_watched("chrome", false).is_err());
        assert!(state.set_autostart_config(false).is_err());
    }

    #[test]
    fn challenge_unlocks_max_five_minutes_and_stacks_increments() {
        let state = AppState::new(test_config(true));
        let IssuedChallenge::Passage {
            challenge_id,
            passage_text,
            ..
        } = state.issue_challenge().unwrap()
        else {
            panic!("expected passage");
        };

        // Failing attempt keeps locked
        let bad = state
            .submit_challenge(&challenge_id, "completely wrong text", Some(5))
            .unwrap();
        assert!(!bad.passed);
        assert!(state.is_locked());

        // Passing attempt clamps >5m (and None) strictly to 5 minutes
        let ok = state
            .submit_challenge(&challenge_id, &passage_text, Some(60))
            .unwrap();
        assert!(ok.passed);
        assert!(!state.is_locked());
        let rem1 = state.remaining_seconds().unwrap();
        assert!(rem1 > 290 && rem1 <= 300, "expected ~300s, got {}", rem1);

        // Second passing attempt while unlocked stacks another +5 minutes (~600s total)
        let IssuedChallenge::Passage {
            challenge_id: id2,
            passage_text: text2,
            ..
        } = state.issue_challenge().unwrap()
        else {
            panic!("expected passage");
        };
        let ok2 = state.submit_challenge(&id2, &text2, None).unwrap();
        assert!(ok2.passed);
        let rem2 = state.remaining_seconds().unwrap();
        assert!(rem2 > 590 && rem2 <= 600, "expected ~600s, got {}", rem2);

        // Manual lock immediately re-locks
        state.lock("manual");
        assert!(state.is_locked());
        assert!(state.remaining_seconds().is_none());
    }

    #[test]
    fn mcq_correct_unlocks_and_wrong_requires_explanation_typing() {
        let mut cfg = AppConfig::default();
        cfg.onboarding_complete = true;
        cfg.passages.clear();
        let line = r#"<question>Which control keeps data in one country?</question><a>Availability Zones</a><a correct="true">Choosing a Region in that country</a><a>Edge locations</a><a>Lowest price Region</a><explanation>Data stored in a Region stays in that Region unless explicitly replicated elsewhere.</explanation>"#;
        let state = AppState::new(cfg);
        let bulk = state.add_mcq_questions_bulk(line, Some("AWS Deck")).unwrap();
        assert_eq!(bulk.added_count, 1);

        // 1) Answer correctly -> unlocks immediately for 5 min
        let IssuedChallenge::Mcq {
            challenge_id: cid1,
            options: opts1,
            correct_count: cc1,
            ..
        } = state.issue_challenge().unwrap()
        else {
            panic!("expected mcq");
        };
        assert_eq!(opts1.len(), 4);
        assert_eq!(cc1, 1);
        let right_idx = opts1
            .iter()
            .position(|o| o == "Choosing a Region in that country")
            .unwrap();
        let res1 = state.submit_mcq_answer(&cid1, vec![right_idx], Some(5)).unwrap();
        assert!(res1.correct);
        assert!(res1.unlocked);
        assert!(!state.is_locked());

        state.lock("manual");

        // 2) Answer wrongly -> stays locked, cannot re-guess, must type explanation
        let IssuedChallenge::Mcq {
            challenge_id: cid2,
            options: opts2,
            ..
        } = state.issue_challenge().unwrap()
        else {
            panic!("expected mcq");
        };
        let wrong_idx = opts2
            .iter()
            .position(|o| o != "Choosing a Region in that country")
            .unwrap();
        let res2 = state.submit_mcq_answer(&cid2, vec![wrong_idx], Some(5)).unwrap();
        assert!(!res2.correct);
        assert!(!res2.unlocked);
        assert!(state.is_locked());
        // Cannot guess again on the same challenge
        assert!(state
            .submit_mcq_answer(&cid2, res2.correct_indices.clone(), Some(5))
            .is_err());

        // Typing the revealed explanation unlocks for 5 min
        let eval = state
            .submit_challenge(&cid2, &res2.explanation, Some(5))
            .unwrap();
        assert!(eval.passed);
        assert!(!state.is_locked());
    }

    #[test]
    fn mcq_multi_answer_requires_exact_set_match() {
        let mut cfg = AppConfig::default();
        cfg.onboarding_complete = true;
        cfg.passages.clear();
        let line = r#"<question>Choose TWO high-availability controls.</question><a correct="true">Multi-AZ</a><a correct="true">Auto Scaling</a><a>Single instance</a><a>Manual backup</a><a>Local disk</a><explanation>Multi-AZ and Auto Scaling work together to survive Availability Zone failures automatically.</explanation>"#;
        let state = AppState::new(cfg);
        assert_eq!(state.add_mcq_questions_bulk(line, None).unwrap().added_count, 1);

        // Partial selection (only 1 of 2 correct) fails and requires explanation typing
        let IssuedChallenge::Mcq {
            challenge_id: cid1,
            options: opts1,
            correct_count: cc1,
            ..
        } = state.issue_challenge().unwrap()
        else {
            panic!("expected mcq");
        };
        assert_eq!(cc1, 2);
        let one_right = opts1.iter().position(|o| o == "Multi-AZ").unwrap();
        let partial = state.submit_mcq_answer(&cid1, vec![one_right], Some(5)).unwrap();
        assert!(!partial.correct);
        assert_eq!(partial.correct_indices.len(), 2);
        assert!(state.is_locked());

        // Reloading before completing the explanation keeps the same wrong-state challenge
        let IssuedChallenge::Mcq {
            challenge_id: reloaded_cid,
            answered_wrong,
            ..
        } = state.issue_challenge().unwrap()
        else {
            panic!("expected mcq");
        };
        assert_eq!(reloaded_cid, cid1);
        assert!(answered_wrong);

        // Complete the explanation fallback to advance to the next challenge
        assert!(state
            .submit_challenge(&cid1, &partial.explanation, Some(5))
            .unwrap()
            .passed);
        state.lock("manual");

        // Exact selection of both correct answers unlocks immediately
        let IssuedChallenge::Mcq {
            challenge_id: cid2,
            options: opts2,
            answered_wrong: aw2,
            ..
        } = state.issue_challenge().unwrap()
        else {
            panic!("expected mcq");
        };
        assert_ne!(cid2, cid1);
        assert!(!aw2);
        let both_right: Vec<usize> = opts2
            .iter()
            .enumerate()
            .filter_map(|(i, o)| if o == "Multi-AZ" || o == "Auto Scaling" { Some(i) } else { None })
            .collect();
        let win = state.submit_mcq_answer(&cid2, both_right, Some(5)).unwrap();
        assert!(win.correct);
        assert!(win.unlocked);
        assert!(!state.is_locked());
    }

    #[test]
    fn heartbeats_are_tracked_per_browser_family() {
        let state = AppState::new(test_config(true));
        state.record_heartbeat("chrome", "0.1.0");
        assert!(state.has_fresh_heartbeat("chrome"));
        assert!(!state.has_fresh_heartbeat("edge"));
        assert!(!state.has_fresh_heartbeat("firefox"));
    }

    #[test]
    fn bulk_add_handles_multiline_commas_duplicates_and_errors() {
        let state = AppState::new(test_config(true));
        let res = state
            .add_blocked_sites_bulk(
                "bsky.app\nchess.com, facebook.com\nchess.com\nnot a valid domain?\nyoutube.com/shorts",
                Some("Social Batch"),
            )
            .unwrap();
        assert_eq!(res.added.len(), 3);
        assert_eq!(res.skipped_duplicates.len(), 2); // chess.com + youtube.com/shorts
        assert!(!res.errors.is_empty());

        let batch_id = res.added[0].batch_id.clone().unwrap();
        // Cannot delete batch while locked
        assert!(state.remove_blocked_site_batch(&batch_id).is_err());

        // Unlock and delete the entire batch in one call (keeps pre-existing youtube.com/shorts)
        let IssuedChallenge::Passage {
            challenge_id,
            passage_text,
            ..
        } = state.issue_challenge().unwrap()
        else {
            panic!("expected passage");
        };
        state
            .submit_challenge(&challenge_id, &passage_text, Some(5))
            .unwrap();
        let removed = state.remove_blocked_site_batch(&batch_id).unwrap();
        assert_eq!(removed, 3);
        assert_eq!(state.snapshot().blocked_sites.len(), 1);
    }

    #[test]
    fn bulk_add_passages_splits_newlines_dedups_and_skips_short_lines() {
        let state = AppState::new(test_config(false));
        let input = "\nFirst passage chunk that is definitely long enough.\n\
                     Second passage chunk that is also long enough to pass.\n\
                     First passage chunk that is definitely long enough.\n\
                     too short\n";
        let res = state.add_passages_bulk(input, Some("Study Pack")).unwrap();
        assert_eq!(res.added_count, 2);
        assert_eq!(res.skipped_duplicates, 1);
        assert_eq!(res.skipped_too_short, 1);

        let batch_id = state
            .snapshot()
            .passages
            .iter()
            .find_map(|p| p.batch_id.clone())
            .unwrap();
        assert_eq!(state.remove_passage_batch(&batch_id).unwrap(), 2);
        assert_eq!(state.snapshot().passages.len(), 1);
    }

    #[test]
    fn watchdog_stays_paused_until_local_server_is_listening() {
        let state = AppState::new(test_config(true));

        let snap = state.snapshot();
        assert!(!snap.server_listening);
        assert!(!snap.watchdog_active);
        assert_eq!(snap.server_error, None);
        let (onboarding, locked, listening, _) = state.watchdog_context();
        assert!(onboarding && locked && !listening);

        state.set_server_listening(true, Some(17823), None);
        let snap = state.snapshot();
        assert!(snap.server_listening);
        assert!(snap.watchdog_active);
        assert_eq!(snap.server_port, 17823);
        assert_eq!(snap.server_error, None);

        state.set_server_listening(false, None, Some("bind failed".into()));
        let snap = state.snapshot();
        assert!(!snap.server_listening);
        assert!(!snap.watchdog_active);
        assert_eq!(snap.server_error.as_deref(), Some("bind failed"));
    }

    #[test]
    fn mcq_attempts_are_recorded_by_group_and_can_be_reset() {
        let mut cfg = AppConfig::default();
        cfg.onboarding_complete = true;
        cfg.passages.clear();
        let line = r#"<question>Which service stores objects?</question><a correct="true">Amazon S3</a><a>Amazon EC2</a><explanation>Amazon S3 is an object storage service designed for high durability across Availability Zones.</explanation>"#;
        let state = AppState::new(cfg);
        state.add_mcq_questions_bulk(line, Some("AWS Storage")).unwrap();

        // 1st attempt: wrong
        let IssuedChallenge::Mcq {
            challenge_id: cid1,
            options: opts1,
            group_label: gl1,
            ..
        } = state.issue_challenge().unwrap()
        else {
            panic!("expected mcq");
        };
        assert_eq!(gl1.as_deref(), Some("AWS Storage"));
        let wrong_idx = opts1.iter().position(|o| o == "Amazon EC2").unwrap();
        let res1 = state.submit_mcq_answer(&cid1, vec![wrong_idx], Some(5)).unwrap();
        assert!(!res1.correct);

        // Finish explanation fallback so the next challenge can be issued
        assert!(state
            .submit_challenge(&cid1, &res1.explanation, Some(5))
            .unwrap()
            .passed);

        // 2nd attempt: right
        let IssuedChallenge::Mcq {
            challenge_id: cid2,
            options: opts2,
            ..
        } = state.issue_challenge().unwrap()
        else {
            panic!("expected mcq");
        };
        let right_idx = opts2.iter().position(|o| o == "Amazon S3").unwrap();
        let res2 = state.submit_mcq_answer(&cid2, vec![right_idx], Some(5)).unwrap();
        assert!(res2.correct);

        // Snapshot summary + full stats report should show 1/2 (50.0%) in AWS Storage
        let snap = state.snapshot();
        assert_eq!(snap.mcq_stats_summary.total_attempts, 2);
        assert_eq!(snap.mcq_stats_summary.total_correct, 1);
        assert_eq!(snap.mcq_stats_summary.today_attempts, 2);

        let report = state.get_mcq_stats(Some("AWS Storage"), 14);
        assert_eq!(report.overall.total_attempts, 2);
        assert_eq!(report.overall.accuracy_pct, Some(50.0));
        assert_eq!(report.question_stats.len(), 1);
        assert_eq!(report.question_stats[0].incorrect_attempts, 1);
        assert_eq!(report.question_stats[0].correct_attempts, 1);
        assert_eq!(report.question_stats[0].miss_rate_pct, 50.0);
        assert_eq!(report.question_stats[0].recent_results, vec![false, true]);

        // Reset scoped to a non-matching group leaves AWS Storage untouched
        assert_eq!(state.reset_mcq_stats(Some("Other Group")).unwrap(), 0);
        assert_eq!(state.snapshot().mcq_stats_summary.total_attempts, 2);

        // Reset scoped to AWS Storage removes both attempts
        assert_eq!(state.reset_mcq_stats(Some("AWS Storage")).unwrap(), 2);
        assert_eq!(state.snapshot().mcq_stats_summary.total_attempts, 0);
    }

    #[test]
    fn voice_completion_unlocks_and_rejects_reused_challenge() {
        let state = AppState::new(test_config(true));
        let IssuedChallenge::Passage { challenge_id, .. } = state.issue_challenge().unwrap() else {
            panic!("expected passage");
        };

        // Voice config defaults to forgiving 85% and auto communications-first mic
        let vcfg = state.voice_config();
        assert_eq!(vcfg.device_id, "auto");
        assert_eq!(vcfg.accuracy_percent, 85);
        assert_eq!(vcfg.preferred_mode, "type");

        // Completing via server-authoritative voice callback unlocks +5 min
        let (added, rem) = state.complete_voice_challenge(&challenge_id, 5).unwrap();
        assert_eq!(added, 5);
        assert!(!state.is_locked());
        assert!(rem.unwrap() > 290 && rem.unwrap() <= 300);

        // Replaying the same challenge_id must fail
        assert!(state.complete_voice_challenge(&challenge_id, 5).is_err());
    }

    #[test]
    fn pending_challenge_stays_consistent_across_reloads_locks_and_restarts() {
        let mut cfg = test_config(true);
        cfg.add_passage(
            "Passage Two",
            "This is a second passage that is plenty long enough to pass validation.",
        )
        .unwrap();
        cfg.add_passage(
            "Passage Three",
            "This is a third passage that is also plenty long enough to pass validation.",
        )
        .unwrap();
        let mcq_lines = concat!(
            r#"<question>Question One?</question><a correct="true">Right 1</a><a>Wrong 1A</a><a>Wrong 1B</a><explanation>Explanation one is definitely longer than twenty characters.</explanation>"#,
            "\n",
            r#"<question>Question Two?</question><a correct="true">Right 2</a><a>Wrong 2A</a><a>Wrong 2B</a><explanation>Explanation two is definitely longer than twenty characters.</explanation>"#
        );

        let state = AppState::new(cfg);
        assert_eq!(state.add_mcq_questions_bulk(mcq_lines, None).unwrap().added_count, 2);

        let first = state.issue_challenge().unwrap();
        let first_json = serde_json::to_string(&first).unwrap();

        // Repeated calls (multiple tabs, browsers, app modal reloads) return the exact same challenge
        for _ in 0..15 {
            let again = state.issue_challenge().unwrap();
            assert_eq!(serde_json::to_string(&again).unwrap(), first_json);
        }

        // Lock events must NOT clear or reroll the pending challenge
        state.lock("screen_lock");
        let after_lock = state.issue_challenge().unwrap();
        assert_eq!(serde_json::to_string(&after_lock).unwrap(), first_json);

        // Persisting config to JSON and recreating AppState (app restart) preserves exact same challenge
        let persisted_json = {
            let guard = state.inner.read().unwrap();
            assert!(guard.config.pending_challenge.is_some());
            serde_json::to_string(&guard.config).unwrap()
        };
        let reloaded_cfg: AppConfig = serde_json::from_str(&persisted_json).unwrap();
        let restarted = AppState::new(reloaded_cfg);
        let after_restart = restarted.issue_challenge().unwrap();
        assert_eq!(serde_json::to_string(&after_restart).unwrap(), first_json);

        // Completing the challenge clears it and advances to a different item
        let first_id = match &after_restart {
            IssuedChallenge::Passage {
                challenge_id,
                passage_text,
                ..
            } => {
                assert!(restarted
                    .submit_challenge(challenge_id, passage_text, Some(5))
                    .unwrap()
                    .passed);
                challenge_id.clone()
            }
            IssuedChallenge::Mcq {
                challenge_id,
                options,
                ..
            } => {
                let right_idx = options
                    .iter()
                    .position(|o| o.starts_with("Right "))
                    .unwrap();
                let res = restarted
                    .submit_mcq_answer(challenge_id, vec![right_idx], Some(5))
                    .unwrap();
                assert!(res.correct);
                challenge_id.clone()
            }
        };

        // Re-submitting the completed challenge from another stale tab must fail
        assert!(restarted.submit_challenge(&first_id, "anything", Some(5)).is_err());

        let next = restarted.issue_challenge().unwrap();
        let next_id = match &next {
            IssuedChallenge::Passage { challenge_id, .. }
            | IssuedChallenge::Mcq { challenge_id, .. } => challenge_id.clone(),
        };
        assert_ne!(next_id, first_id);
        assert_ne!(serde_json::to_string(&next).unwrap(), first_json);
    }

    #[test]
    fn wrong_mcq_state_persists_across_reloads_and_restarts_until_explanation_completed() {
        let mut cfg = AppConfig::default();
        cfg.onboarding_complete = true;
        cfg.passages.clear();
        let mcq_lines = concat!(
            r#"<question>First persistent MCQ?</question><a correct="true">Correct A</a><a>Wrong A1</a><a>Wrong A2</a><explanation>Explanation A must be typed or read aloud before advancing.</explanation>"#,
            "\n",
            r#"<question>Second persistent MCQ?</question><a correct="true">Correct B</a><a>Wrong B1</a><a>Wrong B2</a><explanation>Explanation B must be typed or read aloud before advancing.</explanation>"#
        );
        let state = AppState::new(cfg);
        assert_eq!(state.add_mcq_questions_bulk(mcq_lines, None).unwrap().added_count, 2);

        let IssuedChallenge::Mcq {
            challenge_id,
            options,
            answered_wrong,
            explanation,
            correct_indices,
            ..
        } = state.issue_challenge().unwrap()
        else {
            panic!("expected mcq");
        };
        // Unanswered MCQ must never leak correct answers or explanation
        assert!(!answered_wrong);
        assert!(explanation.is_none());
        assert!(correct_indices.is_empty());

        let wrong_idx = options.iter().position(|o| o.starts_with("Wrong ")).unwrap();
        let wrong_res = state
            .submit_mcq_answer(&challenge_id, vec![wrong_idx], Some(5))
            .unwrap();
        assert!(!wrong_res.correct);

        // Reloading / opening in another browser or app restores the exact wrong state + explanation
        let persisted_json = {
            let guard = state.inner.read().unwrap();
            serde_json::to_string(&guard.config).unwrap()
        };
        let restarted = AppState::new(serde_json::from_str(&persisted_json).unwrap());
        let IssuedChallenge::Mcq {
            challenge_id: cid_after,
            options: opts_after,
            answered_wrong: aw_after,
            selected_indices: sel_after,
            correct_indices: corr_after,
            explanation: exp_after,
            ..
        } = restarted.issue_challenge().unwrap()
        else {
            panic!("expected mcq");
        };
        assert_eq!(cid_after, challenge_id);
        assert_eq!(opts_after, options);
        assert!(aw_after);
        assert_eq!(sel_after, vec![wrong_idx]);
        assert_eq!(corr_after, wrong_res.correct_indices);
        assert_eq!(exp_after.as_deref(), Some(wrong_res.explanation.as_str()));

        // Re-guessing on the reloaded/restarted challenge is still blocked
        assert!(restarted
            .submit_mcq_answer(&cid_after, wrong_res.correct_indices.clone(), Some(5))
            .is_err());

        // Completing the explanation unlocks and lets the next challenge advance cleanly
        assert!(restarted
            .submit_challenge(&cid_after, &wrong_res.explanation, Some(5))
            .unwrap()
            .passed);
        let IssuedChallenge::Mcq {
            challenge_id: next_cid,
            answered_wrong: next_aw,
            explanation: next_exp,
            ..
        } = restarted.issue_challenge().unwrap()
        else {
            panic!("expected next mcq");
        };
        assert_ne!(next_cid, challenge_id);
        assert!(!next_aw);
        assert!(next_exp.is_none());
    }

    #[test]
    fn editing_or_deleting_pinned_passage_while_unlocked_syncs_pending_challenge() {
        let mut cfg = test_config(false);
        cfg.add_passage(
            "Backup Passage",
            "A backup passage that remains available if the first one is deleted.",
        )
        .unwrap();
        let state = AppState::new(cfg);

        let IssuedChallenge::Passage {
            challenge_id,
            passage_title,
            ..
        } = state.issue_challenge().unwrap()
        else {
            panic!("expected passage");
        };

        let pinned_id = state
            .snapshot()
            .passages
            .into_iter()
            .find(|p| p.title == passage_title)
            .unwrap()
            .id;

        // Editing updates the pinned challenge text in place
        let updated_text = "Updated passage text that is certainly longer than twenty chars.";
        state
            .update_passage(&pinned_id, "Updated Title", updated_text)
            .unwrap();
        let IssuedChallenge::Passage {
            challenge_id: cid_after_edit,
            passage_title: title_after_edit,
            passage_text: text_after_edit,
            ..
        } = state.issue_challenge().unwrap()
        else {
            panic!("expected passage");
        };
        assert_eq!(cid_after_edit, challenge_id);
        assert_eq!(title_after_edit, "Updated Title");
        assert_eq!(text_after_edit, updated_text);

        // Deleting the pinned passage clears it so the remaining passage is served
        state.remove_passage(&pinned_id).unwrap();
        let IssuedChallenge::Passage {
            challenge_id: cid_after_delete,
            ..
        } = state.issue_challenge().unwrap()
        else {
            panic!("expected remaining passage");
        };
        assert_ne!(cid_after_delete, challenge_id);
    }
}

