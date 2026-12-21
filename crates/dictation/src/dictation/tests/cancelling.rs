use flume::RecvTimeoutError;

use super::support::{KEEP, SCRIPT, dictation, feed, finalized, hearing, the_rest, until};
use super::watched::{Gate, Watch, Watched};
use crate::dictation::{Dictation, Update};
use crate::fake::FakeEngine;
use crate::{AudioIn, Engine, EngineError};

#[test]
fn a_cancelled_recording_says_nothing_more() {
    let engine = FakeEngine::new(SCRIPT);
    let audio = engine.saying("fix the test. / run it");
    let dictation = dictation(engine);
    let (recording, updates) = dictation.record(AudioIn::Fed, crate::Hints::default(), crate::Language::Auto);
    feed(&recording, &audio);
    until(&updates, &finalized("Fix the test.", "run"));

    recording.cancel();

    let rest = the_rest(&updates);
    assert!(
        !rest.iter().any(|u| matches!(u, Update::Transcript { final_text: Some(_), .. } | Update::Ended(_))),
        "{rest:?}"
    );
    assert_eq!(
        updates.recv_timeout(waiting::LIMIT),
        Err(RecvTimeoutError::Disconnected),
        "the recording's channel closes"
    );
}

#[test]
fn a_recording_cancelled_while_the_engine_loads_is_not_heard_and_says_nothing_of_how_loading_went() {
    for loads in [true, false] {
        let engine = FakeEngine::new(SCRIPT);
        let audio = engine.saying("fix the test. / run it");
        let ((gate, at_gate, open), (watch, _)) = (Gate::new(), Watch::new());
        let watched = watch.clone();
        let load = move || {
            gate.pass();
            if !loads {
                return Err(EngineError("not downloaded".to_string()));
            }
            Ok(Box::new(Watched { engine: engine.clone(), watch: watched.clone(), gate: None }) as Box<dyn Engine>)
        };
        let dictation = Dictation::start(load, KEEP).unwrap();
        let (recording, updates) = dictation.record(AudioIn::Fed, crate::Hints::default(), crate::Language::Auto);
        at_gate.recv_timeout(waiting::LIMIT).unwrap();
        feed(&recording, &audio);

        recording.cancel();
        open.send(()).unwrap();

        assert_eq!(updates.recv_timeout(waiting::LIMIT), Err(RecvTimeoutError::Disconnected), "loads: {loads}");
        assert_eq!(watch.listened(), 0, "not even started on");
    }
}

#[test]
fn cancelling_discards_the_running_sentence_and_every_sentence_waiting_behind_it() {
    let engine = FakeEngine::new(SCRIPT);
    let audio = engine.saying("fix the test. / run it. / please run");
    let heard = audio.len();
    let ((gate, at_gate, open), (watch, _)) = (Gate::new(), Watch::new());
    let watched = watch.clone();
    let load = move || {
        let gate = Some(gate.clone());
        Ok(Box::new(Watched { engine: engine.clone(), watch: watched.clone(), gate }) as Box<dyn Engine>)
    };
    let dictation = Dictation::start(load, KEEP).unwrap();
    let (recording, updates) = dictation.record(AudioIn::Fed, crate::Hints::default(), crate::Language::Auto);
    recording.feed(audio);
    at_gate.recv_timeout(waiting::LIMIT).unwrap();
    until(&updates, &hearing("fix the test. run it. please"));

    recording.cancel();
    drop(open);

    assert_eq!(updates.recv_timeout(waiting::LIMIT), Err(RecvTimeoutError::Disconnected));
    assert_eq!(watch.heard(), heard, "live recognition got through all three sentences");
    assert!(at_gate.is_empty(), "the second sentence never starts");
}
