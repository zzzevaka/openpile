//! macOS integration: screen capture permission + area screenshot, microphone recording.

use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::{Arc, Mutex};
use std::time::Instant;

#[derive(Debug, thiserror::Error)]
pub enum MacError {
    #[error("no screen recording permission")]
    NoScreenPermission,
    #[error("no input device (microphone)")]
    NoMicrophone,
    #[error("audio: {0}")]
    Audio(String),
    #[error("already recording")]
    AlreadyRecording,
    #[error("not recording")]
    NotRecording,
    #[error("io: {0}")]
    Io(#[from] std::io::Error),
}

pub type Result<T> = std::result::Result<T, MacError>;

#[link(name = "CoreGraphics", kind = "framework")]
extern "C" {
    fn CGPreflightScreenCaptureAccess() -> bool;
    fn CGRequestScreenCaptureAccess() -> bool;
}

/// True when the app may capture the screen. Without it, `screencapture`
/// silently returns only the wallpaper.
pub fn screen_capture_allowed() -> bool {
    unsafe { CGPreflightScreenCaptureAccess() }
}

/// Shows the system prompt (first time only). The app must restart to get access.
pub fn request_screen_capture() -> bool {
    unsafe { CGRequestScreenCaptureAccess() }
}

pub fn open_privacy_settings(pane: &str) {
    // pane: "Privacy_ScreenCapture" or "Privacy_Microphone"
    let _ = Command::new("/usr/bin/open")
        .arg(format!("x-apple.systempreferences:com.apple.preference.security?{pane}"))
        .spawn();
}

/// Interactive area selection via the system tool. Ok(false) = user cancelled (Esc).
pub fn capture_area(out: &Path) -> Result<bool> {
    if !screen_capture_allowed() {
        return Err(MacError::NoScreenPermission);
    }
    let status = Command::new("/usr/sbin/screencapture")
        .args(["-i", "-x", "-o", "-t", "png"])
        .arg(out)
        .status()?;
    Ok(status.success() && out.is_file() && std::fs::metadata(out)?.len() > 0)
}

/// Thumbnail with sips (long side `px`).
pub fn make_thumbnail(src: &Path, dst: &Path, px: u32) -> Result<()> {
    let st = Command::new("/usr/bin/sips")
        .args(["-Z", &px.to_string()])
        .arg(src)
        .arg("--out")
        .arg(dst)
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .status()?;
    if !st.success() {
        return Err(MacError::Io(std::io::Error::other("sips failed")));
    }
    Ok(())
}

// ---------------- Audio ----------------

const TARGET_RATE: u32 = 16_000;
pub const MAX_RECORDING_SECS: u64 = 15 * 60;

struct Shared {
    samples: Vec<f32>, // mono, device rate
}

struct Active {
    // cpal::Stream is !Send; it lives on its own thread, stopped by dropping the sender.
    stop_tx: std::sync::mpsc::Sender<()>,
    thread: std::thread::JoinHandle<()>,
    shared: Arc<Mutex<Shared>>,
    rate: u32,
    started: Instant,
    part_path: PathBuf,
}

/// Microphone recorder: mono, resampled to 16 kHz, saved as WAV.
#[derive(Default)]
pub struct Recorder {
    active: Mutex<Option<Active>>,
}

impl Recorder {
    pub fn is_recording(&self) -> bool {
        self.active.lock().map(|a| a.is_some()).unwrap_or(false)
    }

    pub fn elapsed_secs(&self) -> Option<u64> {
        self.active.lock().ok()?.as_ref().map(|a| a.started.elapsed().as_secs())
    }

