//! Pauses music and video while the microphone is in use.
//!
//! Opening the microphone of Bluetooth headphones switches them from the music
//! profile to the call profile, which has its own volume: whatever is playing can
//! suddenly become painfully loud. So the player is paused before the microphone
//! opens, and goes on only after the headphones have switched back.
//!
//! macOS has no public API for the player of another app. The private MediaRemote
//! framework has one, but tells what is playing only to Apple's own programs, so
//! it is asked through `osascript`. If that stops working, nothing is paused.

use std::process::{Command, Stdio};
use std::ptr::NonNull;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use objc2_core_audio::{
    kAudioDevicePropertyNominalSampleRate, kAudioDevicePropertyTransportType, kAudioDeviceTransportTypeBluetooth,
    kAudioDeviceTransportTypeBluetoothLE, kAudioHardwarePropertyDefaultInputDevice, kAudioHardwarePropertyDefaultOutputDevice,
    kAudioObjectPropertyElementMain, kAudioObjectPropertyScopeGlobal, kAudioObjectSystemObject, AudioObjectGetPropertyData,
    AudioObjectID, AudioObjectPropertyAddress,
};

/// `pause`: pauses what is playing and prints the app's id, or nothing if nothing was.
/// `play <app> <delay>`: continues, unless another app took over or something plays already.
const SCRIPT: &str = r#"
ObjC.import('Foundation');
function run(argv) {
  $.NSBundle.bundleWithPath('/System/Library/PrivateFrameworks/MediaRemote.framework/').load;
  ObjC.bindFunction('MRMediaRemoteSendCommand', ['bool', ['int', 'id']]);
  const PLAY = 0, PAUSE = 1;
  const now = $.NSClassFromString('MRNowPlayingRequest');
  const app = () => ObjC.unwrap(now.localNowPlayingPlayerPath.client.bundleIdentifier) || '';
  if (argv[0] === 'pause') {
    if (!now.localIsPlaying) return '';
    const playing = app();
    $.MRMediaRemoteSendCommand(PAUSE, $());
    for (let i = 0; i < 20 && now.localIsPlaying; i++) delay(0.05);
    delay(0.2); // the sound fades out
    return playing;
  }
  delay(Number(argv[2]));
  if (!now.localIsPlaying && app() === argv[1]) $.MRMediaRemoteSendCommand(PLAY, $());
  return '';
}
"#;

/// Bluetooth headphones need about this long to leave the call profile.
const BLUETOOTH_SWITCH: Duration = Duration::from_millis(1500);
/// Pausing takes up to 1.3 s.
const SCRIPT_TIMEOUT: Duration = Duration::from_secs(3);
const BLUETOOTH_SWITCH_MAX: Duration = Duration::from_secs(5);

fn script(args: &[&str]) -> Command {
    let mut cmd = Command::new("/usr/bin/osascript");
    cmd.args(["-l", "JavaScript", "-e", SCRIPT]).args(args).stdin(Stdio::null()).stderr(Stdio::null());
    cmd
}

