use std::collections::HashMap;
use std::fs;
use std::path::Path;
use std::sync::Mutex;
use std::time::{Duration, Instant};

use ort::session::Session;
use ort::value::Tensor;

use crate::voice::ipa_aligner::{ipa_to_segments, panphon_distance, IpaSeg};
use crate::voice::ort_bridge::ort_environment;

/// Minimum average Peak-CTC GOP (in nats, <= 0.0; 0.0 = perfect) required to acoustically
/// rescue a word directly from raw microphone audio.
/// Empirically calibrated against real spoken clips: true matches score ~0.00 to -0.75 nats,
/// while unrelated speech with intervening-phoneme penalty scores < -3.0 nats.
pub const GOP_RESCUE_THRESHOLD_NATS: f32 = -1.05;

/// Maximum frames (20 ms/frame) allowed between consecutive phonemes inside a single spoken word.
const MAX_INTER_PHONEME_GAP_FRAMES: usize = 16; // 320 ms
/// Penalty per distinct unrelated non-blank phoneme emitted between two adjacent target phonemes.
const INTERVENING_PHONEME_PENALTY_NATS: f32 = -1.15;

#[derive(Debug, Clone)]
pub struct GopScoreResult {
    pub best_gop_nats: f32,
    pub passed: bool,
    pub decoded_raw_ipa: String,
    pub matched_variant: String,
}

/// Direct Acoustic Phoneme-CTC Forced Alignment & Goodness of Pronunciation (GOP) Verifier.
/// Runs `wav2vec2-lv-60-espeak-cv-ft` INT8 ONNX on raw 16 kHz microphone audio clips to
/// verify expected eSpeak IPA phonemes directly from acoustic frame posteriors — completely
/// independent of word-level ASR spelling.
pub struct Wav2Vec2GopVerifier {
    session: Mutex<Session>,
    input_name: String,
    vocab: HashMap<String, usize>,
    id_to_token: Vec<String>,
    pad_id: usize,
    /// For every vocabulary token ID, precomputed PanPhon articulatory neighbors `(vocab_id, penalty_nats)`.
    neighbors: Vec<Vec<(usize, f32)>>,
    last_used: Mutex<Instant>,
}

impl Wav2Vec2GopVerifier {
    pub fn load(vocab_path: &Path, onnx_path: &Path) -> Result<Self, String> {
        let env = ort_environment()?;

        let raw_vocab = fs::read_to_string(vocab_path)
            .map_err(|e| format!("Failed reading Wav2Vec2 vocab.json: {}", e))?;
        let vocab: HashMap<String, usize> = serde_json::from_str(&raw_vocab)
            .map_err(|e| format!("Failed parsing Wav2Vec2 vocab.json: {}", e))?;

        let max_id = vocab.values().copied().max().unwrap_or(0);
        let mut id_to_token = vec![String::new(); max_id + 1];
        for (tok, &id) in &vocab {
            if id < id_to_token.len() {
                id_to_token[id] = tok.clone();
            }
        }
        let pad_id = vocab.get("<pad>").copied().unwrap_or(0);

        // Precompute PanPhon articulatory segments for single-segment IPA vocab entries
        let mut id_segs: Vec<Option<IpaSeg>> = vec![None; id_to_token.len()];
        for (id, tok) in id_to_token.iter().enumerate() {
            if tok.is_empty() || tok.starts_with('<') {
                continue;
            }
            let segs = ipa_to_segments(tok);
            if segs.len() == 1 {
                id_segs[id] = Some(segs.into_iter().next().unwrap());
            }
        }

        let mut neighbors: Vec<Vec<(usize, f32)>> = vec![Vec::new(); id_to_token.len()];
        for i in 0..id_to_token.len() {
            neighbors[i].push((i, 0.0));
            let Some(ref seg_i) = id_segs[i] else {
                continue;
            };
            for j in 0..id_to_token.len() {
                if i == j {
                    continue;
                }
                let Some(ref seg_j) = id_segs[j] else {
                    continue;
                };
                // Never cross vowel/consonant boundary
                if !seg_i.vec.is_empty()
                    && !seg_j.vec.is_empty()
                    && seg_i.vec[0] != seg_j.vec[0]
                {
                    continue;
                }
                let d = panphon_distance(seg_i, seg_j);
                if d <= 0.085 {
                    neighbors[i].push((j, d * 10.0));
                }
            }
        }

        let session = Session::builder(env)
            .map_err(|e| format!("Failed creating Wav2Vec2 ORT session builder: {}", e))?
            .with_intra_threads(4)
            .map_err(|e| format!("Failed setting Wav2Vec2 ORT threads: {}", e))?
            .commit_from_file(onnx_path)
            .map_err(|e| format!("Failed loading Wav2Vec2 INT8 ONNX model: {}", e))?;

        let input_name = session
            .inputs()
            .first()
            .map(|i| i.name().to_string())
            .unwrap_or_else(|| "audio".to_string());

        tracing::info!(
            "Loaded Wav2Vec2 eSpeak-IPA CTC GOP verifier ({} vocab tokens, input='{}')",
            vocab.len(),
            input_name
        );

        Ok(Self {
            session: Mutex::new(session),
            input_name,
            vocab,
            id_to_token,
            pad_id,
            neighbors,
            last_used: Mutex::new(Instant::now()),
        })
    }

