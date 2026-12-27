//! The active input can change without changing the unit that delivers its samples.

use objc2::rc::Retained;
use objc2_avf_audio::{
    AVAudioSession, AVAudioSessionCategoryOptions as Options, AVAudioSessionCategoryPlayAndRecord,
    AVAudioSessionModeDefault, AVAudioSessionModeVoiceChat, AVAudioSessionPortBuiltInMic,
    AVAudioSessionPortBuiltInSpeaker, AVAudioSessionPortDescription as Port,
};
use objc2_foundation::NSError;

use super::processing::{Input, Processing};
use crate::microphone::MicrophoneError;

pub(super) fn kind(port: &Port) -> Input {
    // SAFETY: the port's type is immutable.
    if unsafe { AVAudioSessionPortBuiltInMic.is_some_and(|kind| *port.portType() == *kind) } {
        Input::BuiltIn
    } else {
        Input::External
    }
}

pub(super) fn current(session: &AVAudioSession) -> Option<Retained<Port>> {
    // SAFETY: inputs is an immutable snapshot of the route.
    unsafe { session.currentRoute().inputs().firstObject() }
}

pub(super) fn configure(
    session: &AVAudioSession,
    processing: Processing,
    pause_media: bool,
    selected: Option<Input>,
) -> Result<(), MicrophoneError> {
    // Without the speaker, iOS can send all apps' audio to the earpiece.
    let mut options = Options::DefaultToSpeaker | Options::AllowBluetoothA2DP;
    // Hands-free takes precedence over stereo when both are allowed, even with a built-in mic preference.
    if selected != Some(Input::BuiltIn) {
        options |= Options::AllowBluetoothHFP;
    }
    if !pause_media {
        options |= Options::MixWithOthers;
    }
    if processing == Processing::Remote && objc2::available!(ios = 26.0) {
        options |= Options::BluetoothHighQualityRecording;
    }
    // SAFETY: AVFAudio initializes these constants once when loaded.
    let (category, mode) = unsafe {
        let mode = match processing {
            Processing::Remote => AVAudioSessionModeDefault,
            Processing::Voice => AVAudioSessionModeVoiceChat,
        };
        (AVAudioSessionCategoryPlayAndRecord, mode)
    };
    let (Some(category), Some(mode)) = (category, mode) else {
        return Err(MicrophoneError::Failed("this system can't record".to_string()));
    };
    // SAFETY: AVFAudio's constants and options for this OS, serialized by HELD.
    unsafe { session.setCategory_mode_options_error(category, mode, options) }.map_err(|e| refused(&e))
}

pub(super) fn refused(error: &NSError) -> MicrophoneError {
    tracing::warn!(name: "microphone.session_failed", code = error.code(), "iOS refused the audio session");
    MicrophoneError::Failed(error.localizedDescription().to_string())
}

pub(super) fn report(session: &AVAudioSession, processing: Processing) {
    // SAFETY: read properties from a retained route snapshot. The Bluetooth extension requires iOS 26.
    let (built_in, speaker, high_quality, voice_chat, mixing) = unsafe {
        let route = session.currentRoute();
        let input = route.inputs().firstObject();
        let built_in = input.as_deref().map(|port| kind(port) == Input::BuiltIn);
        let speaker = route
            .outputs()
            .firstObject()
            .map(|port| AVAudioSessionPortBuiltInSpeaker.is_some_and(|speaker| *port.portType() == *speaker));
        let high_quality = if objc2::available!(ios = 26.0) {
            input.and_then(|p| p.bluetoothMicrophoneExtension()).map(|b| b.highQualityRecording().isEnabled())
        } else {
            None
        };
        let voice_chat = AVAudioSessionModeVoiceChat.is_some_and(|mode| *session.mode() == *mode);
        (built_in, speaker, high_quality, voice_chat, session.categoryOptions().contains(Options::MixWithOthers))
    };
    tracing::info!(
        name: "microphone.input_route",
        built_in, speaker, high_quality, voice_chat, mixing, voice_unit = processing == Processing::Voice,
        "Read the active iOS microphone route"
    );
}
