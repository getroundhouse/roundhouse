use sound::MicrophoneError;

use crate::dictation::buffer::{Buffer, MAX_SAMPLES};
use crate::dictation::recording::Input;

#[test]
fn a_full_buffer_that_stops_or_loses_its_microphone_keeps_its_audio_in_order_and_refuses_later_audio() {
    for lost in [false, true] {
        let buffer = Buffer::new(None);
        buffer.audio(vec![0.1; MAX_SAMPLES - 1]);
        buffer.audio(vec![0.2]);

        buffer.end(if lost { Input::Lost(MicrophoneError::Interrupted) } else { Input::Stop });
        buffer.audio(vec![0.3]);

        assert!(!buffer.accepting());
        assert!(matches!(buffer.next(), Input::Audio(audio) if audio == vec![0.1; MAX_SAMPLES - 1]));
        assert!(matches!(buffer.next(), Input::Audio(audio) if audio == [0.2]));
        let ending = buffer.next();
        assert!(matches!((&ending, lost), (Input::Stop, false) | (Input::Lost(MicrophoneError::Interrupted), true)));
    }
}

#[test]
fn consumed_audio_releases_capacity_and_overflow_discards_the_backlog() {
    let buffer = Buffer::new(None);
    buffer.audio(vec![0.1; MAX_SAMPLES]);
    assert!(matches!(buffer.next(), Input::Audio(audio) if audio.len() == MAX_SAMPLES));
    buffer.audio(vec![0.2; MAX_SAMPLES]);
    assert!(buffer.accepting());

    buffer.audio(vec![0.3]);

    assert!(!buffer.accepting());
    assert!(matches!(buffer.next(), Input::Backlog));
}