    pub fn is_idle_for(&self, dur: Duration) -> bool {
        self.last_used
            .lock()
            .map(|t| t.elapsed() >= dur)
            .unwrap_or(false)
    }

    /// Greedily tokenizes an eSpeak IPA string into `vocab.json` token IDs (longest match first).
    pub fn tokenize_ipa(&self, ipa: &str) -> Vec<usize> {
        let cleaned: String = ipa
            .chars()
            .filter(|&c| !matches!(c, 'ˈ' | 'ˌ' | ' ' | '\u{0361}'))
            .map(|c| match c {
                'g' => 'ɡ',
                other => other,
            })
            .collect();
        let chars: Vec<char> = cleaned.chars().collect();
        let mut ids = Vec::new();
        let mut i = 0;

        while i < chars.len() {
            let mut matched = false;
            let max_len = (chars.len() - i).min(4);
            for len in (1..=max_len).rev() {
                let sub: String = chars[i..i + len].iter().collect();
                if let Some(&id) = self.vocab.get(&sub) {
                    if id != self.pad_id {
                        ids.push(id);
                    }
                    i += len;
                    matched = true;
                    break;
                }
            }
            if !matched {
                // Skip length marker or unmapped diacritic cleanly
                i += 1;
            }
        }
        ids
    }

    /// Runs Wav2Vec2 INT8 inference on a 16 kHz mono audio slice and scores all expected
    /// eSpeak IPA variants via Subsequence Peak-CTC Goodness of Pronunciation (GOP).
    pub fn verify_word_in_audio(
        &self,
        samples_16k: &[f32],
        ipa_variants: &[String],
    ) -> Result<GopScoreResult, String> {
        if samples_16k.len() < 1600 {
            return Err("Audio slice too short for acoustic verification".into());
        }
        if let Ok(mut t) = self.last_used.lock() {
            *t = Instant::now();
        }

        // Guard against near-silent clips so flat noise never scores artificially high
        let rms = (samples_16k
            .iter()
            .map(|&s| (s as f64) * (s as f64))
            .sum::<f64>()
            / samples_16k.len() as f64)
            .sqrt() as f32;
        if rms < 0.002 {
            return Ok(GopScoreResult {
                best_gop_nats: -20.0,
                passed: false,
                decoded_raw_ipa: String::new(),
                matched_variant: String::new(),
            });
        }

        let n_samples = samples_16k.len();
        let input_tensor = Tensor::from_array(([1usize, n_samples], samples_16k.to_vec()))
            .map_err(|e| format!("Failed creating Wav2Vec2 input tensor: {}", e))?;

        let (frames, vocab_size, logits_flat) = {
            let mut session = self
                .session
                .lock()
                .map_err(|_| "Wav2Vec2 session lock poisoned".to_string())?;
            let outputs = session
                .run(ort::inputs![self.input_name.as_str() => input_tensor])
                .map_err(|e| format!("Wav2Vec2 ONNX inference failed: {}", e))?;

            let (shape, data) = outputs[0]
                .try_extract_tensor::<f32>()
                .map_err(|e| format!("Failed extracting Wav2Vec2 logits: {}", e))?;

            if shape.len() != 3 {
                return Err(format!("Unexpected Wav2Vec2 output shape: {:?}", shape));
            }
            (shape[1] as usize, shape[2] as usize, data.to_vec())
        };

        if frames == 0 || vocab_size == 0 {
            return Ok(GopScoreResult {
                best_gop_nats: -20.0,
                passed: false,
                decoded_raw_ipa: String::new(),
                matched_variant: String::new(),
            });
        }

        // Convert frame logits to log-softmax probabilities + record max log-prob per frame
        // and greedy argmax raw IPA string for debugging/diagnostics.
        let mut log_probs = vec![0.0f32; frames * vocab_size];
        let mut frame_max_lp = vec![0.0f32; frames];
        let mut frame_top_id = vec![self.pad_id; frames];
        let mut decoded_raw_ipa = String::new();
        let mut prev_arg = self.pad_id;

        for t in 0..frames {
            let off = t * vocab_size;
            let row = &logits_flat[off..off + vocab_size];
            let mut max_logit = f32::NEG_INFINITY;
            let mut best_id = 0usize;
            for (v, &val) in row.iter().enumerate() {
                if val > max_logit {
                    max_logit = val;
                    best_id = v;
                }
            }
            let mut sum_exp = 0.0f64;
            for &val in row {
                sum_exp += ((val - max_logit) as f64).exp();
            }
            let lse = max_logit + (sum_exp.ln() as f32);
            let mut max_lp = f32::NEG_INFINITY;
            for v in 0..vocab_size {
                let lp = row[v] - lse;
                log_probs[off + v] = lp;
                if lp > max_lp {
                    max_lp = lp;
                }
            }
            frame_max_lp[t] = max_lp;
            frame_top_id[t] = best_id;

            if best_id != self.pad_id && best_id != prev_arg {
                if let Some(tok) = self.id_to_token.get(best_id) {
                    if !tok.starts_with('<') {
                        decoded_raw_ipa.push_str(tok);
                    }
                }
            }
            prev_arg = best_id;
        }

        let mut best_gop = f32::NEG_INFINITY;
        let mut matched_variant = String::new();

        for var in ipa_variants {
            let token_ids = self.tokenize_ipa(var);
            if token_ids.is_empty() || token_ids.len() > frames {
                continue;
            }
            let gop = self.subsequence_peak_ctc_gop(
                &log_probs,
                &frame_max_lp,
                &frame_top_id,
                frames,
                vocab_size,
                &token_ids,
            );
            if gop > best_gop {
                best_gop = gop;
                matched_variant = var.clone();
            }
        }

        if !best_gop.is_finite() {
            best_gop = -20.0;
        }

        Ok(GopScoreResult {
            best_gop_nats: best_gop,
            passed: best_gop >= GOP_RESCUE_THRESHOLD_NATS,
            decoded_raw_ipa,
            matched_variant,
        })
    }

