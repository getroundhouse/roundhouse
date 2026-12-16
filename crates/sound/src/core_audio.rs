//! Calls to coreaudiod stay off the UI thread.

use std::ptr::{self, NonNull};

use block2::RcBlock;
use objc2_core_audio::{
    AudioObjectAddPropertyListenerBlock, AudioObjectGetPropertyData, AudioObjectID, AudioObjectPropertyAddress,
    AudioObjectPropertySelector, AudioObjectRemovePropertyListenerBlock, kAudioHardwarePropertyDefaultOutputDevice,
    kAudioObjectPropertyElementMain, kAudioObjectPropertyScopeGlobal, kAudioObjectSystemObject, kAudioObjectUnknown,
};

pub(crate) fn default_output() -> Option<AudioObjectID> {
    let system = AudioObjectID::try_from(kAudioObjectSystemObject).ok()?;
    let device = read_u32(system, global(kAudioHardwarePropertyDefaultOutputDevice))?;
    (device != kAudioObjectUnknown).then_some(device)
}

pub(crate) fn global(selector: AudioObjectPropertySelector) -> AudioObjectPropertyAddress {
    address(selector, kAudioObjectPropertyScopeGlobal)
}

pub(crate) fn address(selector: AudioObjectPropertySelector, scope: u32) -> AudioObjectPropertyAddress {
    AudioObjectPropertyAddress { mSelector: selector, mScope: scope, mElement: kAudioObjectPropertyElementMain }
}

pub(crate) fn read_u32(object: AudioObjectID, address: AudioObjectPropertyAddress) -> Option<u32> {
    // SAFETY: every bit pattern represents a u32.
    unsafe { read(object, address) }
}

pub(crate) fn rate(device: AudioObjectID) -> Option<f64> {
    // SAFETY: every bit pattern represents an f64.
    unsafe { read(device, global(objc2_core_audio::kAudioDevicePropertyNominalSampleRate)) }
}

/// The caller must choose a scalar that accepts any bit pattern.
unsafe fn read<T: Default + Copy>(object: AudioObjectID, address: AudioObjectPropertyAddress) -> Option<T> {
    let mut value = T::default();
    let expected = u32::try_from(size_of::<T>()).ok()?;
    let mut size = expected;
    // SAFETY: Core Audio writes at most `size` bytes into `value`, which accepts any bit pattern. It uses the
    // pointers only during the call.
    let status = unsafe {
        AudioObjectGetPropertyData(
            object,
            NonNull::from(&address),
            0,
            ptr::null(),
            NonNull::from(&mut size),
            NonNull::from(&mut value).cast(),
        )
    };
    (status == 0 && size == expected).then_some(value)
}

pub(crate) struct Listener {
    object: AudioObjectID,
    address: AudioObjectPropertyAddress,
    block: RcBlock<dyn Fn(u32, NonNull<AudioObjectPropertyAddress>)>,
}

impl Listener {
    pub(crate) fn new(object: AudioObjectID, selector: u32, notify: flume::Sender<()>) -> Option<Self> {
        let address = global(selector);
        let block = RcBlock::new(move |_: u32, _: NonNull<AudioObjectPropertyAddress>| {
            let _ = notify.try_send(());
        });
        // SAFETY: Core Audio copies the block, which captures only a thread-safe sender, and reads the address
        // during registration. No queue is needed since the callback never calls back into Core Audio.
        let status = unsafe {
            AudioObjectAddPropertyListenerBlock(object, NonNull::from(&address), None, RcBlock::as_ptr(&block))
        };
        if status != 0 {
            return None;
        }
        Some(Self { object, address, block })
    }
}

impl Drop for Listener {
    fn drop(&mut self) {
        // SAFETY: the object, address, queue and retained block match the registration. An outstanding call
        // keeps its copy of the block and can only send to the channel for this wait.
        unsafe {
            AudioObjectRemovePropertyListenerBlock(
                self.object,
                NonNull::from(&self.address),
                None,
                RcBlock::as_ptr(&self.block),
            );
        }
    }
}
