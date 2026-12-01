//! An iPhone's or an iPad's audio session, which the app shares with every other app that plays or records. It's set
//! to record while any microphone is heard, which silences what else is playing, and once none is, it's let go of,
//! telling the app that was playing that it can go on, and set back as it was, so what the app plays after is heard.
//! The session is the app's alone, so microphones that overlap, such as one still closing as the next opens, share it.

use std::ptr::NonNull;

use block2::RcBlock;
use objc2::rc::Retained;
use objc2::runtime::ProtocolObject;
use objc2_avf_audio::{
    AVAudioSession, AVAudioSessionCategoryOptions, AVAudioSessionCategoryRecord,
    AVAudioSessionInterruptionNotification, AVAudioSessionInterruptionType, AVAudioSessionInterruptionTypeKey,
    AVAudioSessionSetActiveOptions,
};
use objc2_foundation::{NSError, NSNotification, NSNotificationCenter, NSNumber, NSObjectProtocol, NSString};
use parking_lot::Mutex;

use crate::microphone::MicrophoneError;

/// The app's audio session, set to record, until this and every other is dropped.
pub(in crate::microphone) struct Session {
    /// What the notification center calls when the system interrupts the session.
    interrupted: Retained<ProtocolObject<dyn NSObjectProtocol>>,
}

/// The sessions there are, while there's one.
static HELD: Mutex<Option<Held>> = Mutex::new(None);

struct Held {
    count: usize,
    /// How the session was set before the first, which the last sets it back to, since a category outlives the
    /// session's being active.
    before: Settings,
}

/// How a session is set: its category, its mode and their options. The category and the mode are kept as text, since
/// the system's strings can't be kept in a `static`, and made into strings again to set the session back.
struct Settings {
    category: String,
    mode: String,
    options: AVAudioSessionCategoryOptions,
}

impl Session {
    /// Sets the session to record and makes it active, unless another `Session` has. `taken` is called, on a thread of
    /// the system's, if the system then interrupts it, such as for a call, which stops the microphone until it's over.
    pub(in crate::microphone) fn start(taken: impl Fn() + Send + Sync + 'static) -> Result<Self, MicrophoneError> {
        // SAFETY: the app's one session, which the system makes and keeps for as long as the app runs.
        let session = unsafe { AVAudioSession::sharedInstance() };
        // SAFETY: AVFAudio's constants, which it sets once as it loads and never changes.
        let (record, name) = unsafe { (AVAudioSessionCategoryRecord, AVAudioSessionInterruptionNotification) };
        let (Some(record), Some(name)) = (record, name) else {
            return Err(MicrophoneError::Failed("this system can't record".to_string()));
        };
        let mut held = HELD.lock();
        if let Some(held) = held.as_mut() {
            held.count += 1;
        } else {
            let before = Settings::of(&session);
            // SAFETY: the category is AVFAudio's own.
            unsafe { session.setCategory_error(record) }.map_err(|e| refused(&e))?;
            // SAFETY: a method of the app's session, which takes calls from any thread.
            if let Err(error) = unsafe { session.setActive_error(true) } {
                before.set_back(&session);
                return Err(refused(&error));
            }
            *held = Some(Held { count: 1, before });
        }
        drop(held);
        let block = RcBlock::new(move |notification: NonNull<NSNotification>| {
            // SAFETY: the center passes a notification that lives for as long as the block runs.
            if began(unsafe { notification.as_ref() }) {
                taken();
            }
        });
        let center = NSNotificationCenter::defaultCenter();
        // SAFETY: the block takes only what's `Send` and `Sync`, and the center keeps it until `drop` removes it.
        let interrupted = unsafe { center.addObserverForName_object_queue_usingBlock(Some(name), None, None, &block) };
        Ok(Self { interrupted })
    }
}

impl Drop for Session {
    fn drop(&mut self) {
        // SAFETY: the observer the center gave as it was added, which it hasn't removed.
        unsafe { NSNotificationCenter::defaultCenter().removeObserver(self.interrupted.as_ref()) };
        let mut held = HELD.lock();
        if let Some(others) = held.as_mut().filter(|held| held.count > 1) {
            others.count -= 1;
            return;
        }
        let Some(Held { before, .. }) = held.take() else { return };
        // SAFETY: as in `start`.
        let session = unsafe { AVAudioSession::sharedInstance() };
        let others = AVAudioSessionSetActiveOptions::NotifyOthersOnDeactivation;
        // Failing leaves the session active, which only keeps what was playing from going on by itself, and nothing
        // here could do better.
        // SAFETY: every microphone's stream has stopped, as each `Microphone` drops its stream before its session.
        let _ = unsafe { session.setActive_withOptions_error(false, others) };
        before.set_back(&session);
    }
}

impl Settings {
    /// How `session` is set now.
    fn of(session: &AVAudioSession) -> Self {
        // SAFETY: getters of the app's session, which take calls from any thread.
        let (category, mode, options) = unsafe { (session.category(), session.mode(), session.categoryOptions()) };
        Self { category: category.to_string(), mode: mode.to_string(), options }
    }

    /// Sets `session` back to these.
    fn set_back(&self, session: &AVAudioSession) {
        // Failing leaves the session set to record, so what the app plays next is silent until something sets it
        // again, and nothing here could do better.
        let (category, mode) = (NSString::from_str(&self.category), NSString::from_str(&self.mode));
        // SAFETY: settings the session gave, so they're its own.
        let _ = unsafe { session.setCategory_mode_options_error(&category, &mode, self.options) };
    }
}

/// Why the system wouldn't record.
fn refused(error: &NSError) -> MicrophoneError {
    MicrophoneError::Failed(error.localizedDescription().to_string())
}

/// Whether `notification` says an interruption began, rather than ended.
fn began(notification: &NSNotification) -> bool {
    // SAFETY: as in `Session::start`.
    let Some(key) = (unsafe { AVAudioSessionInterruptionTypeKey }) else { return false };
    let kind = notification.userInfo().and_then(|info| info.objectForKey(key));
    let kind = kind.and_then(|kind| kind.downcast::<NSNumber>().ok());
    kind.is_some_and(|kind| {
        AVAudioSessionInterruptionType(kind.unsignedIntegerValue()) == AVAudioSessionInterruptionType::Began
    })
}
