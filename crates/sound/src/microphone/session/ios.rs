//! CPAL exposes one logical iOS input. The app's audio session chooses the physical port behind it.

use std::ptr::NonNull;
use std::sync::Arc;
use std::time::{Duration, Instant};

use block2::RcBlock;
use cpal::traits::HostTrait as _;
use objc2::rc::Retained;
use objc2::runtime::ProtocolObject;
use objc2_avf_audio::{
    AVAudioSession, AVAudioSessionCategoryOptions as Options, AVAudioSessionCategoryPlayAndRecord,
    AVAudioSessionInterruptionNotification, AVAudioSessionInterruptionType, AVAudioSessionInterruptionTypeKey,
    AVAudioSessionModeDefault, AVAudioSessionPortBuiltInMic, AVAudioSessionPortDescription as Port,
    AVAudioSessionRouteChangeNotification, AVAudioSessionRouteChangeReason, AVAudioSessionRouteChangeReasonKey,
    AVAudioSessionSetActiveOptions,
};
use objc2_foundation::{NSError, NSNotification, NSNotificationCenter, NSNumber, NSObjectProtocol, NSString};
use parking_lot::Mutex;

use crate::microphone::capture::check_opening;
use crate::microphone::{MicrophoneChoice, MicrophoneError, MicrophoneOptions, Microphones};

pub(in crate::microphone) struct Session {
    _interrupted: Observer,
    _changed: Option<Observer>,
    // Stop observing before releasing the route, which can itself post a notification.
    _lease: Lease,
}

struct Lease;

/// How long a start waits for activation's route change. Long enough for a phone under load, and short enough that a
/// start iOS posts none for is held up only briefly.
const ACTIVATION_CHANGE: Duration = Duration::from_secs(1);

static HELD: Mutex<Option<Held>> = Mutex::new(None);

struct Held {
    count: usize,
    input: Option<String>,
    pause_media: bool,
    _restore: Settings,
}

struct Settings {
    category: String,
    mode: String,
    options: Options,
}

impl Microphones {
    /// Configure before the first route read. Reading earlier can leave Bluetooth inputs out of the list.
    /// Never activate just for the menu or change a session a recording is already using.
    pub fn list() -> Result<Self, MicrophoneError> {
        let session = shared();
        let held = HELD.lock();
        let _restore = if held.is_none() {
            let before = Settings::of(&session);
            configure(&session, options(false))?;
            Some(before)
        } else {
            None
        };
        let mut inputs = Vec::new();
        for port in available(&session) {
            let mic = describe(&port);
            if !mic.id.is_empty()
                && !mic.name.is_empty()
                && !inputs.iter().any(|other: &MicrophoneChoice| other.id == mic.id)
            {
                inputs.push(mic);
            }
        }
        // An inactive route doesn't predict the input iOS will choose when dictation starts.
        Ok(Self { default_name: None, inputs })
    }
}

fn available(session: &AVAudioSession) -> Vec<Retained<Port>> {
    // SAFETY: the session returns an immutable snapshot, read on this thread.
    unsafe { session.availableInputs() }.map_or_else(Vec::new, |ports| ports.iter().collect())
}

fn describe(port: &Port) -> MicrophoneChoice {
    // SAFETY: immutable properties read from a retained port on this thread.
    unsafe { MicrophoneChoice { id: port.UID().to_string(), name: port.portName().to_string() } }
}

fn current() -> Option<MicrophoneChoice> {
    // SAFETY: the session's current route and its inputs are immutable snapshots.
    let inputs = unsafe { shared().currentRoute().inputs() };
    inputs.firstObject().map(|port| describe(&port))
}

pub(in crate::microphone) fn name(_: &cpal::Device) -> Option<String> {
    current().map(|mic| mic.name)
}

fn shared() -> Retained<AVAudioSession> {
    // SAFETY: the app's one session, which the system keeps for as long as the app runs.
    unsafe { AVAudioSession::sharedInstance() }
}

fn options(pause_media: bool) -> Options {
    // Without the speaker, recording sends every app's sound to the earpiece, so music playing alongside goes quiet.
    let mut options = Options::AllowBluetoothA2DP | Options::AllowBluetoothHFP | Options::DefaultToSpeaker;
    if !pause_media {
        options |= Options::MixWithOthers;
    }
    if objc2::available!(ios = 26.0) {
        options |= Options::BluetoothHighQualityRecording;
    }
    options
}

