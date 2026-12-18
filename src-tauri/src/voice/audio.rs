use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::thread::JoinHandle;

use serde::Serialize;

pub const TARGET_SAMPLE_RATE: u32 = 16_000;

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AudioInputDevice {
    pub id: String,
    pub name: String,
    pub is_default_console: bool,
    pub is_default_communications: bool,
}

/// Active audio capture stream handle. Stopping or dropping it releases the OS microphone
/// immediately (allowing Bluetooth headsets to exit HFP hands-free mode right away).
pub struct CaptureHandle {
    stop_flag: Arc<AtomicBool>,
    active_device_name: String,
    thread: Option<JoinHandle<()>>,
}

impl CaptureHandle {
    pub fn device_name(&self) -> &str {
        &self.active_device_name
    }

    pub fn stop(&mut self) {
        self.stop_flag.store(true, Ordering::SeqCst);
        if let Some(handle) = self.thread.take() {
            let _ = handle.join();
        }
    }
}

impl Drop for CaptureHandle {
    fn drop(&mut self) {
        self.stop();
    }
}

/// Computes normalized RMS audio level in [0.0, 1.0] for UI volume meters.
pub fn compute_rms_level(samples: &[f32]) -> f32 {
    if samples.is_empty() {
        return 0.0;
    }
    let sum_sq: f64 = samples.iter().map(|&s| (s as f64) * (s as f64)).sum();
    let rms = (sum_sq / samples.len() as f64).sqrt() as f32;
    // Scale normal speech RMS (~0.02 - 0.25) into a responsive 0..1 meter range
    (rms * 5.0).clamp(0.0, 1.0)
}

/// Stateful linear resampler from an arbitrary input sample rate to 16 kHz mono.
struct MonoResampler {
    in_rate: u32,
    out_rate: u32,
    step: f64,
    phase: f64,
    last_sample: f32,
    has_last: bool,
}

impl MonoResampler {
    fn new(in_rate: u32, out_rate: u32) -> Self {
        Self {
            in_rate,
            out_rate,
            step: in_rate as f64 / out_rate as f64,
            phase: 0.0,
            last_sample: 0.0,
            has_last: false,
        }
    }

    fn push(&mut self, input: &[f32], out: &mut Vec<f32>) {
        if input.is_empty() {
            return;
        }
        if self.in_rate == self.out_rate {
            out.extend_from_slice(input);
            return;
        }

        let len = input.len();
        while self.phase < len as f64 {
            let idx = self.phase.floor() as isize;
            let frac = (self.phase - idx as f64) as f32;
            let s0 = if idx < 0 {
                if self.has_last {
                    self.last_sample
                } else {
                    input[0]
                }
            } else {
                input[idx as usize]
            };
            let s1 = if (idx + 1) as usize >= len {
                input[len - 1]
            } else if idx + 1 < 0 {
                self.last_sample
            } else {
                input[(idx + 1) as usize]
            };
            out.push(s0 + (s1 - s0) * frac);
            self.phase += self.step;
        }
        self.phase -= len as f64;
        self.last_sample = input[len - 1];
        self.has_last = true;
    }
}

#[cfg(target_os = "windows")]
mod imp {
    use std::collections::VecDeque;
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::sync::{mpsc, Arc};
    use std::time::Duration;

    use wasapi::{
        initialize_mta, Device, DeviceEnumerator, Direction, Role, SampleType, StreamMode,
    };

    use super::{compute_rms_level, AudioInputDevice, CaptureHandle, MonoResampler, TARGET_SAMPLE_RATE};

    fn safe_device_id(dev: &Device) -> Option<String> {
        dev.get_id().ok()
    }

    fn safe_device_name(dev: &Device) -> String {
        dev.get_friendlyname()
            .unwrap_or_else(|_| "Unknown Microphone".into())
    }

    pub fn list_audio_inputs() -> Vec<AudioInputDevice> {
        let _ = initialize_mta();
        let Ok(enumerator) = DeviceEnumerator::new() else {
            return Vec::new();
        };

        let default_console_id = enumerator
            .get_default_device_for_role(Direction::Capture, Role::Console)
            .ok()
            .and_then(|d| safe_device_id(&d));
        let default_comm_id = enumerator
            .get_default_device_for_role(Direction::Capture, Role::Communications)
            .ok()
            .and_then(|d| safe_device_id(&d));

        let Ok(collection) = enumerator.get_device_collection(Direction::Capture) else {
            return Vec::new();
        };

        let mut out = Vec::new();
        let count = collection.get_nbr_devices().unwrap_or(0);
        for idx in 0..count {
            if let Ok(dev) = collection.get_device_at_index(idx) {
                if let Some(id) = safe_device_id(&dev) {
                    let name = safe_device_name(&dev);
                    out.push(AudioInputDevice {
                        is_default_console: default_console_id.as_deref() == Some(id.as_str()),
                        is_default_communications: default_comm_id.as_deref() == Some(id.as_str()),
                        id,
                        name,
                    });
                }
            }
        }
        out
    }