    /// Subsequence Peak-CTC Goodness of Pronunciation Viterbi DP:
    /// Finds the optimal strictly monotonic emission frames `0 <= t_0 < t_1 < ... < t_{K-1} < T`
    /// with consecutive phonemes separated by at most `MAX_INTER_PHONEME_GAP_FRAMES` (360 ms),
    /// maximizing average articulatory-aware GOP `log P(q | t) - max_v log P(v | t) - penalty`.
    fn subsequence_peak_ctc_gop(
        &self,
        log_probs: &[f32],
        frame_max_lp: &[f32],
        frame_top_id: &[usize],
        frames: usize,
        vocab_size: usize,
        tokens: &[usize],
    ) -> f32 {
        let k_len = tokens.len();
        let neg_inf = f32::NEG_INFINITY / 2.0;

        let is_neighbor_of = |tok_id: usize, candidate_id: usize| -> bool {
            if tok_id == candidate_id {
                return true;
            }
            self.neighbors
                .get(tok_id)
                .map(|v| v.iter().any(|&(nid, _)| nid == candidate_id))
                .unwrap_or(false)
        };

        let frame_token_gop = |tok_id: usize, t: usize| -> f32 {
            let off = t * vocab_size;
            let max_lp = frame_max_lp[t];
            let mut best = neg_inf;
            if let Some(nbrs) = self.neighbors.get(tok_id) {
                for &(nid, pen) in nbrs {
                    if nid < vocab_size {
                        let cand = (log_probs[off + nid] - max_lp) - pen;
                        if cand > best {
                            best = cand;
                        }
                    }
                }
            } else if tok_id < vocab_size {
                best = log_probs[off + tok_id] - max_lp;
            }
            best
        };

        let mut prev = vec![neg_inf; frames];
        let mut curr = vec![neg_inf; frames];

        for t in 0..frames {
            prev[t] = frame_token_gop(tokens[0], t);
        }

        for k in 1..k_len {
            let prev_tok = tokens[k - 1];
            let tok = tokens[k];
            for val in &mut curr {
                *val = neg_inf;
            }
            for t in k..frames {
                let win_start = t.saturating_sub(MAX_INTER_PHONEME_GAP_FRAMES);
                let mut best_prev = neg_inf;
                // Count distinct unrelated non-blank phoneme spikes emitted between pt and t
                let mut stray_spikes = 0usize;
                let mut last_seen = self.pad_id;
                for pt in (win_start..t).rev() {
                    if pt + 1 < t {
                        let mid_id = frame_top_id[pt + 1];
                        if mid_id != self.pad_id
                            && mid_id != last_seen
                            && !is_neighbor_of(prev_tok, mid_id)
                            && !is_neighbor_of(tok, mid_id)
                        {
                            stray_spikes += 1;
                        }
                        last_seen = mid_id;
                    }
                    if prev[pt] > neg_inf * 0.5 {
                        let cand = prev[pt]
                            + (stray_spikes as f32) * INTERVENING_PHONEME_PENALTY_NATS;
                        if cand > best_prev {
                            best_prev = cand;
                        }
                    }
                }
                if best_prev > neg_inf * 0.5 {
                    curr[t] = best_prev + frame_token_gop(tok, t);
                }
            }
            std::mem::swap(&mut prev, &mut curr);
        }

        let best_sum = prev
            .iter()
            .copied()
            .fold(f32::NEG_INFINITY, f32::max);
        if !best_sum.is_finite() {
            return -20.0;
        }
        best_sum / (k_len as f32)
    }
}

