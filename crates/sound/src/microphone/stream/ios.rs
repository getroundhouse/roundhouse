//! The app's audio session chooses the physical input, and one audio unit hears whichever it routes to.

use std::ptr::NonNull;
use std::sync::Arc;
use std::time::{Duration, Instant};

use block2::RcBlock;
use objc2::rc::Retained;
use objc2::runtime::ProtocolObject;
use objc2_avf_audio::{
    AVAudioSession, AVAudioSessionCategoryOptions as Options, AVAudioSessionInterruptionNotification,
    AVAudioSessionInterruptionType, AVAudioSessionInterruptionTypeKey, AVAudioSessionMediaServicesWereLostNotification,
    AVAudioSessionPortDescription as Port, AVAudioSessionRouteChangeNotification, AVAudioSessionRouteChangeReasonKey,
    AVAudioSessionSetActiveOptions,
};
use objc2_foundation::{NSNotification, NSNotificationCenter, NSNumber, NSObjectProtocol, NSString};
use parking_lot::{Condvar, Mutex};

use super::hardware::{self, configure, kind, refused};
use super::processing::{Input, Processing};
use super::unit::Unit;
use crate::microphone::capture::check_opening;
use crate::microphone::{InputDevice, MicrophoneChoice, MicrophoneError, MicrophoneOptions, Microphones};
use crate::resample::Resampler;

// Allow a Bluetooth handoff from another device without leaving dictation waiting for a disconnected headset.
const HANDOFF_LIMIT: Duration = Duration::from_secs(2);
// Give the previous unit time to finish its subsecond shutdown, even on a busy device.
const RELEASE_LIMIT: Duration = Duration::from_secs(2);

pub(in crate::microphone) struct Stream {
    // Dropped in this order: the unit stops before the session lets go of the microphone.
    _unit: Unit,
    _session: Session,
}

struct Session {
    changes: flume::Receiver<()>,
    _interrupted: Observer,
    _lost: Observer,
    _changed: Observer,
    // Stop observing before releasing the route, which can itself post a notification.
    lease: Lease,
}

struct Lease {
    processing: Processing,
    requested: Option<MicrophoneChoice>,
}

// A finished transcript can arrive before the previous unit has finished shutting down.
static RELEASED: Condvar = Condvar::new();
static HELD: Mutex<Option<Held>> = Mutex::new(None);

struct Held {
    selected: bool,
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
            configure(&session, Processing::Remote, false, None)?;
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
    hardware::current(&shared()).map(|port| describe(&port))
}

/// What the session gives now. The unit keeps to this rate and these channels when the route changes.
fn input(session: &AVAudioSession) -> Result<InputDevice, MicrophoneError> {
    // SAFETY: getters of the app's session, which take calls from any thread.
    let (rate, channels) = unsafe { (session.sampleRate(), session.inputNumberOfChannels()) };
    let channels = u16::try_from(channels).ok().filter(|&channels| channels > 0).ok_or(MicrophoneError::Missing)?;
    Ok(InputDevice { name: None, sample_rate: hertz(rate), channels })
}

#[expect(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "a sample rate is a whole number, never below zero and far below 2^32"
)]
fn hertz(rate: f64) -> u32 {
    rate as u32
}

fn shared() -> Retained<AVAudioSession> {
    // SAFETY: the app's one session, which the system keeps for as long as the app runs.
    unsafe { AVAudioSession::sharedInstance() }
}

impl Stream {
    pub(in crate::microphone) fn open(
        rate: u32,
        mut options: MicrophoneOptions,
        closed: &flume::Receiver<()>,
        mut heard: impl FnMut(Vec<f32>) + Send + 'static,
        failed: impl FnMut(MicrophoneError) + Send + 'static,
    ) -> Result<(Self, InputDevice), MicrophoneError> {
        let failed = Arc::new(Mutex::new(failed));
        let open = |options: &MicrophoneOptions| {
            let failed = Arc::clone(&failed);
            Session::start(options, closed, move |error| (failed.lock())(error))
        };
        let mut session = open(&options)?;
        check_opening(closed)?;
        let mut device = input(&shared())?;
        let mut pending = None;
        if let Some(mic) = session.lease.requested.as_ref().filter(|mic| current().is_none_or(|port| port.id != mic.id))
        {
            let (send, receive) = super::route::pending();
            let unit = Unit::start(session.lease.processing, device.sample_rate, device.channels, receive)?;
            let until = Instant::now() + HANDOFF_LIMIT;
            super::route::wait(mic, current, &session.changes, closed, until)?;
            check_opening(closed)?;
            let active = hardware::current(&shared());
            let processing = session.lease.processing;
            if processing.for_start(None, active.as_deref().map(kind)) == processing {
                pending = Some((unit, send));
            } else {
                // The headset never arrived. Reopen on the system default before accepting any audio.
                drop(unit);
                drop(session);
                options.choice = None;
                session = open(&options)?;
                check_opening(closed)?;
                device = input(&shared())?;
            }
        }
        let processing = session.lease.processing;
        let mut resampler = Resampler::new(device.sample_rate, device.channels, rate);
        let receive = move |samples: &[f32]| heard(resampler.push(samples));
        let unit = if let Some((unit, send)) = pending {
            send.send(receive).map_err(|_| MicrophoneError::Interrupted)?;
            unit
        } else {
            Unit::start(processing, device.sample_rate, device.channels, receive)?
        };
        device.name = current().map(|mic| mic.name);
        hardware::report(&shared(), processing);
        Ok((Self { _unit: unit, _session: session }, device))
    }
}

