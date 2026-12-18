pub mod audio;
pub mod g2p;
pub mod gop;
pub mod ipa_aligner;
pub mod models;
pub mod ort_bridge;
pub mod stt;

use std::collections::HashSet;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{mpsc, Arc, Mutex};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use serde::Serialize;
use tokio::sync::broadcast;

use crate::voice::audio::{list_audio_inputs, start_capture, AudioInputDevice, CaptureHandle};
use crate::voice::g2p::NeuralG2p;
use crate::voice::gop::{AudioRingBuffer, Wav2Vec2GopVerifier};
use crate::voice::ipa_aligner::{AlignmentProgress, IpaStreamAligner};
use crate::voice::models::{
    resolve_g2p_paths, resolve_gop_paths, resolve_model_paths, ModelManager, ModelStatus,
};
use crate::voice::stt::StreamingSttEngine;

const MODEL_IDLE_UNLOAD_SECS: u64 = 90;

#[derive(Debug, Clone, Serialize)]
#[serde(tag = "type", rename_all = "camelCase")]
pub enum VoiceEvent {
    #[serde(rename_all = "camelCase")]
    SessionStarted {
        challenge_id: String,
        device_name: String,
        progress: AlignmentProgress,
    },
    #[serde(rename_all = "camelCase")]
    Progress {
        challenge_id: String,
        level: f32,
        progress: AlignmentProgress,
    },
    #[serde(rename_all = "camelCase")]
    AutoUnlocked {
        challenge_id: String,
        added_minutes: u32,
        remaining_seconds: Option<i64>,
        progress: AlignmentProgress,
    },
    #[serde(rename_all = "camelCase")]
    SessionStopped {
        challenge_id: String,
        reason: String,
    },
    #[serde(rename_all = "camelCase")]
    Error {
        challenge_id: Option<String>,
        message: String,
    },
    #[serde(rename_all = "camelCase")]
    MicTestLevel {
        device_name: String,
        level: f32,
    },
    #[serde(rename_all = "camelCase")]
    ModelStatus {
        status: ModelStatus,
    },
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct VoiceStatusSnapshot {
    pub model: ModelStatus,
    pub devices: Vec<AudioInputDevice>,
    pub active_challenge_id: Option<String>,
    pub active_device_name: Option<String>,
    pub mic_test_active: bool,
}

struct ActiveVoiceSession {
    challenge_id: String,
    device_name: String,
    stop_flag: Arc<AtomicBool>,
    worker: Option<JoinHandle<()>>,
}

impl ActiveVoiceSession {
    fn stop(&mut self) {
        self.stop_flag.store(true, Ordering::SeqCst);
        if let Some(h) = self.worker.take() {
            let _ = h.join();
        }
    }
}

impl Drop for ActiveVoiceSession {
    fn drop(&mut self) {
        self.stop();
    }
}

pub type AutoUnlockCallback =
    Arc<dyn Fn(&str, u32) -> Result<(u32, Option<i64>), String> + Send + Sync>;

struct GopRescueJob {
    word_idx: usize,
    ipa_variants: Vec<String>,
    audio_slice: Vec<f32>,
}

pub struct VoiceManager {
    models: Arc<ModelManager>,
    engine_cache: Arc<Mutex<Option<StreamingSttEngine>>>,
    g2p_cache: Arc<Mutex<Option<(Arc<NeuralG2p>, Instant)>>>,
    gop_cache: Arc<Mutex<Option<Arc<Wav2Vec2GopVerifier>>>>,
    active_session: Mutex<Option<ActiveVoiceSession>>,
    mic_test: Mutex<Option<CaptureHandle>>,
    events_tx: broadcast::Sender<VoiceEvent>,
}

impl VoiceManager {
    pub fn new() -> Arc<Self> {
        let (events_tx, _) = broadcast::channel(128);
        let mgr = Arc::new(Self {
            models: Arc::new(ModelManager::new()),
            engine_cache: Arc::new(Mutex::new(None)),
            g2p_cache: Arc::new(Mutex::new(None)),
            gop_cache: Arc::new(Mutex::new(None)),
            active_session: Mutex::new(None),
            mic_test: Mutex::new(None),
            events_tx,
        });

        // Periodically unload ONNX models when idle so background RAM stays ~25 MB
        let weak = Arc::downgrade(&mgr);
        std::thread::Builder::new()
            .name("typetoll-voice-idle-reaper".into())
            .spawn(move || loop {
                std::thread::sleep(Duration::from_secs(20));
                let Some(mgr) = weak.upgrade() else {
                    break;
                };
                let is_session_running = mgr
                    .active_session
                    .lock()
                    .map(|g| g.is_some())
                    .unwrap_or(false);
                if !is_session_running {
                    let idle_dur = Duration::from_secs(MODEL_IDLE_UNLOAD_SECS);
                    if let Ok(mut guard) = mgr.engine_cache.lock() {
                        if guard.as_ref().map(|e| e.is_idle_for(idle_dur)).unwrap_or(false) {
                            *guard = None;
                            tracing::info!("Unloaded idle streaming ASR model to free RAM");
                        }
                    }
                    if let Ok(mut guard) = mgr.g2p_cache.lock() {
                        if guard
                            .as_ref()
                            .map(|(_, t)| t.elapsed() >= idle_dur)
                            .unwrap_or(false)
                        {
                            *guard = None;
                            tracing::info!("Unloaded idle neural G2P model to free RAM");
                        }
                    }
                    if let Ok(mut guard) = mgr.gop_cache.lock() {
                        if guard.as_ref().map(|g| g.is_idle_for(idle_dur)).unwrap_or(false) {
                            *guard = None;
                            tracing::info!("Unloaded idle Wav2Vec2 acoustic verifier to free RAM");
                        }
                    }
                }
            })
            .ok();

        mgr
    }