fn configure(session: &AVAudioSession, options: Options) -> Result<(), MicrophoneError> {
    // SAFETY: AVFAudio initializes these constants once when loaded.
    let (Some(category), Some(mode)) = (unsafe { (AVAudioSessionCategoryPlayAndRecord, AVAudioSessionModeDefault) })
    else {
        return Err(MicrophoneError::Failed("this system can't record".to_string()));
    };
    // SAFETY: AVFAudio's constants and options for this OS, serialized by HELD.
    unsafe { session.setCategory_mode_options_error(category, mode, options) }.map_err(|e| refused(&e))
}

impl Session {
    pub(in crate::microphone) fn start(
        recording: &MicrophoneOptions,
        closed: &flume::Receiver<()>,
        failed: impl Fn(MicrophoneError) + Send + Sync + 'static,
    ) -> Result<(Self, cpal::Device), MicrophoneError> {
        // SAFETY: AVFAudio initializes the notification names once when loaded.
        let (Some(interrupt), Some(route)) =
            (unsafe { (AVAudioSessionInterruptionNotification, AVAudioSessionRouteChangeNotification) })
        else {
            return Err(MicrophoneError::Failed("can't observe the microphone".to_string()));
        };
        let failed = Arc::new(failed);
        let taken = Arc::clone(&failed);
        let interrupted = Observer::new(interrupt, move |notification| {
            if began(notification) {
                taken(MicrophoneError::Interrupted);
            }
        });
        let lease = Lease::take(recording, route, closed)?;
        let changed = if let Some(mic) = &recording.choice {
            let selected = mic.clone();
            let observer = Observer::new(route, move |_| {
                if !is_current(&selected) {
                    failed(MicrophoneError::Disconnected(selected.name.clone()));
                }
            });
            // Close the gap between selecting a port and subscribing to subsequent changes.
            if !is_current(mic) {
                return Err(MicrophoneError::Disconnected(mic.name.clone()));
            }
            Some(observer)
        } else {
            None
        };
        let device = cpal::default_host().default_input_device().ok_or(MicrophoneError::Missing)?;
        Ok((Self { _interrupted: interrupted, _changed: changed, _lease: lease }, device))
    }
}

impl Lease {
    fn take(
        recording: &MicrophoneOptions,
        route: &NSString,
        closed: &flume::Receiver<()>,
    ) -> Result<Self, MicrophoneError> {
        let choice = recording.choice.as_ref();
        let pause_media = recording.pause_media;
        let mut held = HELD.lock();
        check_opening(closed)?;
        if let Some(active) = held.as_mut() {
            if active.pause_media != pause_media || active.input.as_deref() != choice.map(|mic| mic.id.as_str()) {
                return Err(MicrophoneError::Failed("another recording is using different audio settings".into()));
            }
            active.count += 1;
            return Ok(Self);
        }
        let session = shared();
        let before = Settings::of(&session);
        // CPAL ends a stream that hears a category change, and iOS can post activation's before or after `setActive`
        // returns. So listen from before the category is set, and build no stream until the change has arrived.
        let (notify, recategorized) = flume::bounded(1);
        let _observer = Observer::new(route, move |notification| {
            if category_changed(notification) {
                let _ = notify.try_send(());
            }
        });
        configure(&session, options(pause_media))?;
        if let Some(mic) = choice {
            let port = find(&session, mic)?;
            // Hands-free takes precedence over stereo when both are allowed, even with the phone's mic.
            // SAFETY: the constant and port type are immutable strings.
            let built_in = unsafe { AVAudioSessionPortBuiltInMic.is_some_and(|kind| *port.portType() == *kind) };
            if built_in {
                configure(&session, options(pause_media) - Options::AllowBluetoothHFP)?;
            }
        }
        check_opening(closed)?;
        // SAFETY: changes to the app's session are serialized by HELD.
        unsafe { session.setActive_error(true) }.map_err(|e| refused(&e))?;
        let active = Held { count: 1, pause_media, input: choice.map(|mic| mic.id.clone()), _restore: before };
        super::route::changed(&recategorized, closed, Instant::now() + ACTIVATION_CHANGE)?;
        if let Some(mic) = choice {
            select(&session, mic, route, closed)?;
        }
        *held = Some(active);
        Ok(Self)
    }
}

fn find(session: &AVAudioSession, mic: &MicrophoneChoice) -> Result<Retained<Port>, MicrophoneError> {
    mic.find(available(session).into_iter().map(|port| (describe(&port).id, port)), |_| true)
}