impl Session {
    /// Calls `failed` for what ends a recording. A change of route doesn't, even one away from a chosen microphone:
    /// the recording goes on with whichever input the system moves to, so what's been said isn't lost.
    fn start(
        recording: &MicrophoneOptions,
        closed: &flume::Receiver<()>,
        failed: impl Fn(MicrophoneError) + Send + Sync + 'static,
    ) -> Result<Self, MicrophoneError> {
        // SAFETY: AVFAudio initializes the notification names once when loaded.
        let (Some(interrupt), Some(lost), Some(route)) = (unsafe {
            (
                AVAudioSessionInterruptionNotification,
                AVAudioSessionMediaServicesWereLostNotification,
                AVAudioSessionRouteChangeNotification,
            )
        }) else {
            return Err(MicrophoneError::Failed("can't observe the microphone".to_string()));
        };
        let failed = Arc::new(failed);
        let taken = Arc::clone(&failed);
        let interrupted = Observer::new(interrupt, move |notification| {
            if began(notification) {
                taken(MicrophoneError::Interrupted);
                tracing::warn!(name: "microphone.interrupted", "iOS interrupted the microphone");
            }
        });
        let lost = Observer::new(lost, move |_| {
            failed(MicrophoneError::Failed("the system's audio restarted".to_string()));
            tracing::warn!(name: "microphone.service_lost", "iOS lost its audio service");
        });
        let lease = Lease::take(recording, closed)?;
        let processing = lease.processing;
        let (notify, changes) = flume::bounded(1);
        let observer = Observer::new(route, move |notification| {
            let _ = notify.try_send(());
            // SAFETY: AVFAudio initializes the key once when loaded.
            let reason = number(notification, unsafe { AVAudioSessionRouteChangeReasonKey });
            tracing::info!(name: "microphone.route_changed", reason, "iOS changed the audio route");
            hardware::report(&shared(), processing);
        });
        Ok(Self { changes, _interrupted: interrupted, _lost: lost, _changed: observer, lease })
    }
}

impl Lease {
    fn take(recording: &MicrophoneOptions, closed: &flume::Receiver<()>) -> Result<Self, MicrophoneError> {
        let mut held = HELD.lock();
        let until = Instant::now() + RELEASE_LIMIT;
        while held.is_some() {
            check_opening(closed)?;
            if RELEASED.wait_until(&mut held, until).timed_out() && held.is_some() {
                return Err(MicrophoneError::Failed("the previous microphone is still in use".into()));
            }
        }
        check_opening(closed)?;
        let session = shared();
        let before = Settings::of(&session);
        let pause = recording.pause_media;
        configure(&session, Processing::Remote, pause, None)?;
        let ports = available(&session);
        let choice = recording.choice.as_ref();
        let selected = choice.and_then(|mic| find(&ports, mic)).map(kind);
        let initial = Processing::initial(selected, ports.iter().map(|p| kind(p)));
        if initial == Processing::Voice {
            configure(&session, initial, pause, selected)?;
        }
        check_opening(closed)?;
        // SAFETY: changes to the app's session are serialized by HELD.
        unsafe { session.setActive_error(true) }.map_err(|e| refused(&e))?;
        let mut active = Held { selected: false, _restore: before };
        check_opening(closed)?;
        let requested = choice.and_then(|mic| select(&session, mic));
        active.selected = requested.is_some();
        let input = hardware::current(&session);
        let processing = initial.for_start(requested, input.as_deref().map(kind));
        if initial != processing {
            configure(&session, processing, pause, requested)?;
        }
        *held = Some(active);
        Ok(Self { processing, requested: choice.filter(|_| requested.is_some()).cloned() })
    }
}

fn find<'a>(ports: &'a [Retained<Port>], mic: &MicrophoneChoice) -> Option<&'a Port> {
    mic.find(ports.iter().map(|port| (describe(port).id, &**port)), |_| true).ok()
}

/// If the preference is missing or refused, keep the input iOS chose.
fn select(session: &AVAudioSession, mic: &MicrophoneChoice) -> Option<Input> {
    let ports = available(session);
    let port = find(&ports, mic)?;
    // SAFETY: the port comes from the active session's current input list.
    unsafe { session.setPreferredInput_error(Some(port)) }.ok()?;
    Some(kind(port))
}

impl Drop for Lease {
    fn drop(&mut self) {
        *HELD.lock() = None;
        RELEASED.notify_all();
    }
}

impl Drop for Held {
    fn drop(&mut self) {
        let session = shared();
        if self.selected {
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
        let recording = opentelemetry::Context::current();
        let block = RcBlock::new(move |notification: NonNull<NSNotification>| {
            let _active = recording.clone().attach();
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

fn began(notification: &NSNotification) -> bool {
    // SAFETY: as in `Session::start`.
    let kind = number(notification, unsafe { AVAudioSessionInterruptionTypeKey });
    kind.is_some_and(|kind| AVAudioSessionInterruptionType(kind) == AVAudioSessionInterruptionType::Began)
}

fn number(notification: &NSNotification, key: Option<&NSString>) -> Option<usize> {
    let value = notification.userInfo()?.objectForKey(key?)?;
    Some(value.downcast::<NSNumber>().ok()?.unsignedIntegerValue())
}
