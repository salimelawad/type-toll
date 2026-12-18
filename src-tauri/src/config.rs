use std::fs;
use std::path::PathBuf;

use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::matcher::{format_canonical_pattern, parse_rule_pattern};
use crate::mcq::McqOption;
use crate::typing::normalize_for_typing;

pub const DEFAULT_SERVER_PORT: u16 = 47823;

fn default_voice_device_id() -> String {
    "auto".into()
}

fn default_voice_accuracy_percent() -> u32 {
    crate::voice::ipa_aligner::DEFAULT_VOICE_ACCURACY_PERCENT
}

fn default_preferred_challenge_mode() -> String {
    "type".into()
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct VoiceConfig {
    #[serde(default = "default_voice_device_id")]
    pub device_id: String,
    #[serde(default = "default_voice_accuracy_percent")]
    pub accuracy_percent: u32,
    #[serde(default = "default_preferred_challenge_mode")]
    pub preferred_mode: String,
}

impl Default for VoiceConfig {
    fn default() -> Self {
        Self {
            device_id: default_voice_device_id(),
            accuracy_percent: default_voice_accuracy_percent(),
            preferred_mode: default_preferred_challenge_mode(),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BlockedSite {
    pub id: String,
    pub pattern: String,
    pub host: String,
    pub path_prefix: Option<String>,
    pub created_at: DateTime<Utc>,
    #[serde(default)]
    pub batch_id: Option<String>,
    #[serde(default)]
    pub batch_label: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Passage {
    pub id: String,
    pub title: String,
    pub text: String,
    pub created_at: DateTime<Utc>,
    #[serde(default)]
    pub batch_id: Option<String>,
    #[serde(default)]
    pub batch_label: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct McqQuestion {
    pub id: String,
    pub question: String,
    pub options: Vec<McqOption>,
    pub explanation: String,
    pub created_at: DateTime<Utc>,
    #[serde(default)]
    pub batch_id: Option<String>,
    #[serde(default)]
    pub batch_label: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct McqAttempt {
    pub id: String,
    pub question_id: String,
    #[serde(default)]
    pub group_label: Option<String>,
    pub correct: bool,
    pub answered_at: DateTime<Utc>,
    #[serde(default)]
    pub local_date: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WatchedBrowser {
    pub id: String,
    pub name: String,
    pub executables: Vec<String>,
    pub enabled: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum PendingChallengeKind {
    #[serde(rename_all = "camelCase")]
    Passage {
        passage_id: String,
        passage_title: String,
        passage_text: String,
    },
    #[serde(rename_all = "camelCase")]
    Mcq {
        question_id: String,
        question: String,
        #[serde(default)]
        group_label: Option<String>,
        options: Vec<McqOption>,
        explanation: String,
        #[serde(default)]
        answered_wrong: bool,
        #[serde(default)]
        selected_indices: Vec<usize>,
    },
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PendingChallenge {
    pub challenge_id: String,
    pub kind: PendingChallengeKind,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AppConfig {
    pub onboarding_complete: bool,
    pub autostart: bool,
    pub server_port: u16,
    pub blocked_sites: Vec<BlockedSite>,
    pub passages: Vec<Passage>,
    #[serde(default)]
    pub mcq_questions: Vec<McqQuestion>,
    #[serde(default)]
    pub mcq_attempts: Vec<McqAttempt>,
    pub watched_browsers: Vec<WatchedBrowser>,
    #[serde(default)]
    pub voice: VoiceConfig,
    #[serde(default)]
    pub pending_challenge: Option<PendingChallenge>,
}

pub fn default_watched_browsers() -> Vec<WatchedBrowser> {
    vec![
        WatchedBrowser {
            id: "chrome".into(),
            name: "Google Chrome".into(),
            executables: vec!["chrome".into()],
            enabled: true,
        },
        WatchedBrowser {
            id: "edge".into(),
            name: "Microsoft Edge".into(),
            executables: vec!["msedge".into()],
            enabled: true,
        },
        WatchedBrowser {
            id: "firefox".into(),
            name: "Mozilla Firefox".into(),
            executables: vec!["firefox".into()],
            enabled: true,
        },
        WatchedBrowser {
            id: "brave".into(),
            name: "Brave".into(),
            executables: vec!["brave".into()],
            enabled: true,
        },
        WatchedBrowser {
            id: "opera".into(),
            name: "Opera / Opera GX".into(),
            executables: vec!["opera".into(), "opera_gx".into()],
            enabled: true,
        },
        WatchedBrowser {
            id: "vivaldi".into(),
            name: "Vivaldi".into(),
            executables: vec!["vivaldi".into()],
            enabled: true,
        },
        WatchedBrowser {
            id: "arc".into(),
            name: "Arc".into(),
            executables: vec!["arc".into()],
            enabled: true,
        },
        WatchedBrowser {
            id: "librewolf".into(),
            name: "LibreWolf".into(),
            executables: vec!["librewolf".into()],
            enabled: true,
        },
        WatchedBrowser {
            id: "waterfox".into(),
            name: "Waterfox".into(),
            executables: vec!["waterfox".into()],
            enabled: true,
        },
        WatchedBrowser {
            id: "zen".into(),
            name: "Zen Browser".into(),
            executables: vec!["zen".into()],
            enabled: true,
        },
    ]
}

impl Default for AppConfig {
    fn default() -> Self {
        Self {
            onboarding_complete: false,
            autostart: true,
            server_port: DEFAULT_SERVER_PORT,
            blocked_sites: Vec::new(),
            passages: vec![Passage {
                id: Uuid::new_v4().to_string(),
                title: "Intentional Pause".into(),
                text: "I am choosing to open this site deliberately rather than out of habit. \
                       Before continuing, I will decide how much time I actually want to spend here \
                       and return to what matters once that time is up."
                    .into(),
                created_at: Utc::now(),
                batch_id: None,
                batch_label: None,
            }],
            mcq_questions: Vec::new(),
            mcq_attempts: Vec::new(),
            watched_browsers: default_watched_browsers(),
            voice: VoiceConfig::default(),
            pending_challenge: None,
        }
    }
}

impl AppConfig {
    pub fn add_blocked_site(&mut self, raw: &str) -> Result<BlockedSite, String> {
        let (host, path_prefix) = parse_rule_pattern(raw)?;
        let canonical = format_canonical_pattern(&host, path_prefix.as_deref());

        if self
            .blocked_sites
            .iter()
            .any(|s| s.host == host && s.path_prefix == path_prefix)
        {
            return Err(format!("'{}' is already on your blocklist", canonical));
        }

        let site = BlockedSite {
            id: Uuid::new_v4().to_string(),
            pattern: canonical,
            host,
            path_prefix,
            created_at: Utc::now(),
            batch_id: None,
            batch_label: None,
        };
        self.blocked_sites.push(site.clone());
        Ok(site)
    }

    pub fn add_passage(&mut self, title: &str, text: &str) -> Result<Passage, String> {
        let clean_text = normalize_for_typing(text);
        if clean_text.chars().count() < 20 {
            return Err("Passage must be at least 20 characters long".into());
        }
        let clean_title = if title.trim().is_empty() {
            format!("Passage {}", self.passages.len() + 1)
        } else {
            title.trim().to_string()
        };

        let passage = Passage {
            id: Uuid::new_v4().to_string(),
            title: clean_title,
            text: clean_text,
            created_at: Utc::now(),
            batch_id: None,
            batch_label: None,
        };
        self.passages.push(passage.clone());
        Ok(passage)
    }

    pub fn update_passage(&mut self, id: &str, title: &str, text: &str) -> Result<Passage, String> {
        let clean_text = normalize_for_typing(text);
        if clean_text.chars().count() < 20 {
            return Err("Passage must be at least 20 characters long".into());
        }
        let passage = self
            .passages
            .iter_mut()
            .find(|p| p.id == id)
            .ok_or_else(|| "Passage not found".to_string())?;
        passage.title = if title.trim().is_empty() {
            "Untitled Passage".into()
        } else {
            title.trim().to_string()
        };
        passage.text = clean_text;
        Ok(passage.clone())
    }

    pub fn add_mcq_question(
        &mut self,
        question: &str,
        options: Vec<McqOption>,
        explanation: &str,
        batch_label: Option<&str>,
    ) -> Result<McqQuestion, String> {
        let clean_q = normalize_for_typing(question);
        if clean_q.is_empty() {
            return Err("Question cannot be empty".into());
        }
        let clean_opts: Vec<McqOption> = options
            .into_iter()
            .map(|o| McqOption {
                text: normalize_for_typing(&o.text),
                correct: o.correct,
            })
            .filter(|o| !o.text.is_empty())
            .collect();
        if clean_opts.len() < 2 {
            return Err("At least 2 non-empty answer choices are required".into());
        }
        if !clean_opts.iter().any(|o| o.correct) {
            return Err("At least one answer choice must be marked correct".into());
        }
        let clean_exp = normalize_for_typing(explanation);
        if clean_exp.chars().count() < 20 {
            return Err("Explanation must be at least 20 characters long".into());
        }
        let clean_group = batch_label
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_string);

        let item = McqQuestion {
            id: Uuid::new_v4().to_string(),
            question: clean_q,
            options: clean_opts,
            explanation: clean_exp,
            created_at: Utc::now(),
            batch_id: None,
            batch_label: clean_group,
        };
        self.mcq_questions.push(item.clone());
        Ok(item)
    }
}

pub fn config_file_path() -> PathBuf {
    let base = dirs::config_dir().unwrap_or_else(|| PathBuf::from("."));
    base.join("TypeToll").join("state.json")
}

pub fn log_file_path() -> PathBuf {
    let base = dirs::config_dir().unwrap_or_else(|| PathBuf::from("."));
    base.join("TypeToll").join("typetoll.log")
}

pub fn load_config() -> AppConfig {
    let path = config_file_path();
    if let Ok(raw) = fs::read_to_string(&path) {
        let clean = raw.trim_start_matches('\u{FEFF}');
        if let Ok(mut cfg) = serde_json::from_str::<AppConfig>(clean) {
            if cfg.watched_browsers.is_empty() {
                cfg.watched_browsers = default_watched_browsers();
            }
            if cfg.server_port == 0 {
                cfg.server_port = DEFAULT_SERVER_PORT;
            }
            return cfg;
        }
    }
    let default_cfg = AppConfig::default();
    let _ = save_config(&default_cfg);
    default_cfg
}

pub fn save_config(cfg: &AppConfig) -> Result<(), String> {
    if cfg!(test) {
        return Ok(());
    }
    let path = config_file_path();
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).map_err(|e| format!("Failed to create app data dir: {}", e))?;
    }
    let json =
        serde_json::to_string_pretty(cfg).map_err(|e| format!("Failed to serialize state: {}", e))?;
    let tmp = path.with_extension("json.tmp");
    fs::write(&tmp, json).map_err(|e| format!("Failed to write temp state: {}", e))?;
    fs::rename(&tmp, &path).map_err(|e| format!("Failed to save state: {}", e))?;
    Ok(())
}