fn is_current(mic: &MicrophoneChoice) -> bool {
    current().is_some_and(|port| port.id == mic.id)
}

fn select(
    session: &AVAudioSession,
    mic: &MicrophoneChoice,
    route: &NSString,
    closed: &flume::Receiver<()>,
) -> Result<(), MicrophoneError> {
    let port = find(session, mic)?;
    let (notify, changes) = flume::bounded(1);
    let _observer = Observer::new(route, move |_| {
        let _ = notify.try_send(());
    });
    check_opening(closed)?;
    // SAFETY: the port comes from this session's current list, after activation.
    unsafe { session.setPreferredInput_error(Some(&port)) }
        .map_err(|_| MicrophoneError::Disconnected(mic.name.clone()))?;
    // iOS can accept a preference without routing to it. Never start on a different input.
    let until = Instant::now() + Duration::from_secs(2);
    super::route::wait(mic, current, &changes, closed, until)
}

impl Drop for Lease {
    fn drop(&mut self) {
        let mut held = HELD.lock();
        if let Some(active) = held.as_mut() {
            active.count -= 1;
            if active.count == 0 {
                *held = None;
            }
        }
    }
}

impl Drop for Held {
    fn drop(&mut self) {
        let session = shared();
        if self.input.is_some() {
            // SAFETY: the session is active. Clear the preference so a later default recording follows iOS.
            let _ = unsafe { session.setPreferredInput_error(None) };
        }
        let others = AVAudioSessionSetActiveOptions::NotifyOthersOnDeactivation;
        // SAFETY: the last stream has stopped or opening failed. Settings restores the category after deactivation.
        let _ = unsafe { session.setActive_withOptions_error(false, others) };
    }
}

struct Observer(Retained<ProtocolObject<dyn NSObjectProtocol>>);

impl Observer {
    fn new(name: &NSString, receive: impl Fn(&NSNotification) + Send + Sync + 'static) -> Self {
        let block = RcBlock::new(move |notification: NonNull<NSNotification>| {
            // SAFETY: the center passes a notification that lives for as long as the block runs.
            receive(unsafe { notification.as_ref() });
        });
        let center = NSNotificationCenter::defaultCenter();
        // SAFETY: the block takes only Send and Sync values, and the center retains it until removal.
        Self(unsafe { center.addObserverForName_object_queue_usingBlock(Some(name), None, None, &block) })
    }
}

impl Drop for Observer {
    fn drop(&mut self) {
        // SAFETY: this is the token obtained from this notification center.
        unsafe { NSNotificationCenter::defaultCenter().removeObserver(self.0.as_ref()) };
    }
}

impl Settings {
    fn of(session: &AVAudioSession) -> Self {
        // SAFETY: getters of the app's session, which take calls from any thread.
        let (category, mode, options) = unsafe { (session.category(), session.mode(), session.categoryOptions()) };
        Self { category: category.to_string(), mode: mode.to_string(), options }
    }
}

impl Drop for Settings {
    fn drop(&mut self) {
        let session = shared();
        let (category, mode) = (NSString::from_str(&self.category), NSString::from_str(&self.mode));
        // SAFETY: settings the session gave, so it takes them back.
        let _ = unsafe { session.setCategory_mode_options_error(&category, &mode, self.options) };
    }
}

fn refused(error: &NSError) -> MicrophoneError {
    MicrophoneError::Failed(error.localizedDescription().to_string())
}

fn began(notification: &NSNotification) -> bool {
    // SAFETY: as in `Session::start`.
    let kind = number(notification, unsafe { AVAudioSessionInterruptionTypeKey });
    kind.is_some_and(|kind| AVAudioSessionInterruptionType(kind) == AVAudioSessionInterruptionType::Began)
}

fn category_changed(notification: &NSNotification) -> bool {
    // SAFETY: as in `Session::start`.
    let reason = number(notification, unsafe { AVAudioSessionRouteChangeReasonKey });
    reason.is_some_and(|reason| {
        AVAudioSessionRouteChangeReason(reason) == AVAudioSessionRouteChangeReason::CategoryChange
    })
}

fn number(notification: &NSNotification, key: Option<&NSString>) -> Option<usize> {
    let value = notification.userInfo()?.objectForKey(key?)?;
    Some(value.downcast::<NSNumber>().ok()?.unsignedIntegerValue())
}