    fn resolve_device(preference: &str) -> Result<(Device, String), String> {
        let enumerator = DeviceEnumerator::new()
            .map_err(|e| format!("Failed to initialize Windows audio enumerator: {}", e))?;

        let pref = preference.trim();
        if !pref.is_empty() && pref != "auto" && pref != "communications" && pref != "default" {
            if let Ok(collection) = enumerator.get_device_collection(Direction::Capture) {
                let count = collection.get_nbr_devices().unwrap_or(0);
                for idx in 0..count {
                    if let Ok(dev) = collection.get_device_at_index(idx) {
                        if dev.get_id().ok().as_deref() == Some(pref) {
                            let name = safe_device_name(&dev);
                            return Ok((dev, name));
                        }
                    }
                }
            }
            tracing::warn!(
                "Preferred microphone '{}' not found; falling back to default device",
                pref
            );
        }

        if pref == "default" {
            if let Ok(dev) =
                enumerator.get_default_device_for_role(Direction::Capture, Role::Console)
            {
                let name = format!("{} (Default)", safe_device_name(&dev));
                return Ok((dev, name));
            }
        }

        // Default ("auto" or "communications"): prefer Default Communications Device, then Console
        if let Ok(dev) =
            enumerator.get_default_device_for_role(Direction::Capture, Role::Communications)
        {
            let name = format!("{} (Communications)", safe_device_name(&dev));
            return Ok((dev, name));
        }

        if let Ok(dev) =
            enumerator.get_default_device_for_role(Direction::Capture, Role::Console)
        {
            let name = format!("{} (Default)", safe_device_name(&dev));
            return Ok((dev, name));
        }

        Err("No active microphone or communications input device was found.".into())
    }

    fn bytes_to_mono_f32(
        raw: &[u8],
        channels: usize,
        bits_per_sample: u16,
        sample_type: Option<SampleType>,
        out: &mut Vec<f32>,
    ) {
        out.clear();
        let bytes_per_sample = (bits_per_sample as usize) / 8;
        if channels == 0 || bytes_per_sample == 0 {
            return;
        }
        let frame_bytes = channels * bytes_per_sample;
        let frames = raw.len() / frame_bytes;
        out.reserve(frames);

        for f in 0..frames {
            let mut sum = 0.0f32;
            let frame_start = f * frame_bytes;
            for ch in 0..channels {
                let off = frame_start + ch * bytes_per_sample;
                let sample = match (sample_type, bits_per_sample) {
                    (Some(SampleType::Float), 32) => f32::from_le_bytes([
                        raw[off],
                        raw[off + 1],
                        raw[off + 2],
                        raw[off + 3],
                    ]),
                    (_, 16) => {
                        let v = i16::from_le_bytes([raw[off], raw[off + 1]]);
                        v as f32 / 32768.0
                    }
                    (_, 32) => {
                        let v = i32::from_le_bytes([
                            raw[off],
                            raw[off + 1],
                            raw[off + 2],
                            raw[off + 3],
                        ]);
                        v as f32 / 2147483648.0
                    }
                    (_, 24) => {
                        // Sign-extend 24-bit little-endian integer
                        let raw_i32 =
                            ((raw[off] as i32) << 8) | ((raw[off + 1] as i32) << 16) | ((raw[off + 2] as i32) << 24);
                        (raw_i32 >> 8) as f32 / 8388608.0
                    }
                    _ => 0.0,
                };
                sum += sample;
            }
            out.push((sum / channels as f32).clamp(-1.0, 1.0));
        }
    }

