use std::time::{Duration, Instant};

use sherpa_onnx::{OnlineRecognizer, OnlineRecognizerConfig, OnlineStream};

use crate::voice::models::ModelPaths;

/// Wrapper around Sherpa-ONNX streaming English Zipformer transducer.
/// Loaded lazily on demand and dropped after idle timeout so background RAM stays minimal.
pub struct StreamingSttEngine {
    recognizer: OnlineRecognizer,
    use_hotwords: bool,
    last_used: Instant,
}

impl StreamingSttEngine {
    pub fn load(paths: &ModelPaths) -> Result<Self, String> {
        let mut config = OnlineRecognizerConfig::default();
        config.model_config.transducer.encoder =
            Some(paths.encoder.to_string_lossy().to_string());
        config.model_config.transducer.decoder =
            Some(paths.decoder.to_string_lossy().to_string());
        config.model_config.transducer.joiner =
            Some(paths.joiner.to_string_lossy().to_string());
        config.model_config.tokens = Some(paths.tokens.to_string_lossy().to_string());
        config.model_config.num_threads = 2;
        config.model_config.provider = Some("cpu".into());
        config.model_config.debug = false;

        config.feat_config.sample_rate = 16_000;
        config.feat_config.feature_dim = 80;

        // Enable endpoint detection so pauses reset stream state cleanly
        config.enable_endpoint = true;
        config.rule1_min_trailing_silence = 2.4;
        config.rule2_min_trailing_silence = 1.0;
        config.rule3_min_utterance_length = 20.0;

        // Only enable BPE hotword biasing if a plain-text `bpe.vocab` file is present
        // (NEVER pass binary `bpe.model` into `bpe_vocab`, as sherpa-onnx expects text `<token> <score>` lines).
        let bpe_vocab_path = paths.tokens.parent().map(|d| d.join("bpe.vocab"));
        let has_bpe_vocab = bpe_vocab_path.as_ref().map(|p| p.is_file()).unwrap_or(false);

        if has_bpe_vocab {
            config.decoding_method = Some("modified_beam_search".into());
            config.max_active_paths = 4;
            config.hotwords_score = 1.5;
            config.model_config.modeling_unit = Some("bpe".into());
            config.model_config.bpe_vocab =
                bpe_vocab_path.map(|p| p.to_string_lossy().to_string());
            if let Some(recognizer) = OnlineRecognizer::create(&config) {
                tracing::info!(
                    "Loaded Sherpa-ONNX streaming Zipformer (modified_beam_search + bpe.vocab hotwords)"
                );
                return Ok(Self {
                    recognizer,
                    use_hotwords: true,
                    last_used: Instant::now(),
                });
            }
            tracing::warn!("modified_beam_search with bpe.vocab failed; falling back to greedy_search");
        }

        // Fast, reliable streaming Zipformer decoding (paired with our full CMUdict/phonetic aligner)
        config.decoding_method = Some("greedy_search".into());
        config.model_config.modeling_unit = None;
        config.model_config.bpe_vocab = None;
        let recognizer = OnlineRecognizer::create(&config).ok_or_else(|| {
            "Failed to initialize local Sherpa-ONNX speech recognizer. Try re-downloading the voice model."
                .to_string()
        })?;

        tracing::info!("Loaded Sherpa-ONNX streaming Zipformer (greedy_search)");
        Ok(Self {
            recognizer,
            use_hotwords: false,
            last_used: Instant::now(),
        })
    }

    pub fn create_stream(&mut self, hotwords: &str) -> OnlineStream {
        self.last_used = Instant::now();
        if self.use_hotwords && !hotwords.trim().is_empty() {
            // Convert newline-separated hotwords to slash-separated format for create_stream_with_hotwords
            let formatted = hotwords
                .lines()
                .map(str::trim)
                .filter(|l| !l.is_empty())
                .collect::<Vec<_>>()
                .join("/");
            if !formatted.is_empty() {
                return self.recognizer.create_stream_with_hotwords(&formatted);
            }
        }
        self.recognizer.create_stream()
    }

    /// Feeds a 16 kHz mono chunk, decodes available frames, and returns `(text, is_endpoint)`.
    pub fn feed_and_decode(&mut self, stream: &OnlineStream, samples_16k: &[f32]) -> (String, bool) {
        self.last_used = Instant::now();
        stream.accept_waveform(16_000, samples_16k);
        while self.recognizer.is_ready(stream) {
            self.recognizer.decode(stream);
        }
        let text = self
            .recognizer
            .get_result(stream)
            .map(|r| r.text.trim().to_string())
            .unwrap_or_default();
        let endpoint = self.recognizer.is_endpoint(stream);
        if endpoint {
            self.recognizer.reset(stream);
        }
        (text, endpoint)
    }

    pub fn is_idle_for(&self, dur: Duration) -> bool {
        self.last_used.elapsed() >= dur
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::voice::models::resolve_model_paths;

    #[test]
    fn loads_downloaded_model_and_decodes_audio_without_crashing() {
        let Some(paths) = resolve_model_paths() else {
            // Model not downloaded in this environment; skip gracefully
            return;
        };
        let mut engine = StreamingSttEngine::load(&paths)
            .expect("StreamingSttEngine must load downloaded model cleanly");
        let stream = engine.create_stream("FOCUS\nDELIBERATELY");
        // Feed 1.5 seconds of 16 kHz audio chunks (mimicking live WASAPI chunks)
        let chunk = vec![0.0f32; 1600];
        for _ in 0..15 {
            let (_text, _endpoint) = engine.feed_and_decode(&stream, &chunk);
        }
    }
}
