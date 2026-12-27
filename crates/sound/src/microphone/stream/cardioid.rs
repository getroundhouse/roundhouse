//! Prefer directional mono on the input iOS already chose. Pinning a port here could take over from a headset.

use objc2::rc::Retained;
use objc2_avf_audio::{
    AVAudioSession, AVAudioSessionDataSourceDescription as Source, AVAudioSessionOrientationFront,
    AVAudioSessionPolarPatternCardioid, AVAudioSessionPortBuiltInMic, AVAudioSessionPortDescription as Port,
};
use objc2_foundation::NSString;

pub(super) fn built_in(port: &Port) -> bool {
    // SAFETY: the constant and port type are immutable strings.
    unsafe { AVAudioSessionPortBuiltInMic.is_some_and(|kind| *port.portType() == *kind) }
}

fn front(source: &Source) -> bool {
    // SAFETY: the orientation and AVFAudio constant are immutable strings.
    unsafe { source.orientation().as_deref() == Some(AVAudioSessionOrientationFront) }
}

pub(super) struct Preference {
    port: Retained<Port>,
    source: Retained<Source>,
    previous_source: Option<Retained<Source>>,
    previous_pattern: Option<String>,
}

impl Preference {
    /// An unsupported or refused preference leaves dictation on the system default.
    pub(super) fn request(session: &AVAudioSession) -> Option<Self> {
        // SAFETY: HELD serializes access to the active port and its sources until the last recording ends.
        let port = unsafe { session.currentRoute().inputs() }.firstObject().filter(|port| built_in(port))?;
        // SAFETY: the source comes from this port, and the pattern from AVFAudio.
        let (sources, pattern) = unsafe { (port.dataSources()?, AVAudioSessionPolarPatternCardioid) };
        let source = sources.iter().filter(|source| front(source)).find(|source| {
            // SAFETY: immutable list for this retained source.
            unsafe { source.supportedPolarPatterns() }.is_some_and(|patterns| patterns.containsObject(pattern))
        })?;
        // SAFETY: read both preferences before changing either under HELD.
        let (previous_source, previous_pattern) =
            unsafe { (port.preferredDataSource(), source.preferredPolarPattern().map(|value| value.to_string())) };
        // SAFETY: this source supports the pattern. Drop restores it even if selecting the source fails.
        unsafe { source.setPreferredPolarPattern_error(Some(pattern)) }.ok()?;
        let preference = Self { port, source, previous_source, previous_pattern };
        // SAFETY: the source belongs to this port. This never asks iOS to change the input port.
        unsafe { preference.port.setPreferredDataSource_error(Some(&preference.source)) }.ok()?;
        Some(preference)
    }
}

impl Drop for Preference {
    fn drop(&mut self) {
        let pattern = self.previous_pattern.as_deref().map(NSString::from_str);
        // SAFETY: these preferences came from this source and port. HELD still guards the active session.
        let _ = unsafe { self.source.setPreferredPolarPattern_error(pattern.as_deref()) };
        // SAFETY: as above, and nil clears the preference.
        let _ = unsafe { self.port.setPreferredDataSource_error(self.previous_source.as_deref()) };
    }
}

/// A successful request doesn't tell us what iOS actually selected.
pub(super) fn report(session: &AVAudioSession) {
    // SAFETY: read a fresh route snapshot on this thread.
    let Some(port) = (unsafe { session.currentRoute().inputs() }).firstObject() else { return };
    let built_in = built_in(&port);
    // SAFETY: the port belongs to this snapshot. Only built-in microphones offer selectable patterns.
    let source = if built_in { unsafe { port.selectedDataSource() } } else { None };
    let front = source.as_deref().map(front);
    // SAFETY: the retained source and AVFAudio constant live through the comparison.
    let cardioid = source.and_then(|source| unsafe {
        source.selectedPolarPattern().map(|pattern| *pattern == *AVAudioSessionPolarPatternCardioid)
    });
    tracing::info!(name: "microphone.input_pattern", built_in, front, cardioid, "iOS selected the microphone input");
}
