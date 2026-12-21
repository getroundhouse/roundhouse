use std::sync::Arc;

use sound::{InputDevice, MicrophoneError};

use super::support::{KEEP, SCRIPT, finals, the_rest};
use super::watched::{Gate, Watch, Watched};
use crate::dictation::buffer::{Buffer, MAX_SAMPLES};
use crate::dictation::capture::{Capture, Open, Opened};
use crate::dictation::recording::Input;
use crate::fake::FakeEngine;
use crate::{AudioIn, Dictation, DictationError, Ending, Engine, EngineError, Hints, Update};

struct Microphone(flume::Sender<()>);

impl Drop for Microphone {
    fn drop(&mut self) {
        let _ = self.0.send(());
    }
}

fn capture() -> (Open, flume::Receiver<Buffer>, flume::Receiver<()>) {
    let (started, audio) = flume::bounded(1);
    let (closed, gone) = flume::bounded(1);
    let open: Open = Arc::new(move |buffer, _| {
        started.send(buffer).unwrap();
        Ok(Opened { resource: Box::new(Microphone(closed.clone())), device: device() })
    });
    (open, audio, gone)
}

fn default_microphone() -> AudioIn {
    AudioIn::Microphone(sound::MicrophoneOptions::default())
}

fn device() -> InputDevice {
    InputDevice { name: Some("Studio Display Microphone".to_string()), sample_rate: 48_000, channels: 1 }
}

#[test]
fn a_recording_says_which_device_it_hears_first() {
    let engine = FakeEngine::new(SCRIPT);
    let words = engine.saying("fix the test");
    let (capture, audio, _gone) = capture();
    let dictation =
        Dictation::with_capture(move || Ok(Box::new(engine.clone()) as Box<dyn Engine>), KEEP, capture).unwrap();
    let (recording, updates) = dictation.record(default_microphone(), Hints::default(), crate::Language::Auto);
    audio.recv_timeout(waiting::LIMIT).unwrap().audio(words);

    // The fake can feed audio before opening returns. Stopping then would cancel the device announcement.
    assert_eq!(updates.recv_timeout(waiting::LIMIT).unwrap(), Update::Opened(device()));
    recording.stop();

    let rest = the_rest(&updates);
    assert!(!rest.iter().any(|u| matches!(u, Update::Opened(_))), "{rest:?}");
    assert_eq!(finals(&rest), ["Fix the test."]);
}

#[test]
fn a_microphone_that_stops_by_itself_has_what_was_said_into_it_heard_before_the_recording_fails() {
    let engine = FakeEngine::new(SCRIPT);
    let words = engine.saying("fix the test. / run it");
    let (capture, audio, gone) = capture();
    let dictation =
        Dictation::with_capture(move || Ok(Box::new(engine.clone()) as Box<dyn Engine>), KEEP, capture).unwrap();
    let (_recording, updates) = dictation.record(default_microphone(), Hints::default(), crate::Language::Auto);
    let audio = audio.recv_timeout(waiting::LIMIT).unwrap();
    audio.audio(words.clone());

    audio.end(Input::Lost(MicrophoneError::Interrupted));
    audio.audio(words);

    let updates = the_rest(&updates);
    assert_eq!(finals(&updates), ["Fix the test.", "Run it."]);
    assert_eq!(updates.last(), Some(&Update::Failed(DictationError::Microphone(MicrophoneError::Interrupted))));
    gone.recv_timeout(waiting::LIMIT).expect("a microphone that stopped is let go of");
}

#[test]
fn stop_and_drop_release_capture_while_the_model_is_loading() {
    for stop in [true, false] {
        let engine = FakeEngine::new(SCRIPT);
        let words = engine.saying("fix the test");
        let (gate, reached, release) = Gate::new();
        let (capture, audio, gone) = capture();
        let dictation = Dictation::with_capture(
            move || {
                gate.pass();
                Ok(Box::new(engine.clone()) as Box<dyn Engine>)
            },
            KEEP,
            capture,
        )
        .unwrap();
        let (recording, updates) = dictation.record(default_microphone(), Hints::default(), crate::Language::Auto);
        let audio = audio.recv_timeout(waiting::LIMIT).unwrap();
        reached.recv_timeout(waiting::LIMIT).unwrap();
        audio.audio(words.clone());

        if stop {
            recording.stop();
        } else {
            drop(recording);
        }

        gone.recv_timeout(waiting::LIMIT).expect("capture ends before loading resumes");
        audio.audio(words);
        drop(release);
        let updates = the_rest(&updates);
        if stop {
            assert_eq!(finals(&updates), ["Fix the test."]);
            assert_eq!(updates.last(), Some(&Update::Ended(Ending::Heard)));
        } else {
            assert_eq!(updates, [Update::Opened(device())], "cancelled audio is not recognized");
        }
    }
}