    pub fn subscribe(&self) -> broadcast::Receiver<VoiceEvent> {
        self.events_tx.subscribe()
    }

    pub fn status_snapshot(&self) -> VoiceStatusSnapshot {
        let (active_challenge_id, active_device_name) = self
            .active_session
            .lock()
            .ok()
            .and_then(|g| {
                g.as_ref()
                    .map(|s| (Some(s.challenge_id.clone()), Some(s.device_name.clone())))
            })
            .unwrap_or((None, None));
        let mic_test_active = self.mic_test.lock().map(|g| g.is_some()).unwrap_or(false);

        VoiceStatusSnapshot {
            model: self.models.status(),
            devices: list_audio_inputs(),
            active_challenge_id,
            active_device_name,
            mic_test_active,
        }
    }

    pub fn start_model_download(
        &self,
        extra_notify: Option<Arc<dyn Fn() + Send + Sync>>,
    ) -> ModelStatus {
        let tx = self.events_tx.clone();
        let models = Arc::clone(&self.models);
        let on_change: Arc<dyn Fn() + Send + Sync> = Arc::new(move || {
            let _ = tx.send(VoiceEvent::ModelStatus {
                status: models.status(),
            });
            if let Some(ref cb) = extra_notify {
                cb();
            }
        });
        self.models.start_download(on_change)
    }

    pub fn start_gop_download(
        &self,
        extra_notify: Option<Arc<dyn Fn() + Send + Sync>>,
    ) -> ModelStatus {
        let tx = self.events_tx.clone();
        let models = Arc::clone(&self.models);
        let on_change: Arc<dyn Fn() + Send + Sync> = Arc::new(move || {
            let _ = tx.send(VoiceEvent::ModelStatus {
                status: models.status(),
            });
            if let Some(ref cb) = extra_notify {
                cb();
            }
        });
        self.models.start_gop_download(on_change)
    }

    pub fn start_mic_test(&self, device_preference: String) -> Result<String, String> {
        self.stop_mic_test();
        self.stop_session(None);

        let tx = self.events_tx.clone();
        let last_emit = Arc::new(Mutex::new(Instant::now() - Duration::from_secs(1)));
        let device_name_holder = Arc::new(Mutex::new(String::new()));
        let dev_name_cb = Arc::clone(&device_name_holder);

        let handle = start_capture(device_preference, move |_samples, level| {
            if let Ok(mut last) = last_emit.lock() {
                if last.elapsed() >= Duration::from_millis(75) {
                    *last = Instant::now();
                    let name = dev_name_cb.lock().map(|g| g.clone()).unwrap_or_default();
                    let _ = tx.send(VoiceEvent::MicTestLevel {
                        device_name: name,
                        level,
                    });
                }
            }
        })?;

        let name = handle.device_name().to_string();
        if let Ok(mut g) = device_name_holder.lock() {
            *g = name.clone();
        }
        *self.mic_test.lock().unwrap() = Some(handle);
        Ok(name)
    }

    pub fn stop_mic_test(&self) {
        if let Ok(mut guard) = self.mic_test.lock() {
            if let Some(mut handle) = guard.take() {
                handle.stop();
            }
        }
    }

