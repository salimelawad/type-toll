use std::fs::{self, File};
use std::io::{BufReader, Write};
use std::path::{Path, PathBuf};
use std::sync::{Arc, RwLock};

use bzip2_rs::DecoderReader;
use futures_util::StreamExt;
use serde::Serialize;
use tar::Archive;

pub const MODEL_ID: &str = "sherpa-onnx-streaming-zipformer-en-2023-06-26";
pub const MODEL_ARCHIVE_URL: &str = "https://github.com/k2-fsa/sherpa-onnx/releases/download/asr-models/sherpa-onnx-streaming-zipformer-en-2023-06-26.tar.bz2";

pub const ENCODER_FILE: &str = "encoder-epoch-99-avg-1-chunk-16-left-128.int8.onnx";
pub const DECODER_FILE: &str = "decoder-epoch-99-avg-1-chunk-16-left-128.onnx";
pub const JOINER_FILE: &str = "joiner-epoch-99-avg-1-chunk-16-left-128.int8.onnx";
pub const TOKENS_FILE: &str = "tokens.txt";

pub const G2P_DIR_NAME: &str = "openphonemizer-en-us";
pub const G2P_JSON_FILE: &str = "openphonemizer-en_us.json";
pub const G2P_ONNX_FILE: &str = "openphonemizer-en_us-fp16.onnx";
pub const G2P_JSON_URL: &str =
    "https://huggingface.co/nekwo/openphonemizer-en-us-onnx/resolve/main/openphonemizer-en_us.json";
pub const G2P_ONNX_URL: &str =
    "https://huggingface.co/nekwo/openphonemizer-en-us-onnx/resolve/main/openphonemizer-en_us-fp16.onnx";

pub const GOP_DIR_NAME: &str = "wav2vec2-espeak-int8";
pub const GOP_ONNX_FILE: &str = "phonemes_int8.onnx";
pub const GOP_VOCAB_FILE: &str = "vocab.json";
pub const GOP_ONNX_URL: &str =
    "https://huggingface.co/KXRM/wav2vec2-lv-60-espeak-cv-ft-onnx/resolve/main/phonemes_int8.onnx";
pub const GOP_VOCAB_URL: &str =
    "https://huggingface.co/KXRM/wav2vec2-lv-60-espeak-cv-ft-onnx/resolve/main/vocab.json";

#[derive(Debug, Clone)]
pub struct ModelPaths {
    pub encoder: PathBuf,
    pub decoder: PathBuf,
    pub joiner: PathBuf,
    pub tokens: PathBuf,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ModelStatus {
    /// Core voice engine ready (Streaming Zipformer ASR + OpenPhonemizer Neural G2P)
    pub ready: bool,
    pub downloading: bool,
    pub phase: String, // "missing" | "downloading" | "extracting" | "ready" | "error"
    pub downloaded_bytes: u64,
    pub total_bytes: Option<u64>,
    pub percent: f64,
    pub error: Option<String>,
    pub model_id: String,
    /// Layer 2 Direct Acoustic Verifier (Wav2Vec2 eSpeak-IPA CTC GOP)
    pub gop_ready: bool,
    pub gop_downloading: bool,
    pub gop_phase: String, // "missing" | "downloading" | "ready" | "error"
    pub gop_percent: f64,
    pub gop_error: Option<String>,
}

pub fn models_root_dir() -> PathBuf {
    let base = dirs::config_dir().unwrap_or_else(|| PathBuf::from("."));
    base.join("TypeToll").join("models")
}

pub fn model_dir() -> PathBuf {
    models_root_dir().join(MODEL_ID)
}

pub fn g2p_dir() -> PathBuf {
    models_root_dir().join(G2P_DIR_NAME)
}

pub fn gop_dir() -> PathBuf {
    models_root_dir().join(GOP_DIR_NAME)
}

pub fn resolve_model_paths() -> Option<ModelPaths> {
    let dir = model_dir();
    let encoder = dir.join(ENCODER_FILE);
    let decoder = dir.join(DECODER_FILE);
    let joiner = dir.join(JOINER_FILE);
    let tokens = dir.join(TOKENS_FILE);

    if encoder.is_file() && decoder.is_file() && joiner.is_file() && tokens.is_file() {
        Some(ModelPaths {
            encoder,
            decoder,
            joiner,
            tokens,
        })
    } else {
        None
    }
}

pub fn resolve_g2p_paths() -> Option<(PathBuf, PathBuf)> {
    let dir = g2p_dir();
    let json = dir.join(G2P_JSON_FILE);
    let onnx = dir.join(G2P_ONNX_FILE);
    if json.is_file() && onnx.is_file() {
        Some((json, onnx))
    } else {
        None
    }
}

pub fn resolve_gop_paths() -> Option<(PathBuf, PathBuf)> {
    let dir = gop_dir();
    let vocab = dir.join(GOP_VOCAB_FILE);
    let onnx = dir.join(GOP_ONNX_FILE);
    if vocab.is_file() && onnx.is_file() {
        Some((vocab, onnx))
    } else {
        None
    }
}

fn core_ready() -> bool {
    resolve_model_paths().is_some() && resolve_g2p_paths().is_some()
}

pub struct ModelManager {
    status: RwLock<ModelStatus>,
}

impl ModelManager {
    pub fn new() -> Self {
        let ready = core_ready();
        let gop_ready = resolve_gop_paths().is_some();
        Self {
            status: RwLock::new(ModelStatus {
                ready,
                downloading: false,
                phase: if ready { "ready" } else { "missing" }.into(),
                downloaded_bytes: 0,
                total_bytes: None,
                percent: if ready { 100.0 } else { 0.0 },
                error: None,
                model_id: MODEL_ID.into(),
                gop_ready,
                gop_downloading: false,
                gop_phase: if gop_ready { "ready" } else { "missing" }.into(),
                gop_percent: if gop_ready { 100.0 } else { 0.0 },
                gop_error: None,
            }),
        }
    }

