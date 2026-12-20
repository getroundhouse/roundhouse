use block2::RcBlock;
use objc2::runtime::Bool;
use objc2_av_foundation::{AVAuthorizationStatus, AVCaptureDevice, AVMediaTypeAudio};
use parking_lot::Mutex;

use crate::Permission;

/// On a Mac, a build run from a checkout is the terminal's to allow, since a Mac asks of the app that started it.
pub fn microphone_permission() -> Permission {
    // SAFETY: AVFoundation's constant, which it sets once as it loads and never changes.
    let Some(audio) = (unsafe { AVMediaTypeAudio }) else { return Permission::Denied };
    // SAFETY: a class method that only reads the system's record, from any thread.
    match unsafe { AVCaptureDevice::authorizationStatusForMediaType(audio) } {
        AVAuthorizationStatus::Authorized => Permission::Allowed,
        AVAuthorizationStatus::NotDetermined => Permission::NotAsked,
        _ => Permission::Denied,
    }
}

/// Calls `answered` on a thread of the system's. Asked again, the system answers at once with what was said before.
pub fn ask_for_microphone(answered: impl FnOnce(bool) + Send + 'static) {
    // SAFETY: as in `microphone_permission`.
    let Some(audio) = (unsafe { AVMediaTypeAudio }) else { return answered(false) };
    // The system calls the block once, but its type lets it call again, so the first call takes `answered` out.
    let answered = Mutex::new(Some(answered));
    let block = RcBlock::new(move |allowed: Bool| {
        if let Some(answered) = answered.lock().take() {
            answered(allowed.as_bool());
        }
    });
    // SAFETY: the block is kept by AVFoundation until it has called it, and takes only what's `Send`.
    unsafe { AVCaptureDevice::requestAccessForMediaType_completionHandler(audio, &block) };
}