    pub fn stop_session(&self, only_challenge_id: Option<&str>) {
        let removed = {
            let Ok(mut guard) = self.active_session.lock() else {
                return;
            };
            let should_stop = match (guard.as_ref(), only_challenge_id) {
                (Some(sess), Some(cid)) => sess.challenge_id == cid,
                (Some(_), None) => true,
                (None, _) => false,
            };
            if should_stop {
                guard.take()
            } else {
                None
            }
        };

        if let Some(mut sess) = removed {
            let cid = sess.challenge_id.clone();
            sess.stop();
            let _ = self.events_tx.send(VoiceEvent::SessionStopped {
                challenge_id: cid,
                reason: "stopped".into(),
            });
        }
    }

    fn get_or_load_g2p(&self) -> Result<Arc<NeuralG2p>, String> {
        let (json_p, onnx_p) = resolve_g2p_paths().ok_or_else(|| {
            "Neural G2P pronunciation model is not downloaded yet. Click 'Download Voice Models' to enable dynamic Read-Aloud."
                .to_string()
        })?;

        let mut cache = self.g2p_cache.lock().unwrap();
        if let Some((ref g2p, ref mut last)) = *cache {
            *last = Instant::now();
            return Ok(Arc::clone(g2p));
        }
        let loaded = Arc::new(NeuralG2p::load(&json_p, &onnx_p)?);
        *cache = Some((Arc::clone(&loaded), Instant::now()));
        Ok(loaded)
    }