#[test]
fn stop_and_cancel_release_capture_while_inference_is_blocked() {
    for stop in [true, false] {
        let engine = FakeEngine::new(SCRIPT);
        let words = engine.saying("fix the test. / run it");
        let (gate, reached, release) = Gate::new();
        let (watch, _) = Watch::new();
        let (capture, audio, gone) = capture();
        let dictation = Dictation::with_capture(
            move || {
                Ok(Box::new(Watched { engine: engine.clone(), watch: watch.clone(), gate: Some(gate.clone()) })
                    as Box<dyn Engine>)
            },
            KEEP,
            capture,
        )
        .unwrap();
        let (recording, updates) = dictation.record(default_microphone(), Hints::default(), crate::Language::Auto);
        let audio = audio.recv_timeout(waiting::LIMIT).unwrap();
        audio.audio(words);
        reached.recv_timeout(waiting::LIMIT).unwrap();

        if stop {
            recording.stop();
        } else {
            recording.cancel();
        }

        gone.recv_timeout(waiting::LIMIT).expect("capture ends before inference resumes");
        drop(release);
        let updates = the_rest(&updates);
        if stop {
            assert_eq!(updates.last(), Some(&Update::Ended(Ending::Heard)));
            assert_eq!(finals(&updates), ["Fix the test.", "Run it."]);
        } else {
            assert!(
                !updates.iter().any(|u| matches!(u, Update::Transcript { final_text: Some(_), .. } | Update::Ended(_))),
                "{updates:?}"
            );
        }
    }
}

#[test]
fn overflow_and_device_failure_release_capture_while_the_model_is_blocked() {
    for overflow in [true, false] {
        let (gate, reached, release) = Gate::new();
        let (capture, audio, gone) = capture();
        let dictation = Dictation::with_capture(
            move || {
                gate.pass();
                Ok(Box::new(FakeEngine::new(SCRIPT)) as Box<dyn Engine>)
            },
            KEEP,
            capture,
        )
        .unwrap();
        let (_recording, updates) = dictation.record(default_microphone(), Hints::default(), crate::Language::Auto);
        let audio = audio.recv_timeout(waiting::LIMIT).unwrap();
        reached.recv_timeout(waiting::LIMIT).unwrap();

        let expected = if overflow {
            audio.audio(vec![0.0; MAX_SAMPLES]);
            audio.audio(vec![0.1]);
            DictationError::AudioBacklog
        } else {
            audio.end(Input::Lost(MicrophoneError::Missing));
            DictationError::Microphone(MicrophoneError::Missing)
        };

        gone.recv_timeout(waiting::LIMIT).expect("failed capture doesn't wait for the model");
        drop(release);
        assert_eq!(the_rest(&updates), [Update::Opened(device()), Update::Failed(expected)]);
    }
}

#[test]
fn a_model_error_releases_capture_without_the_recording_handle_being_dropped() {
    for loading in [true, false] {
        let engine = FakeEngine::new(SCRIPT).failing();
        let words = engine.saying("fix the test. / run it");
        let (capture, audio, gone) = capture();
        let dictation = Dictation::with_capture(
            move || {
                if loading {
                    Err(EngineError("failed to load".to_string()))
                } else {
                    Ok(Box::new(engine.clone()) as Box<dyn Engine>)
                }
            },
            KEEP,
            capture,
        )
        .unwrap();
        let (_recording, updates) = dictation.record(default_microphone(), Hints::default(), crate::Language::Auto);
        let audio = audio.recv_timeout(waiting::LIMIT).unwrap();

        audio.audio(words);

        assert!(matches!(the_rest(&updates).last(), Some(Update::Failed(DictationError::Engine(_)))));
        gone.recv_timeout(waiting::LIMIT).expect("a failed model releases its microphone");
        assert!(!audio.accepting());
    }
}

#[test]
fn a_recording_ended_before_capture_starts_never_opens_the_microphone() {
    for ending in [Input::Stop, Input::Cancel] {
        let buffer = Buffer::new(None);
        buffer.end(ending);

        let (_capture, device) = Capture::start(
            buffer,
            sound::MicrophoneOptions::default(),
            Arc::new(|_, _| panic!("an ended recording must not open capture")),
        )
        .unwrap();
        assert_eq!(device, None);
    }
}

#[test]
fn ending_while_the_microphone_opens_neither_announces_it_nor_reports_an_interruption() {
    for interrupted in [true, false] {
        let open: Open = Arc::new(move |buffer, _| {
            buffer.end(if interrupted { Input::Cancel } else { Input::Stop });
            if interrupted {
                return Err(MicrophoneError::Interrupted.into());
            }
            Ok(Opened { resource: Box::new(()), device: device() })
        });
        let (_capture, device) = Capture::start(Buffer::new(None), sound::MicrophoneOptions::default(), open).unwrap();
        assert_eq!(device, None);
    }
}

#[test]
fn recording_and_keeping_a_copy_pass_the_current_choice_to_capture() {
    let options = sound::MicrophoneOptions {
        choice: Some(sound::MicrophoneChoice { id: "usb:1".into(), name: "Desk".into() }),
        pause_media: true,
    };
    let (sent, requests) = flume::unbounded();
    let capture: Open = Arc::new(move |_, input| {
        sent.send(input).unwrap();
        Ok(Opened { resource: Box::new(()), device: device() })
    });
    let dictation = Dictation::with_capture(|| Ok(Box::new(FakeEngine::new(SCRIPT))), KEEP, capture).unwrap();

    let copy = dictation.record_copying(AudioIn::Microphone(options.clone()), Hints::default(), crate::Language::Auto);
    assert_eq!(requests.recv_timeout(waiting::LIMIT).unwrap(), options);
    copy.recording.stop();
    let (_recording, _updates) = dictation.record(default_microphone(), Hints::default(), crate::Language::Auto);
    assert_eq!(requests.recv_timeout(waiting::LIMIT).unwrap(), sound::MicrophoneOptions::default());
}