    pub fn status(&self) -> ModelStatus {
        let mut st = self.status.read().unwrap().clone();
        if !st.downloading {
            let ready = core_ready();
            st.ready = ready;
            if ready {
                st.phase = "ready".into();
                st.percent = 100.0;
                st.error = None;
            } else if st.phase == "ready" {
                st.phase = "missing".into();
                st.percent = 0.0;
            }
        }
        if !st.gop_downloading {
            let gop_ready = resolve_gop_paths().is_some();
            st.gop_ready = gop_ready;
            if gop_ready {
                st.gop_phase = "ready".into();
                st.gop_percent = 100.0;
                st.gop_error = None;
            } else if st.gop_phase == "ready" {
                st.gop_phase = "missing".into();
                st.gop_percent = 0.0;
            }
        }
        st
    }

    /// Downloads the Core Voice Bundle (Streaming Zipformer ASR + OpenPhonemizer Neural G2P).
    pub fn start_download(self: &Arc<Self>, on_change: Arc<dyn Fn() + Send + Sync>) -> ModelStatus {
        if core_ready() {
            let mut guard = self.status.write().unwrap();
            guard.ready = true;
            guard.downloading = false;
            guard.phase = "ready".into();
            guard.percent = 100.0;
            guard.error = None;
            return guard.clone();
        }

        {
            let mut guard = self.status.write().unwrap();
            if guard.downloading {
                return guard.clone();
            }
            guard.downloading = true;
            guard.phase = "downloading".into();
            guard.downloaded_bytes = 0;
            guard.total_bytes = None;
            guard.percent = 0.0;
            guard.error = None;
        }
        on_change();

        let mgr = Arc::clone(self);
        let task = async move {
            let res = mgr.download_core_bundle(Arc::clone(&on_change)).await;
            {
                let mut guard = mgr.status.write().unwrap();
                guard.downloading = false;
                match res {
                    Ok(()) => {
                        guard.ready = true;
                        guard.phase = "ready".into();
                        guard.percent = 100.0;
                        guard.error = None;
                        tracing::info!("Core voice bundle (ASR + Neural G2P) downloaded and ready");
                    }
                    Err(err) => {
                        guard.ready = false;
                        guard.phase = "error".into();
                        guard.error = Some(err.clone());
                        tracing::error!("Failed to download core voice bundle: {}", err);
                    }
                }
            }
            on_change();
        };

        spawn_async(task);
        self.status()
    }

    /// Downloads Layer 2: Direct Acoustic Verifier (Wav2Vec2 eSpeak-IPA INT8 ONNX, ~339 MB).
    pub fn start_gop_download(
        self: &Arc<Self>,
        on_change: Arc<dyn Fn() + Send + Sync>,
    ) -> ModelStatus {
        if resolve_gop_paths().is_some() {
            let mut guard = self.status.write().unwrap();
            guard.gop_ready = true;
            guard.gop_downloading = false;
            guard.gop_phase = "ready".into();
            guard.gop_percent = 100.0;
            guard.gop_error = None;
            return guard.clone();
        }

        {
            let mut guard = self.status.write().unwrap();
            if guard.gop_downloading {
                return guard.clone();
            }
            guard.gop_downloading = true;
            guard.gop_phase = "downloading".into();
            guard.gop_percent = 0.0;
            guard.gop_error = None;
        }
        on_change();

        let mgr = Arc::clone(self);
        let task = async move {
            let res = mgr.download_gop_model(Arc::clone(&on_change)).await;
            {
                let mut guard = mgr.status.write().unwrap();
                guard.gop_downloading = false;
                match res {
                    Ok(()) => {
                        guard.gop_ready = true;
                        guard.gop_phase = "ready".into();
                        guard.gop_percent = 100.0;
                        guard.gop_error = None;
                        tracing::info!("Direct Acoustic Verifier (Wav2Vec2 eSpeak INT8) ready");
                    }
                    Err(err) => {
                        guard.gop_ready = false;
                        guard.gop_phase = "error".into();
                        guard.gop_error = Some(err.clone());
                        tracing::error!("Failed to download Wav2Vec2 acoustic verifier: {}", err);
                    }
                }
            }
            on_change();
        };

        spawn_async(task);
        self.status()
    }