    /// `part_path`: where the WAV is written on stop (renamed by the caller after).
    pub fn start(&self, part_path: PathBuf) -> Result<()> {
        use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
        let mut guard = self.active.lock().unwrap_or_else(|e| e.into_inner());
        if guard.is_some() {
            return Err(MacError::AlreadyRecording);
        }
        let shared = Arc::new(Mutex::new(Shared { samples: Vec::with_capacity(48_000 * 60) }));
        let (stop_tx, stop_rx) = std::sync::mpsc::channel::<()>();
        let (ready_tx, ready_rx) = std::sync::mpsc::channel::<Result<u32>>();
        let sh = Arc::clone(&shared);
        let thread = std::thread::spawn(move || {
            let host = cpal::default_host();
            let Some(device) = host.default_input_device() else {
                let _ = ready_tx.send(Err(MacError::NoMicrophone));
                return;
            };
            let config = match device.default_input_config() {
                Ok(c) => c,
                Err(e) => {
                    let _ = ready_tx.send(Err(MacError::Audio(e.to_string())));
                    return;
                }
            };
            let channels = config.channels() as usize;
            let rate = config.sample_rate().0;
            let err_fn = |e| tracing::error!("audio stream error: {e}");
            let max = rate as usize * MAX_RECORDING_SECS as usize;
            let push = move |data: &[f32]| {
                if let Ok(mut s) = sh.lock() {
                    if s.samples.len() >= max {
                        return;
                    }
                    for frame in data.chunks(channels) {
                        s.samples.push(frame.iter().sum::<f32>() / channels as f32);
                    }
                }
            };
            let stream = match config.sample_format() {
                cpal::SampleFormat::F32 => device.build_input_stream(
                    &config.into(),
                    move |d: &[f32], _| push(d),
                    err_fn,
                    None,
                ),
                cpal::SampleFormat::I16 => device.build_input_stream(
                    &config.into(),
                    move |d: &[i16], _| {
                        let v: Vec<f32> = d.iter().map(|x| *x as f32 / i16::MAX as f32).collect();
                        push(&v)
                    },
                    err_fn,
                    None,
                ),
                other => {
                    let _ = ready_tx.send(Err(MacError::Audio(format!("unsupported format {other:?}"))));
                    return;
                }
            };
            let stream = match stream {
                Ok(s) => s,
                Err(e) => {
                    let _ = ready_tx.send(Err(MacError::Audio(e.to_string())));
                    return;
                }
            };
            if let Err(e) = stream.play() {
                let _ = ready_tx.send(Err(MacError::Audio(e.to_string())));
                return;
            }
            let _ = ready_tx.send(Ok(rate));
            let _ = stop_rx.recv(); // blocks until stop
            drop(stream);
        });
        let rate = ready_rx
            .recv()
            .map_err(|_| MacError::Audio("audio thread died".into()))??;
        *guard = Some(Active { stop_tx, thread, shared, rate, started: Instant::now(), part_path });
        Ok(())
    }

    /// Stops recording, writes 16 kHz mono WAV to the part path, returns (path, seconds).
    pub fn stop(&self) -> Result<(PathBuf, f32)> {
        let active = self
            .active
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .take()
            .ok_or(MacError::NotRecording)?;
        let _ = active.stop_tx.send(());
        let _ = active.thread.join();
        let samples = std::mem::take(&mut active.shared.lock().unwrap_or_else(|e| e.into_inner()).samples);
        let resampled = resample_linear(&samples, active.rate, TARGET_RATE);
        let spec = hound::WavSpec {
            channels: 1,
            sample_rate: TARGET_RATE,
            bits_per_sample: 16,
            sample_format: hound::SampleFormat::Int,
        };
        let mut w = hound::WavWriter::create(&active.part_path, spec)
            .map_err(|e| MacError::Audio(e.to_string()))?;
        for s in &resampled {
            w.write_sample((s.clamp(-1.0, 1.0) * i16::MAX as f32) as i16)
                .map_err(|e| MacError::Audio(e.to_string()))?;
        }
        w.finalize().map_err(|e| MacError::Audio(e.to_string()))?;
        Ok((active.part_path, resampled.len() as f32 / TARGET_RATE as f32))
    }
}

/// Linear resampling with a simple box low-pass when downsampling. Good enough for speech.
fn resample_linear(input: &[f32], from: u32, to: u32) -> Vec<f32> {
    if from == to || input.is_empty() {
        return input.to_vec();
    }
    let ratio = from as f64 / to as f64;
    // Box filter of width ~ratio to reduce aliasing.
    let w = ratio.floor().max(1.0) as usize;
    let filtered: Vec<f32> = if w > 1 {
        let mut acc = 0.0f32;
        let mut out = Vec::with_capacity(input.len());
        for i in 0..input.len() {
            acc += input[i];
            if i >= w {
                acc -= input[i - w];
            }
            out.push(acc / w.min(i + 1) as f32);
        }
        out
    } else {
        input.to_vec()
    };
    let n = (input.len() as f64 / ratio) as usize;
    (0..n)
        .map(|i| {
            let pos = i as f64 * ratio;
            let idx = pos as usize;
            let frac = (pos - idx as f64) as f32;
            let a = filtered[idx.min(filtered.len() - 1)];
            let b = filtered[(idx + 1).min(filtered.len() - 1)];
            a + (b - a) * frac
        })
        .collect()
}

#[cfg(test)]
mod tests {
    #[test]
    fn resample_length() {
        let v = vec![0.0f32; 48_000];
        assert_eq!(super::resample_linear(&v, 48_000, 16_000).len(), 16_000);
    }
}
