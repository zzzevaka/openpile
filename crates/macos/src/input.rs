//! Chooses the microphone.
//!
//! Opening the microphone of Bluetooth headphones switches them from the music
//! profile to the call profile, which has its own volume: music that is playing
//! can suddenly become painfully loud, and the recording quality drops. So a
//! Bluetooth default input is replaced by the Mac's own microphone.

use std::ffi::c_void;
use std::process::Command;
use std::ptr::NonNull;

use cpal::traits::{DeviceTrait, HostTrait};
use objc2_core_audio::{
    kAudioDevicePropertyTransportType, kAudioDeviceTransportTypeBluetooth, kAudioDeviceTransportTypeBluetoothLE,
    kAudioDeviceTransportTypeBuiltIn, kAudioDeviceTransportTypeUSB, kAudioHardwarePropertyTranslateUIDToDevice,
    kAudioObjectPropertyElementMain, kAudioObjectPropertyScopeGlobal, kAudioObjectSystemObject, AudioObjectGetPropertyData,
    AudioObjectID, AudioObjectPropertyAddress,
};
use objc2_core_foundation::CFString;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Transport {
    BuiltIn,
    Usb,
    Bluetooth,
    Other,
}

/// The microphone to record from; None if there is none.
pub fn device() -> Option<cpal::Device> {
    let host = cpal::default_host();
    let default = host.default_input_device()?;
    if transport(&default) != Transport::Bluetooth {
        return Some(default);
    }
    let others: Vec<_> = (host.devices().ok()?.map(|d| (transport(&d), d)))
        .filter(|(t, d)| matches!(t, Transport::BuiltIn | Transport::Usb) && d.supports_input())
        .collect();
    let kinds: Vec<_> = others.iter().map(|(t, _)| *t).collect();
    match replacement(&kinds, lid_closed()) {
        Some(i) => {
            let device = others.into_iter().nth(i).map(|(_, d)| d);
            tracing::info!("recording from {} instead of the Bluetooth microphone", device.as_ref()?);
            device
        }
        None => {
            tracing::warn!("only a Bluetooth microphone is available");
            Some(default)
        }
    }
}

/// Built-in first (it is off while the lid is closed), then a USB one.
fn replacement(inputs: &[Transport], lid_closed: bool) -> Option<usize> {
    let find = |t| inputs.iter().position(|i| *i == t);
    let built_in = if lid_closed { None } else { find(Transport::BuiltIn) };
    built_in.or_else(|| find(Transport::Usb))
}

fn lid_closed() -> bool {
    Command::new("/usr/sbin/ioreg")
        .args(["-r", "-k", "AppleClamshellState", "-d", "1"])
        .output()
        .is_ok_and(|o| String::from_utf8_lossy(&o.stdout).contains("\"AppleClamshellState\" = Yes"))
}

fn transport(device: &cpal::Device) -> Transport {
    #[allow(non_upper_case_globals)]
    match device.id().ok().and_then(|id| transport_of_uid(id.id())) {
        Some(kAudioDeviceTransportTypeBuiltIn) => Transport::BuiltIn,
        Some(kAudioDeviceTransportTypeUSB) => Transport::Usb,
        Some(kAudioDeviceTransportTypeBluetooth | kAudioDeviceTransportTypeBluetoothLE) => Transport::Bluetooth,
        _ => Transport::Other,
    }
}

fn transport_of_uid(uid: &str) -> Option<u32> {
    let uid = CFString::from_str(uid);
    let uid: *const CFString = &*uid;
    let device: AudioObjectID = property(
        kAudioObjectSystemObject as AudioObjectID,
        kAudioHardwarePropertyTranslateUIDToDevice,
        Some(NonNull::from(&uid).cast()),
    )?;
    if device == 0 {
        return None; // unknown UID
    }
    property(device, kAudioDevicePropertyTransportType, None)
}

/// Reads a 32-bit property; `uid` points to a CFString reference, if the property takes one.
fn property(object: AudioObjectID, selector: u32, uid: Option<NonNull<c_void>>) -> Option<u32> {
    let address = AudioObjectPropertyAddress {
        mSelector: selector,
        mScope: kAudioObjectPropertyScopeGlobal,
        mElement: kAudioObjectPropertyElementMain,
    };
    let mut value = 0u32;
    let mut size = size_of::<u32>() as u32;
    let uid_size = if uid.is_some() { size_of::<*const CFString>() as u32 } else { 0 };
    // SAFETY: every pointer is valid for the call, and `size` is the size of `value`.
    let status = unsafe {
        AudioObjectGetPropertyData(
            object,
            NonNull::from(&address),
            uid_size,
            uid.map_or(std::ptr::null(), |p| p.as_ptr().cast_const()),
            NonNull::from(&mut size),
            NonNull::from(&mut value).cast(),
        )
    };
    (status == 0).then_some(value)
}

#[cfg(test)]
mod tests {
    use super::*;
    use Transport::*;

    #[test]
    fn bluetooth_is_replaced_by_a_microphone_that_works() {
        assert_eq!(replacement(&[Bluetooth, Usb, BuiltIn], false), Some(2));
        assert_eq!(replacement(&[Bluetooth, Usb, BuiltIn], true), Some(1), "the lid turns the built-in one off");
        assert_eq!(replacement(&[Bluetooth, BuiltIn], true), None);
        assert_eq!(replacement(&[Bluetooth, Other], false), None, "an iPhone or a virtual device is never picked");
    }

    /// Depends on the machine: `cargo test -p putonstack-macos -- --ignored --nocapture`.
    /// Only looks at the devices, nothing is recorded.
    #[test]
    #[ignore]
    fn show_chosen_microphone() {
        for d in cpal::default_host().devices().unwrap() {
            println!("{d}: {:?}, input {}", transport(&d), d.supports_input());
        }
        println!("chosen: {}", device().unwrap());
    }
}