    async fn download_core_bundle(
        &self,
        on_change: Arc<dyn Fn() + Send + Sync>,
    ) -> Result<(), String> {
        let client = reqwest::Client::builder()
            .user_agent("TypeToll/0.1")
            .build()
            .map_err(|e| format!("Failed to initialize HTTP client: {}", e))?;

        // Step 1 (0..55%): Streaming Zipformer ASR
        if resolve_model_paths().is_none() {
            self.download_and_extract_asr(&client, Arc::clone(&on_change))
                .await?;
        } else {
            self.status.write().unwrap().percent = 55.0;
            on_change();
        }

        // Step 2 (55..100%): OpenPhonemizer Neural G2P (JSON + FP16 ONNX)
        if resolve_g2p_paths().is_none() {
            let dir = g2p_dir();
            fs::create_dir_all(&dir)
                .map_err(|e| format!("Could not create G2P models directory: {}", e))?;

            let json_path = dir.join(G2P_JSON_FILE);
            if !json_path.is_file() {
                self.download_file_with_progress(
                    &client,
                    G2P_JSON_URL,
                    &json_path,
                    55.0,
                    68.0,
                    false,
                    Arc::clone(&on_change),
                )
                .await?;
            }

            let onnx_path = dir.join(G2P_ONNX_FILE);
            if !onnx_path.is_file() {
                self.download_file_with_progress(
                    &client,
                    G2P_ONNX_URL,
                    &onnx_path,
                    68.0,
                    99.0,
                    false,
                    Arc::clone(&on_change),
                )
                .await?;
            }
        }

        if !core_ready() {
            return Err("Core voice models downloaded, but expected files were not found.".into());
        }
        Ok(())
    }

    async fn download_gop_model(
        &self,
        on_change: Arc<dyn Fn() + Send + Sync>,
    ) -> Result<(), String> {
        let client = reqwest::Client::builder()
            .user_agent("TypeToll/0.1")
            .build()
            .map_err(|e| format!("Failed to initialize HTTP client: {}", e))?;

        let dir = gop_dir();
        fs::create_dir_all(&dir)
            .map_err(|e| format!("Could not create acoustic verifier directory: {}", e))?;

        let vocab_path = dir.join(GOP_VOCAB_FILE);
        if !vocab_path.is_file() {
            self.download_file_with_progress(
                &client,
                GOP_VOCAB_URL,
                &vocab_path,
                0.0,
                2.0,
                true,
                Arc::clone(&on_change),
            )
            .await?;
        }

        let onnx_path = dir.join(GOP_ONNX_FILE);
        if !onnx_path.is_file() {
            self.download_file_with_progress(
                &client,
                GOP_ONNX_URL,
                &onnx_path,
                2.0,
                99.0,
                true,
                Arc::clone(&on_change),
            )
            .await?;
        }

        if resolve_gop_paths().is_none() {
            return Err("Acoustic verifier download finished, but required files are missing.".into());
        }
        Ok(())
    }