/// What the script prints; None if it fails or hangs. Recording must not wait for it.
fn run(args: &[&str]) -> Option<String> {
    let mut child = script(args).stdout(Stdio::piped()).spawn().ok()?;
    let started = Instant::now();
    while child.try_wait().ok()?.is_none() {
        if started.elapsed() > SCRIPT_TIMEOUT {
            tracing::warn!("the player does not answer");
            let _ = child.kill();
            let _ = child.wait();
            return None;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    let out = child.wait_with_output().ok()?;
    Some(String::from_utf8_lossy(&out.stdout).trim().to_string())
}

/// A player this app has paused.
#[derive(Debug, Clone)]
struct Paused {
    app: String,
    bluetooth: bool,
    /// Sample rate of the output before the microphone opened; the call profile has a lower one.
    rate: Option<f64>,
}

#[derive(Default)]
struct State {
    paused: Option<Paused>,
    /// Changes with every recording: a `resume` still waiting then gives up.
    recording: u64,
}

/// The player paused for the current recording, or still to be continued after the last one.
#[derive(Default, Clone)]
pub struct Playback(Arc<Mutex<State>>);

impl Playback {
    fn lock(&self) -> std::sync::MutexGuard<'_, State> {
        self.0.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// Before the microphone opens. Blocks until the player is silent: a tenth of
    /// a second if nothing plays, about a second at most.
    pub fn pause(&self) {
        let mut state = self.lock();
        state.recording += 1;
        // Right after another recording the headphones may still be in the call profile.
        let rate = state.paused.as_ref().map_or_else(output_rate, |p| p.rate);
        if let Some(app) = run(&["pause"]).filter(|app| !app.is_empty()) {
            tracing::info!("paused {app}");
            state.paused = Some(Paused { app, bluetooth: bluetooth_input(), rate });
        }
    }

    /// After the microphone is closed. Returns at once.
    pub fn resume(&self) {
        let (paused, recording) = match &*self.lock() {
            State { paused: Some(p), recording } => (p.clone(), *recording),
            _ => return,
        };
        let me = self.clone();
        std::thread::spawn(move || {
            if paused.bluetooth {
                let closed = Instant::now();
                std::thread::sleep(BLUETOOTH_SWITCH);
                while closed.elapsed() < BLUETOOTH_SWITCH_MAX && output_rate() < paused.rate {
                    std::thread::sleep(Duration::from_millis(100));
                }
            }
            // Locked until the player has started, so the next `pause` sees it playing.
            let mut state = me.lock();
            if state.recording == recording {
                state.paused = None;
                run(&["play", &paused.app, "0"]);
            }
        });
    }

    /// Like `resume` while the app is quitting: a separate process does the waiting.
    pub fn resume_after_exit(&self) {
        if let Some(p) = self.lock().paused.take() {
            let delay = if p.bluetooth { "3" } else { "0" };
            let _ = script(&["play", &p.app, delay]).stdout(Stdio::null()).spawn();
        }
    }
}

fn bluetooth_input() -> bool {
    let transport = default_device(kAudioHardwarePropertyDefaultInputDevice)
        .and_then(|d| property::<u32>(d, kAudioDevicePropertyTransportType));
    matches!(transport, Some(t) if t == kAudioDeviceTransportTypeBluetooth || t == kAudioDeviceTransportTypeBluetoothLE)
}

fn output_rate() -> Option<f64> {
    property(default_device(kAudioHardwarePropertyDefaultOutputDevice)?, kAudioDevicePropertyNominalSampleRate)
}

fn default_device(selector: u32) -> Option<AudioObjectID> {
    property(kAudioObjectSystemObject as AudioObjectID, selector)
}

/// Reads a numeric property; `T` must be the type CoreAudio documents for it.
fn property<T: Default + Copy>(object: AudioObjectID, selector: u32) -> Option<T> {
    let address = AudioObjectPropertyAddress {
        mSelector: selector,
        mScope: kAudioObjectPropertyScopeGlobal,
        mElement: kAudioObjectPropertyElementMain,
    };
    let mut value = T::default();
    let mut size = size_of::<T>() as u32;
    // SAFETY: the pointers are valid for the call, and at most `size` bytes are written to `value`.
    let status = unsafe {
        AudioObjectGetPropertyData(
            object,
            NonNull::from(&address),
            0,
            std::ptr::null(),
            NonNull::from(&mut size),
            NonNull::from(&mut value).cast(),
        )
    };
    (status == 0).then_some(value)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// With a player that is playing: `cargo test -p putonstack-macos -- --ignored --nocapture`.
    /// Pauses it for two seconds; the second pause must cancel the first resume.
    #[test]
    #[ignore]
    fn pauses_and_continues_the_player() {
        println!("bluetooth input: {}, output rate: {:?}", bluetooth_input(), output_rate());
        let p = Playback::default();
        p.pause();
        println!("paused: {:?}", p.lock().paused);
        p.resume();
        p.pause();
        std::thread::sleep(Duration::from_secs(2));
        assert!(p.lock().paused.is_some(), "still paused for the second recording");
        p.resume();
        std::thread::sleep(Duration::from_secs(6));
        assert!(p.lock().paused.is_none());
    }
}