/// Fixed-capacity rolling ring buffer of 16 kHz mono audio samples with absolute sample index
/// tracking, allowing Layer 2 GOP rescue to extract exact time slices around missed words.
pub struct AudioRingBuffer {
    buf: Vec<f32>,
    max_samples: usize,
    total_samples_written: u64,
}

impl AudioRingBuffer {
    pub fn new(seconds: usize) -> Self {
        let max_samples = seconds * 16_000;
        Self {
            buf: Vec::with_capacity(max_samples),
            max_samples,
            total_samples_written: 0,
        }
    }

    pub fn push(&mut self, samples: &[f32]) {
        self.total_samples_written += samples.len() as u64;
        if samples.len() >= self.max_samples {
            self.buf.clear();
            self.buf
                .extend_from_slice(&samples[samples.len() - self.max_samples..]);
            return;
        }
        let overflow = (self.buf.len() + samples.len()).saturating_sub(self.max_samples);
        if overflow > 0 {
            self.buf.drain(0..overflow);
        }
        self.buf.extend_from_slice(samples);
    }

    pub fn total_samples(&self) -> u64 {
        self.total_samples_written
    }

    /// Extracts audio samples in `[start_sample..end_sample]` (clamped to buffered history).
    pub fn slice(&self, start_sample: u64, end_sample: u64) -> Vec<f32> {
        let buf_end = self.total_samples_written;
        let buf_start = buf_end.saturating_sub(self.buf.len() as u64);
        let s = start_sample.max(buf_start).min(buf_end);
        let e = end_sample.max(s).min(buf_end);
        let rel_s = (s - buf_start) as usize;
        let rel_e = (e - buf_start) as usize;
        self.buf[rel_s..rel_e].to_vec()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::voice::g2p::NeuralG2p;
    use crate::voice::models::{resolve_g2p_paths, resolve_gop_paths};

    #[test]
    fn loads_wav2vec2_gop_model_and_rejects_silence() {
        let Some((vocab_p, onnx_p)) = resolve_gop_paths() else {
            return;
        };
        let verifier = Wav2Vec2GopVerifier::load(&vocab_p, &onnx_p)
            .expect("Wav2Vec2GopVerifier should load cleanly via shared ORT");
        let silence = vec![0.0f32; 16_000];
        let res = verifier
            .verify_word_in_audio(&silence, &["naɪt".into()])
            .unwrap();
        assert!(!res.passed);
    }

    #[cfg(target_os = "windows")]
    #[test]
    fn verifies_real_spoken_sapi_clips_for_ec2_s3_knight_and_rejects_banana() {
        let Some((vocab_p, onnx_p)) = resolve_gop_paths() else {
            return;
        };
        let Some((g2p_json, g2p_onnx)) = resolve_g2p_paths() else {
            return;
        };
        let g2p = NeuralG2p::load(&g2p_json, &g2p_onnx).unwrap();
        let verifier = Wav2Vec2GopVerifier::load(&vocab_p, &onnx_p).unwrap();

        fn synth_16k_wav(phrase: &str) -> Option<Vec<f32>> {
            let tmp = std::env::temp_dir().join(format!(
                "typetoll_test_{}.wav",
                phrase.replace(' ', "_")
            ));
            let script = format!(
                "Add-Type -AssemblyName System.Speech; \
                 $s = New-Object System.Speech.Synthesis.SpeechSynthesizer; \
                 $fmt = New-Object System.Speech.AudioFormat.SpeechAudioFormatInfo(16000, [System.Speech.AudioFormat.AudioBitsPerSample]::Sixteen, [System.Speech.AudioFormat.AudioChannel]::Mono); \
                 $s.SetOutputToWaveFile('{}', $fmt); \
                 $s.Speak('{}'); \
                 $s.Dispose()",
                tmp.to_string_lossy().replace('\'', "''"),
                phrase.replace('\'', "''")
            );
            let status = std::process::Command::new("powershell")
                .args(["-NoProfile", "-Command", &script])
                .status()
                .ok()?;
            if !status.success() {
                return None;
            }
            let bytes = fs::read(&tmp).ok()?;
            let _ = fs::remove_file(&tmp);
            // Skip standard 44-byte RIFF PCM WAV header
            if bytes.len() <= 44 {
                return None;
            }
            let samples: Vec<f32> = bytes[44..]
                .chunks_exact(2)
                .map(|c| i16::from_le_bytes([c[0], c[1]]) as f32 / 32768.0)
                .collect();
            Some(samples)
        }

        let Some(ec2_audio) = synth_16k_wav("Amazon E C 2") else {
            return;
        };
        let Some(s3_audio) = synth_16k_wav("Amazon S 3") else {
            return;
        };
        let Some(knight_audio) = synth_16k_wav("the knight rode at night") else {
            return;
        };
        let Some(banana_audio) = synth_16k_wav("banana elephant toaster") else {
            return;
        };

        let ec2_vars = g2p.phonemize_target_token("EC2");
        let s3_vars = g2p.phonemize_target_token("S3");
        let knight_vars = g2p.phonemize_target_token("knight");

        let r_ec2 = verifier.verify_word_in_audio(&ec2_audio, &ec2_vars).unwrap();
        let r_s3 = verifier.verify_word_in_audio(&s3_audio, &s3_vars).unwrap();
        let r_knight = verifier
            .verify_word_in_audio(&knight_audio, &knight_vars)
            .unwrap();
        let r_banana_vs_ec2 = verifier
            .verify_word_in_audio(&banana_audio, &ec2_vars)
            .unwrap();
        let r_banana_vs_s3 = verifier
            .verify_word_in_audio(&banana_audio, &s3_vars)
            .unwrap();
        let r_banana_vs_knight = verifier
            .verify_word_in_audio(&banana_audio, &knight_vars)
            .unwrap();

        println!(
            "REAL AUDIO GOP SCORES:\n  EC2 in 'Amazon E C 2':     {:.2} nats (passed={}, raw='{}')\n  S3  in 'Amazon S 3':       {:.2} nats (passed={}, raw='{}')\n  knight in 'the knight...': {:.2} nats (passed={}, raw='{}')\n  EC2 in 'banana...':        {:.2} nats (passed={}, raw='{}')\n  S3  in 'banana...':        {:.2} nats (passed={}, raw='{}')\n  knight in 'banana...':     {:.2} nats (passed={}, raw='{}')",
            r_ec2.best_gop_nats, r_ec2.passed, r_ec2.decoded_raw_ipa,
            r_s3.best_gop_nats, r_s3.passed, r_s3.decoded_raw_ipa,
            r_knight.best_gop_nats, r_knight.passed, r_knight.decoded_raw_ipa,
            r_banana_vs_ec2.best_gop_nats, r_banana_vs_ec2.passed, r_banana_vs_ec2.decoded_raw_ipa,
            r_banana_vs_s3.best_gop_nats, r_banana_vs_s3.passed, r_banana_vs_s3.decoded_raw_ipa,
            r_banana_vs_knight.best_gop_nats, r_banana_vs_knight.passed, r_banana_vs_knight.decoded_raw_ipa,
        );

        assert!(r_ec2.passed, "EC2 audio should pass EC2 GOP: {:?}", r_ec2);
        assert!(r_s3.passed, "S3 audio should pass S3 GOP: {:?}", r_s3);
        assert!(r_knight.passed, "knight audio should pass knight GOP: {:?}", r_knight);
        assert!(!r_banana_vs_ec2.passed, "banana audio must NOT pass EC2 GOP: {:?}", r_banana_vs_ec2);
        assert!(!r_banana_vs_s3.passed, "banana audio must NOT pass S3 GOP: {:?}", r_banana_vs_s3);
        assert!(!r_banana_vs_knight.passed, "banana audio must NOT pass knight GOP: {:?}", r_banana_vs_knight);
    }
}