    async fn download_file_with_progress(
        &self,
        client: &reqwest::Client,
        url: &str,
        dest: &Path,
        pct_start: f64,
        pct_end: f64,
        is_gop: bool,
        on_change: Arc<dyn Fn() + Send + Sync>,
    ) -> Result<(), String> {
        let tmp = dest.with_extension("tmp");
        let response = client
            .get(url)
            .send()
            .await
            .map_err(|e| format!("Download failed: {}", e))?;

        if !response.status().is_success() {
            return Err(format!("Download failed with HTTP {}", response.status()));
        }

        let total = response.content_length();
        let mut file =
            File::create(&tmp).map_err(|e| format!("Failed creating temp file: {}", e))?;
        let mut downloaded: u64 = 0;
        let mut last_notified: u64 = 0;
        let mut stream = response.bytes_stream();

        while let Some(chunk_res) = stream.next().await {
            let chunk = chunk_res.map_err(|e| format!("Download interrupted: {}", e))?;
            file.write_all(&chunk)
                .map_err(|e| format!("Failed writing model data: {}", e))?;
            downloaded += chunk.len() as u64;

            if downloaded.saturating_sub(last_notified) >= 262_144 {
                last_notified = downloaded;
                let frac = match total {
                    Some(t) if t > 0 => (downloaded as f64 / t as f64).clamp(0.0, 1.0),
                    _ => 0.0,
                };
                let pct = pct_start + frac * (pct_end - pct_start);
                {
                    let mut guard = self.status.write().unwrap();
                    if is_gop {
                        guard.gop_percent = pct;
                    } else {
                        guard.downloaded_bytes = downloaded;
                        guard.total_bytes = total;
                        guard.percent = pct;
                    }
                }
                on_change();
            }
        }
        file.flush()
            .map_err(|e| format!("Failed flushing model file: {}", e))?;
        drop(file);

        let _ = fs::remove_file(dest);
        fs::rename(&tmp, dest).map_err(|e| format!("Failed finalizing model file: {}", e))?;
        Ok(())
    }

    async fn download_and_extract_asr(
        &self,
        client: &reqwest::Client,
        on_change: Arc<dyn Fn() + Send + Sync>,
    ) -> Result<(), String> {
        let root = models_root_dir();
        fs::create_dir_all(&root)
            .map_err(|e| format!("Could not create models directory: {}", e))?;

        let tmp_archive = root.join(format!("{}.tar.bz2.tmp", MODEL_ID));
        self.download_file_with_progress(
            client,
            MODEL_ARCHIVE_URL,
            &tmp_archive,
            0.0,
            48.0,
            false,
            Arc::clone(&on_change),
        )
        .await?;

        {
            let mut guard = self.status.write().unwrap();
            guard.phase = "extracting".into();
            guard.percent = 50.0;
        }
        on_change();

        let archive_path = tmp_archive.clone();
        let target_dir = model_dir();
        let extract_res = tokio::task::spawn_blocking(move || -> Result<(), String> {
            let stage_dir = target_dir.with_extension("staging");
            let _ = fs::remove_dir_all(&stage_dir);
            fs::create_dir_all(&stage_dir)
                .map_err(|e| format!("Failed to create staging dir: {}", e))?;

            let f = File::open(&archive_path)
                .map_err(|e| format!("Failed to open downloaded archive: {}", e))?;
            let reader = BufReader::new(f);
            let decoder = DecoderReader::new(reader);
            let mut archive = Archive::new(decoder);

            let wanted = [ENCODER_FILE, DECODER_FILE, JOINER_FILE, TOKENS_FILE];
            let optional = ["bpe.vocab"];
            let entries = archive
                .entries()
                .map_err(|e| format!("Failed reading tar archive: {}", e))?;

            for entry_res in entries {
                let mut entry =
                    entry_res.map_err(|e| format!("Corrupted tar entry: {}", e))?;
                let file_name = {
                    let path = entry
                        .path()
                        .map_err(|e| format!("Invalid tar entry path: {}", e))?;
                    let Some(name) = path.file_name().and_then(|n| n.to_str()) else {
                        continue;
                    };
                    name.to_string()
                };
                if wanted.contains(&file_name.as_str()) || optional.contains(&file_name.as_str()) {
                    let out_path = stage_dir.join(&file_name);
                    entry
                        .unpack(&out_path)
                        .map_err(|e| format!("Failed extracting {}: {}", file_name, e))?;
                }
            }

            for req in wanted {
                if !stage_dir.join(req).is_file() {
                    let _ = fs::remove_dir_all(&stage_dir);
                    return Err(format!("Downloaded archive missing required file: {}", req));
                }
            }

            let _ = fs::remove_dir_all(&target_dir);
            fs::rename(&stage_dir, &target_dir)
                .map_err(|e| format!("Failed moving extracted model into place: {}", e))?;
            Ok(())
        })
        .await
        .map_err(|e| format!("Extraction task panicked: {}", e))?;

        let _ = fs::remove_file(&tmp_archive);
        extract_res?;

        {
            let mut guard = self.status.write().unwrap();
            guard.phase = "downloading".into();
            guard.percent = 55.0;
        }
        on_change();
        Ok(())
    }
}

fn spawn_async<F>(fut: F)
where
    F: std::future::Future<Output = ()> + Send + 'static,
{
    if let Ok(handle) = tokio::runtime::Handle::try_current() {
        handle.spawn(fut);
    } else {
        tauri::async_runtime::spawn(fut);
    }
}
