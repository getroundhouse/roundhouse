use std::ffi::c_void;
use std::ptr::{self, NonNull};

use objc2_core_audio::{
    AudioObjectID, AudioObjectPropertyAddress, AudioObjectSetPropertyData, kAudioDevicePropertyMute,
    kAudioObjectPropertyScopeOutput,
};

use crate::core_audio::{address, default_output, read_u32};

pub(super) type Muted = AudioObjectID;

/// `None` where nothing was muted, so nothing is to be unmuted: there's no output device, it's muted already, or it
/// can't be muted, as a display's speakers often can't.
pub(super) fn mute_default() -> Option<Muted> {
    let device = default_output()?;
    if read_u32(device, mute())? != 0 {
        return None;
    }
    set_muted(device, true).then_some(device)
}

/// Unmutes `device` even once sound plays from another, such as headphones plugged in meanwhile, so it's left as it
/// was.
pub(super) fn unmute(device: Muted) {
    // A device that's gone, such as headphones unplugged, can't be unmuted, and needs no more.
    let _ = set_muted(device, false);
}

/// A `u32` that's 0 or 1, on the device as a whole rather than one of its channels.
fn mute() -> AudioObjectPropertyAddress {
    address(kAudioDevicePropertyMute, kAudioObjectPropertyScopeOutput)
}

fn set_muted(device: AudioObjectID, muted: bool) -> bool {
    let value = u32::from(muted);
    // SAFETY: `value` is as big as `SIZE` says, and Core Audio only reads it, and the address, during the call.
    let status = unsafe {
        AudioObjectSetPropertyData(
            device,
            NonNull::from(&mute()),
            0,
            ptr::null(),
            SIZE,
            NonNull::from(&value).cast::<c_void>(),
        )
    };
    status == 0
}

const SIZE: u32 = u32::BITS / 8;