    /// Starts a live 2-layer Read-Aloud session:
    /// - Layer 1: Streaming Zipformer ASR + OpenPhonemizer Neural G2P + Boundary-Free PanPhon IPA Alignment
    /// - Layer 2 (when downloaded): Non-blocking Wav2Vec2 eSpeak-IPA CTC GOP acoustic rescue directly on
    ///   the buffered raw microphone audio for any word Layer 1 marks Missed!
    pub fn start_reading_session(
        &self,
        challenge_id: String,
        passage_text: String,
        duration_minutes: u32,
        required_accuracy_percent: u32,
        device_preference: String,
        on_auto_unlock: AutoUnlockCallback,
    ) -> Result<(String, AlignmentProgress), String> {
        let model_paths = resolve_model_paths().ok_or_else(|| {
            "English speech model is not downloaded yet. Click 'Download Voice Models' to enable Read-Aloud."
                .to_string()
        })?;
        let g2p = self.get_or_load_g2p()?;

        self.stop_mic_test();
        self.stop_session(None);

        {
            let mut cache = self.engine_cache.lock().unwrap();
            if cache.is_none() {
                let engine = StreamingSttEngine::load(&model_paths)?;
                *cache = Some(engine);
            }
        }

        let aligner = IpaStreamAligner::new(&passage_text, required_accuracy_percent, g2p);
        let initial_progress = aligner.current_progress();

        let (audio_tx, audio_rx) = mpsc::sync_channel::<(Vec<f32>, f32)>(64);
        let capture = start_capture(device_preference, move |samples, level| {
            let _ = audio_tx.try_send((samples.to_vec(), level));
        })?;
        let device_name = capture.device_name().to_string();

        let stop_flag = Arc::new(AtomicBool::new(false));
        let worker_stop = Arc::clone(&stop_flag);
        let engine_cache = Arc::clone(&self.engine_cache);
        let gop_cache = Arc::clone(&self.gop_cache);
        let events_tx = self.events_tx.clone();
        let cid_for_worker = challenge_id.clone();
        let dev_name_for_worker = device_name.clone();

        let _ = events_tx.send(VoiceEvent::SessionStarted {
            challenge_id: challenge_id.clone(),
            device_name: device_name.clone(),
            progress: initial_progress.clone(),
        });

        let worker = std::thread::Builder::new()
            .name("typetoll-voice-stt-worker".into())
            .spawn(move || {
                let mut capture_handle = capture;
                let mut aligner = aligner;
                let mut ring = AudioRingBuffer::new(25);

                // Spawn async Layer 2 Wav2Vec2 CTC GOP rescue helper if acoustic verifier is installed
                let gop_paths = resolve_gop_paths();
                let (gop_job_tx, gop_res_rx, gop_thread) = if let Some((vocab_p, onnx_p)) = gop_paths
                {
                    let (jtx, jrx) = mpsc::sync_channel::<GopRescueJob>(16);
                    let (rtx, rrx) = mpsc::channel::<usize>();
                    let gop_cache_bg = Arc::clone(&gop_cache);
                    let gop_stop = Arc::clone(&worker_stop);
                    let th = std::thread::Builder::new()
                        .name("typetoll-voice-gop-rescue".into())
                        .spawn(move || {
                            while let Ok(job) = jrx.recv() {
                                if gop_stop.load(Ordering::Relaxed) {
                                    break;
                                }
                                // Lazy-load Wav2Vec2 INT8 only when a word actually needs acoustic verification!
                                let verifier = {
                                    let mut guard = match gop_cache_bg.lock() {
                                        Ok(g) => g,
                                        Err(_) => break,
                                    };
                                    if guard.is_none() {
                                        match Wav2Vec2GopVerifier::load(&vocab_p, &onnx_p) {
                                            Ok(v) => *guard = Some(Arc::new(v)),
                                            Err(e) => {
                                                tracing::warn!("Could not load Wav2Vec2 GOP verifier: {}", e);
                                                break;
                                            }
                                        }
                                    }
                                    guard.as_ref().map(Arc::clone)
                                };
                                let Some(verifier) = verifier else {
                                    break;
                                };
                                match verifier.verify_word_in_audio(&job.audio_slice, &job.ipa_variants) {
                                    Ok(res) => {
                                        tracing::info!(
                                            "GOP acoustic check word #{}: {:.2} nats (passed={}, target='{}', raw_ipa='{}')",
                                            job.word_idx,
                                            res.best_gop_nats,
                                            res.passed,
                                            res.matched_variant,
                                            res.decoded_raw_ipa
                                        );
                                        if res.passed {
                                            let _ = rtx.send(job.word_idx);
                                        }
                                    }
                                    Err(e) => {
                                        tracing::debug!("GOP check skipped for word #{}: {}", job.word_idx, e);
                                    }
                                }
                            }
                        })
                        .ok();
                    (Some(jtx), Some(rrx), th)
                } else {
                    (None, None, None)
                };

                let mut gop_checked_words: HashSet<usize> = HashSet::new();

                let mut engine_guard = match engine_cache.lock() {
                    Ok(g) => g,
                    Err(_) => {
                        capture_handle.stop();
                        return;
                    }
                };

                let Some(ref mut engine) = *engine_guard else {
                    capture_handle.stop();
                    let _ = events_tx.send(VoiceEvent::Error {
                        challenge_id: Some(cid_for_worker),
                        message: "Speech engine unavailable.".into(),
                    });
                    return;
                };

                let stream = engine.create_stream("");
                let mut last_text = String::new();
                let mut last_emit = Instant::now() - Duration::from_secs(1);
                let mut completed = false;

                let dispatch_unlock = |prog: AlignmentProgress,
                                       cap: &mut CaptureHandle,
                                       ev_tx: &broadcast::Sender<VoiceEvent>| {
                    cap.stop();
                    match on_auto_unlock(&cid_for_worker, duration_minutes) {
                        Ok((added_minutes, remaining_seconds)) => {
                            let _ = ev_tx.send(VoiceEvent::AutoUnlocked {
                                challenge_id: cid_for_worker.clone(),
                                added_minutes,
                                remaining_seconds,
                                progress: prog,
                            });
                        }
                        Err(err) => {
                            let _ = ev_tx.send(VoiceEvent::Error {
                                challenge_id: Some(cid_for_worker.clone()),
                                message: err,
                            });
                        }
                    }
                };

                while !worker_stop.load(Ordering::Relaxed) {
                    // Drain any completed Layer 2 acoustic GOP rescues first
                    if let Some(ref rrx) = gop_res_rx {
                        while let Ok(rescued_idx) = rrx.try_recv() {
                            let prog = aligner.mark_gop_rescued(rescued_idx);
                            if prog.passed {
                                completed = true;
                                dispatch_unlock(prog, &mut capture_handle, &events_tx);
                                break;
                            }
                            let _ = events_tx.send(VoiceEvent::Progress {
                                challenge_id: cid_for_worker.clone(),
                                level: 0.0,
                                progress: prog,
                            });
                        }
                        if completed {
                            break;
                        }
                    }

                    match audio_rx.recv_timeout(Duration::from_millis(60)) {
                        Ok((samples, level)) => {
                            ring.push(&samples);
                            let (text, is_endpoint) = engine.feed_and_decode(&stream, &samples);

                            let text_changed = !text.is_empty() && text != last_text;
                            if text_changed || is_endpoint {
                                if is_endpoint {
                                    last_text.clear();
                                } else {
                                    last_text = text.clone();
                                }

                                let prog = aligner.update_transcript(
                                    &text,
                                    is_endpoint,
                                    ring.total_samples(),
                                );

                                if prog.passed {
                                    completed = true;
                                    dispatch_unlock(prog, &mut capture_handle, &events_tx);
                                    break;
                                }

                                // Queue any newly Missed words for async Layer 2 Wav2Vec2 acoustic GOP verification!
                                if let Some(ref jtx) = gop_job_tx {
                                    for cand in aligner.missed_candidates(&gop_checked_words) {
                                        // Wait ~0.6s after word was crossed so the full spoken word is in the ring buffer
                                        if ring.total_samples() >= cand.crossed_at_sample + 9_600 {
                                            let slice_start =
                                                cand.crossed_at_sample.saturating_sub(32_000); // 2.0s before
                                            let slice_end = cand.crossed_at_sample + 12_800; // 0.8s after
                                            let audio_slice = ring.slice(slice_start, slice_end);
                                            if audio_slice.len() >= 3_200 {
                                                gop_checked_words.insert(cand.word_idx);
                                                let _ = jtx.try_send(GopRescueJob {
                                                    word_idx: cand.word_idx,
                                                    ipa_variants: cand.ipa_variants,
                                                    audio_slice,
                                                });
                                            }
                                        }
                                    }
                                }

                                last_emit = Instant::now();
                                let _ = events_tx.send(VoiceEvent::Progress {
                                    challenge_id: cid_for_worker.clone(),
                                    level,
                                    progress: prog,
                                });
                            } else if last_emit.elapsed() >= Duration::from_millis(90) {
                                last_emit = Instant::now();
                                let prog = aligner.current_progress();
                                let _ = events_tx.send(VoiceEvent::Progress {
                                    challenge_id: cid_for_worker.clone(),
                                    level,
                                    progress: prog,
                                });
                            }
                        }
                        Err(mpsc::RecvTimeoutError::Timeout) => {
                            // Also flush any missed candidates whose 0.6s post-cross buffer window has elapsed
                            if let Some(ref jtx) = gop_job_tx {
                                for cand in aligner.missed_candidates(&gop_checked_words) {
                                    let slice_start = cand.crossed_at_sample.saturating_sub(32_000);
                                    let slice_end = ring.total_samples();
                                    let audio_slice = ring.slice(slice_start, slice_end);
                                    if audio_slice.len() >= 3_200 {
                                        gop_checked_words.insert(cand.word_idx);
                                        let _ = jtx.try_send(GopRescueJob {
                                            word_idx: cand.word_idx,
                                            ipa_variants: cand.ipa_variants,
                                            audio_slice,
                                        });
                                    }
                                }
                            }
                            if last_emit.elapsed() >= Duration::from_millis(140) {
                                last_emit = Instant::now();
                                let prog = aligner.current_progress();
                                let _ = events_tx.send(VoiceEvent::Progress {
                                    challenge_id: cid_for_worker.clone(),
                                    level: 0.0,
                                    progress: prog,
                                });
                            }
                        }
                        Err(mpsc::RecvTimeoutError::Disconnected) => break,
                    }
                }

                drop(gop_job_tx);
                capture_handle.stop();
                if let Some(th) = gop_thread {
                    let _ = th.join();
                }
                tracing::info!(
                    "Voice reading session ended (device='{}', completed={})",
                    dev_name_for_worker,
                    completed
                );
            })
            .map_err(|e| format!("Failed starting voice recognition worker: {}", e))?;

        *self.active_session.lock().unwrap() = Some(ActiveVoiceSession {
            challenge_id,
            device_name: device_name.clone(),
            stop_flag,
            worker: Some(worker),
        });

        Ok((device_name, initial_progress))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn end_to_end_live_mic_and_stt_session_starts_and_stops_cleanly() {
        let mgr = VoiceManager::new();
        let snap = mgr.status_snapshot();
        if !snap.model.ready || snap.devices.is_empty() {
            return;
        }
        let on_unlock: AutoUnlockCallback = Arc::new(|_cid, mins| Ok((mins, Some(300))));
        let (dev_name, prog) = mgr
            .start_reading_session(
                "test-cid".into(),
                "Amazon EC2 and S3 work seamlessly with dynamic phonemes.".into(),
                5,
                85,
                "auto".into(),
                on_unlock,
            )
            .expect("live voice reading session should start cleanly");
        assert!(!dev_name.is_empty());
        assert_eq!(prog.total_words, 9);
        std::thread::sleep(Duration::from_millis(400));
        mgr.stop_session(Some("test-cid"));
    }
}
