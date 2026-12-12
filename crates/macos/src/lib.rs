//! macOS integration: screen capture permission + area screenshot, microphone recording.

pub mod notifications;
mod playback;

use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::Mutex;
use std::time::Instant;

#[derive(Debug, thiserror::Error)]
pub enum MacError {
    #[error("no screen recording permission")]
    NoScreenPermission,
    #[error("no input device (microphone)")]
    NoMicrophone,
    #[error("no microphone permission")]
    NoMicrophonePermission,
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

pub fn open_notification_settings() {
    let _ = Command::new("/usr/bin/open").arg("x-apple.systempreferences:com.apple.Notifications-Settings.extension").spawn();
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

/// Thumbnail with sips (long side `px`; a smaller image is enlarged).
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

/// Moves a file to the user's Trash, like Finder does.
pub fn move_to_trash(file: &Path) -> std::io::Result<()> {
    use objc2_foundation::{NSFileManager, NSString, NSURL};
    let url = NSURL::fileURLWithPath(&NSString::from_str(&file.to_string_lossy()));
    NSFileManager::defaultManager()
        .trashItemAtURL_resultingItemURL_error(&url, None)
        .map_err(|e| std::io::Error::other(e.localizedDescription().to_string()))
}

// ---------------- Audio ----------------

const TARGET_RATE: u32 = 16_000;
pub const MAX_RECORDING_SECS: u64 = 15 * 60;
/// How often the recording thread drains the ring buffer.
const DRAIN_EVERY: std::time::Duration = std::time::Duration::from_millis(50);

struct Active {
    // cpal::Stream is !Send: it lives on its own thread, which returns the samples on stop.
    stop_tx: std::sync::mpsc::Sender<()>,
    thread: std::thread::JoinHandle<Vec<f32>>,
    rate: u32,
    started: Instant,
    part_path: PathBuf,
    /// Peak of the last drained chunk, f32 bits (written by the record thread, not the audio callback).
    level: std::sync::Arc<std::sync::atomic::AtomicU32>,
}

/// Microphone recorder: mono, resampled to 16 kHz, saved as WAV.
///
/// The CoreAudio callback only downmixes and pushes into a lock-free ring buffer
/// (no locks or allocations on the realtime thread); a normal thread drains it.
#[derive(Default)]
pub struct Recorder {
    active: Mutex<Option<Active>>,
    playback: playback::Playback,
}

fn input_stream<T>(
    device: &cpal::Device,
    config: cpal::StreamConfig,
    mut producer: rtrb::Producer<f32>,
) -> std::result::Result<cpal::Stream, cpal::Error>
where
    T: cpal::SizedSample,
    f32: cpal::FromSample<T>,
{
    use cpal::traits::DeviceTrait;
    let channels = config.channels.max(1) as usize;
    device.build_input_stream::<T, _, _>(
        config,
        move |data: &[T], _| {
            for frame in data.chunks(channels) {
                let sum: f32 = frame.iter().map(|s| s.to_sample::<f32>()).sum();
                // Ring full means the drain thread stalled: drop rather than block.
                let _ = producer.push(sum / frame.len() as f32);
            }
        },
        |e| tracing::error!("audio stream error: {e}"),
        None,
    )
}

/// Opens the default input and runs until `stop_rx` fires; returns mono samples.
fn record_thread(
    stop_rx: std::sync::mpsc::Receiver<()>,
    ready_tx: std::sync::mpsc::Sender<Result<u32>>,
    level: std::sync::Arc<std::sync::atomic::AtomicU32>,
) -> Vec<f32> {
    use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
    let fail = |e: MacError| {
        let _ = ready_tx.send(Err(e));
        Vec::new()
    };
    let audio_err = |e: cpal::Error| match e.kind() {
        cpal::ErrorKind::PermissionDenied => MacError::NoMicrophonePermission,
        _ => MacError::Audio(e.to_string()),
    };
    let Some(device) = cpal::default_host().default_input_device() else {
        return fail(MacError::NoMicrophone);
    };
    let supported = match device.default_input_config() {
        Ok(c) => c,
        Err(e) => return fail(audio_err(e)),
    };
    let rate = supported.sample_rate();
    let format = supported.sample_format();
    let config: cpal::StreamConfig = supported.into();
    let (producer, mut consumer) = rtrb::RingBuffer::<f32>::new(rate as usize * 2);
    let stream = match format {
        cpal::SampleFormat::F32 => input_stream::<f32>(&device, config, producer),
        cpal::SampleFormat::I16 => input_stream::<i16>(&device, config, producer),
        cpal::SampleFormat::I32 => input_stream::<i32>(&device, config, producer),
        cpal::SampleFormat::U16 => input_stream::<u16>(&device, config, producer),
        other => return fail(MacError::Audio(format!("unsupported sample format {other:?}"))),
    };
    let stream = match stream.and_then(|s| s.play().map(|_| s)) {
        Ok(s) => s,
        Err(e) => return fail(audio_err(e)),
    };
    let _ = ready_tx.send(Ok(rate));

    let max = rate as usize * MAX_RECORDING_SECS as usize;
    let mut samples = Vec::with_capacity(rate as usize * 60);
    let mut drain = |samples: &mut Vec<f32>| {
        let n = consumer.slots();
        if let Ok(chunk) = consumer.read_chunk(n) {
            let room = max.saturating_sub(samples.len());
            let start = samples.len();
            samples.extend(chunk.into_iter().take(room));
            if n > 0 {
                let peak = samples[start..].iter().fold(0.0f32, |m, s| m.max(s.abs()));
                level.store(peak.to_bits(), std::sync::atomic::Ordering::Relaxed);
            }
        }
    };
    loop {
        drain(&mut samples);
        match stop_rx.recv_timeout(DRAIN_EVERY) {
            Err(std::sync::mpsc::RecvTimeoutError::Timeout) => continue,
            _ => break, // stop requested or recorder dropped
        }
    }
    drop(stream);
    drain(&mut samples);
    samples
}

impl Recorder {
    pub fn is_recording(&self) -> bool {
        self.active.lock().map(|a| a.is_some()).unwrap_or(false)
    }

    /// Current input peak 0..1 while recording.
    pub fn level(&self) -> Option<f32> {
        let g = self.active.lock().ok()?;
        let a = g.as_ref()?;
        Some(f32::from_bits(a.level.load(std::sync::atomic::Ordering::Relaxed)).min(1.0))
    }

    pub fn elapsed_secs(&self) -> Option<u64> {
        self.active.lock().ok()?.as_ref().map(|a| a.started.elapsed().as_secs())
    }

    /// Pauses what is playing and opens the microphone; can take a second or two,
    /// so not on the main thread.
    /// `part_path`: where the WAV is written on stop (renamed by the caller after).
    pub fn start(&self, part_path: PathBuf) -> Result<()> {
        if self.is_recording() {
            return Err(MacError::AlreadyRecording);
        }
        self.playback.pause();
        let started = self.open(part_path);
        if started.is_err() {
            self.playback.resume();
        }
        started
    }

    fn open(&self, part_path: PathBuf) -> Result<()> {
        let mut guard = self.active.lock().unwrap_or_else(|e| e.into_inner());
        if guard.is_some() {
            return Err(MacError::AlreadyRecording);
        }
        let (stop_tx, stop_rx) = std::sync::mpsc::channel::<()>();
        let (ready_tx, ready_rx) = std::sync::mpsc::channel::<Result<u32>>();
        let level = std::sync::Arc::new(std::sync::atomic::AtomicU32::new(0));
        let thread_level = std::sync::Arc::clone(&level);
        let thread = std::thread::Builder::new()
            .name("audio-record".into())
            .spawn(move || record_thread(stop_rx, ready_tx, thread_level))?;
        let rate = match ready_rx.recv() {
            Ok(Ok(rate)) => rate,
            Ok(Err(e)) => {
                let _ = thread.join();
                return Err(e);
            }
            Err(_) => return Err(MacError::Audio("audio thread died".into())),
        };
        *guard = Some(Active { stop_tx, thread, rate, started: Instant::now(), part_path, level });
        Ok(())
    }

    /// Stops recording; what was paused goes on. Fast: `Stopped::save` does the work.
    pub fn stop(&self) -> Result<Stopped> {
        let stopped = self.close();
        if stopped.is_ok() {
            self.playback.resume();
        }
        stopped
    }

    /// `stop` for an app that is quitting.
    pub fn stop_on_exit(&self) -> Result<Stopped> {
        let stopped = self.close();
        self.playback.resume_after_exit();
        stopped
    }

    fn close(&self) -> Result<Stopped> {
        let active = self
            .active
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .take()
            .ok_or(MacError::NotRecording)?;
        let _ = active.stop_tx.send(());
        let samples = active
            .thread
            .join()
            .map_err(|_| MacError::Audio("audio thread panicked".into()))?;
        Ok(Stopped { samples, rate: active.rate, part_path: active.part_path })
    }
}

/// A finished recording, still in memory. Dropping it discards the audio.
pub struct Stopped {
    samples: Vec<f32>,
    rate: u32,
    part_path: PathBuf,
}

impl Stopped {
    /// Writes 16 kHz mono WAV to the part path. Takes a while for a long
    /// recording, so not on the main thread.
    pub fn save(self) -> Result<Recording> {
        let resampled = resample_linear(&self.samples, self.rate, TARGET_RATE);
        write_wav(&self.part_path, &resampled)?;
        Ok(Recording {
            path: self.part_path,
            secs: resampled.len() as f32 / TARGET_RATE as f32,
            peak: resampled.iter().fold(0.0f32, |m, s| m.max(s.abs())),
        })
    }
}

pub struct Recording {
    pub path: PathBuf,
    pub secs: f32,
    /// Max |sample|. Exactly 0 means macOS fed digital silence: no microphone permission.
    pub peak: f32,
}

/// 16-bit PCM mono WAV at TARGET_RATE, the format whisper reads directly.
fn write_wav(path: &Path, samples: &[f32]) -> Result<()> {
    let spec = hound::WavSpec {
        channels: 1,
        sample_rate: TARGET_RATE,
        bits_per_sample: 16,
        sample_format: hound::SampleFormat::Int,
    };
    let audio = |e: hound::Error| MacError::Audio(e.to_string());
    let mut w = hound::WavWriter::create(path, spec).map_err(audio)?;
    for s in samples {
        w.write_sample((s.clamp(-1.0, 1.0) * i16::MAX as f32) as i16).map_err(audio)?;
    }
    w.finalize().map_err(audio)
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
    use super::*;

    #[test]
    fn resample_length_and_identity() {
        let v = vec![0.0f32; 48_000];
        assert_eq!(resample_linear(&v, 48_000, 16_000).len(), 16_000);
        assert_eq!(resample_linear(&v, 44_100, 16_000).len(), 16_000 * 48_000 / 44_100);
        let x = vec![0.1, 0.2, 0.3];
        assert_eq!(resample_linear(&x, 16_000, 16_000), x);
        assert!(resample_linear(&[], 48_000, 16_000).is_empty());
    }

    #[test]
    fn resample_keeps_low_tone_and_damps_aliasing() {
        let tone = |hz: f32| -> Vec<f32> {
            (0..48_000).map(|i| (2.0 * std::f32::consts::PI * hz * i as f32 / 48_000.0).sin()).collect()
        };
        let peak = |v: &[f32]| v[100..v.len() - 100].iter().fold(0.0f32, |m, s| m.max(s.abs()));
        // 440 Hz speech-band tone survives almost unchanged.
        assert!(peak(&resample_linear(&tone(440.0), 48_000, 16_000)) > 0.9);
        // 16 kHz tone (above the new Nyquist of 8 kHz) is filtered out.
        assert!(peak(&resample_linear(&tone(16_000.0), 48_000, 16_000)) < 0.05);
    }

    #[test]
    fn wav_is_16k_mono_pcm16_and_clamped() {
        let dir = std::env::temp_dir().join(format!("pos-wav-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("t.wav");
        write_wav(&path, &[0.0, 0.5, 2.0, -2.0]).unwrap();
        let mut r = hound::WavReader::open(&path).unwrap();
        let spec = r.spec();
        assert_eq!((spec.channels, spec.sample_rate, spec.bits_per_sample), (1, 16_000, 16));
        let s: Vec<i16> = r.samples::<i16>().map(|s| s.unwrap()).collect();
        assert_eq!(s, vec![0, i16::MAX / 2, i16::MAX, -i16::MAX]);
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn stopped_recording_is_written_only_by_save() {
        let dir = std::env::temp_dir().join(format!("pos-stop-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let stopped = |name: &str| Stopped { samples: vec![0.5; 48_000], rate: 48_000, part_path: dir.join(name) };
        drop(stopped("a.part"));
        assert!(!dir.join("a.part").exists());
        let rec = stopped("b.part").save().unwrap();
        assert!(rec.path.is_file());
        assert_eq!((rec.secs, rec.peak), (1.0, 0.5));
        std::fs::remove_dir_all(&dir).unwrap();
    }

    /// Leaves a file in the real Trash: `cargo test -p putonstack-macos trash -- --ignored`.
    #[test]
    #[ignore]
    fn trash_takes_the_file() {
        let file = std::env::temp_dir().join("put-on-stack-trash-test.txt");
        std::fs::write(&file, b"test").unwrap();
        move_to_trash(&file).unwrap();
        assert!(!file.exists());
        assert!(move_to_trash(&file).is_err(), "already gone");
    }

    #[test]
    fn recorder_stop_without_start_errors() {
        let r = Recorder::default();
        assert!(!r.is_recording());
        assert_eq!(r.elapsed_secs(), None);
        assert!(matches!(r.stop(), Err(MacError::NotRecording)));
    }
}