    /// Starts capturing microphone audio at its native WASAPI mix format (avoiding the
    /// Windows 11 24H2 AUTOCONVERTPCM silent-stream bug), resamples to 16 kHz mono f32,
    /// and invokes `on_chunk(samples_16k, rms_level)` continuously until stopped.
    pub fn start_capture<F>(
        device_preference: String,
        mut on_chunk: F,
    ) -> Result<CaptureHandle, String>
    where
        F: FnMut(&[f32], f32) + Send + 'static,
    {
        let stop_flag = Arc::new(AtomicBool::new(false));
        let stop_clone = Arc::clone(&stop_flag);
        let (init_tx, init_rx) = mpsc::channel::<Result<String, String>>();

        let thread = std::thread::Builder::new()
            .name("typetoll-wasapi-capture".into())
            .spawn(move || {
                let _ = initialize_mta();

                let (device, device_name) = match resolve_device(&device_preference) {
                    Ok(v) => v,
                    Err(e) => {
                        let _ = init_tx.send(Err(e));
                        return;
                    }
                };

                let mut audio_client = match device.get_iaudioclient() {
                    Ok(c) => c,
                    Err(e) => {
                        let _ = init_tx.send(Err(format!("Failed opening audio client: {}", e)));
                        return;
                    }
                };

                let mix_format = match audio_client.get_mixformat() {
                    Ok(f) => f,
                    Err(e) => {
                        let _ = init_tx.send(Err(format!("Failed reading mic mix format: {}", e)));
                        return;
                    }
                };

                let sample_rate = mix_format.get_samplespersec();
                let channels = mix_format.get_nchannels() as usize;
                let bits = mix_format.get_bitspersample();
                let sample_type = mix_format.get_subformat().ok();
                let block_align = mix_format.get_blockalign() as usize;

                // Capture natively without AUTOCONVERTPCM to prevent silent capture on Win11 24H2+
                let mode = StreamMode::PollingShared {
                    autoconvert: false,
                    buffer_duration_hns: 1_000_000, // 100 ms buffer
                };

                if let Err(e) =
                    audio_client.initialize_client(&mix_format, Direction::Capture, mode, None)
                {
                    let _ = init_tx.send(Err(format!("Failed initializing mic capture: {}", e)));
                    return;
                }

                let capture_client = match audio_client.get_audiocaptureclient() {
                    Ok(c) => c,
                    Err(e) => {
                        let _ = init_tx.send(Err(format!("Failed getting capture client: {}", e)));
                        return;
                    }
                };

                if let Err(e) = audio_client.start_stream() {
                    let _ = init_tx.send(Err(format!("Failed starting mic stream: {}", e)));
                    return;
                }

                tracing::info!(
                    "WASAPI mic capture started: '{}' ({} Hz, {} ch, {} bit, {:?})",
                    device_name,
                    sample_rate,
                    channels,
                    bits,
                    sample_type
                );
                let _ = init_tx.send(Ok(device_name));

                let mut resampler = MonoResampler::new(sample_rate, TARGET_SAMPLE_RATE);
                let mut byte_queue: VecDeque<u8> = VecDeque::with_capacity(block_align * 2048);
                let mut raw_buf: Vec<u8> = Vec::with_capacity(block_align * 2048);
                let mut mono_buf: Vec<f32> = Vec::with_capacity(2048);
                let mut resampled_buf: Vec<f32> = Vec::with_capacity(1024);

                while !stop_clone.load(Ordering::Relaxed) {
                    let next_frames = capture_client.get_next_packet_size().unwrap_or(None);
                    if let Some(frames) = next_frames {
                        if frames > 0 {
                            if capture_client
                                .read_from_device_to_deque(&mut byte_queue)
                                .is_ok()
                                && !byte_queue.is_empty()
                            {
                                raw_buf.clear();
                                raw_buf.extend(byte_queue.drain(..));
                                bytes_to_mono_f32(
                                    &raw_buf,
                                    channels,
                                    bits,
                                    sample_type,
                                    &mut mono_buf,
                                );
                                resampled_buf.clear();
                                resampler.push(&mono_buf, &mut resampled_buf);
                                if !resampled_buf.is_empty() {
                                    let level = compute_rms_level(&resampled_buf);
                                    on_chunk(&resampled_buf, level);
                                }
                            }
                            continue;
                        }
                    }
                    std::thread::sleep(Duration::from_millis(12));
                }

                let _ = audio_client.stop_stream();
                tracing::info!("WASAPI mic capture stopped and device released");
            })
            .map_err(|e| format!("Failed spawning audio capture thread: {}", e))?;

        let active_device_name = init_rx
            .recv_timeout(Duration::from_secs(5))
            .map_err(|_| "Timed out waiting for microphone to initialize.".to_string())??;

        Ok(CaptureHandle {
            stop_flag,
            active_device_name,
            thread: Some(thread),
        })
    }
}

#[cfg(not(target_os = "windows"))]
mod imp {
    use super::{AudioInputDevice, CaptureHandle};

    pub fn list_audio_inputs() -> Vec<AudioInputDevice> {
        Vec::new()
    }

    pub fn start_capture<F>(
        _device_preference: String,
        _on_chunk: F,
    ) -> Result<CaptureHandle, String>
    where
        F: FnMut(&[f32], f32) + Send + 'static,
    {
        Err("Local microphone capture is currently implemented for Windows WASAPI.".into())
    }
}

pub use imp::{list_audio_inputs, start_capture};
