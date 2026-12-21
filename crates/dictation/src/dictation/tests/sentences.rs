use super::support::{KEEP, SCRIPT, dictation, feed, finalized, finals, hearing, the_rest, until};
use super::watched::{Gate, Watch, Watched};
use crate::dictation::{Dictation, Ending, Update};
use crate::fake::FakeEngine;
use crate::{AudioIn, Samples};

#[test]
fn the_next_words_appear_while_the_previous_sentence_is_still_being_made_final() {
    let engine = FakeEngine::new(SCRIPT);
    let audio = engine.saying("fix the flaky test. / run it again");
    let (before, after) = audio.split_at(engine.saying("fix the flaky test. / run it").len());
    let (gate, at_gate, open) = Gate::new();
    let (watch, _) = Watch::new();
    let dictation = Dictation::start(
        move || Ok(Box::new(Watched { engine: engine.clone(), watch: watch.clone(), gate: Some(gate.clone()) })),
        KEEP,
    )
    .unwrap();
    let (recording, updates) = dictation.record(AudioIn::Fed, crate::Hints::default(), crate::Language::Auto);

    feed(&recording, before);
    at_gate.recv_timeout(waiting::LIMIT).unwrap();
    let first = until(&updates, &hearing("fix the flaky test. run"));
    assert!(first.contains(&hearing("fix the")), "{first:?}");
    assert!(first.contains(&hearing("fix the flaky test")), "{first:?}");

    feed(&recording, after);
    assert_eq!(updates.recv_timeout(waiting::LIMIT).unwrap(), hearing("fix the flaky test. run it"));

    // The sentence turns final without waiting for any more audio. Only the next words stay live.
    drop(open);
    assert_eq!(updates.recv_timeout(waiting::LIMIT).unwrap(), finalized("Fix the flaky test.", "run it"));

    recording.stop();

    assert_eq!(
        the_rest(&updates),
        [hearing("run it again"), finalized("Run it again.", ""), Update::Ended(Ending::Heard)]
    );
}

#[test]
fn stopping_flushes_the_live_words_even_with_two_sentences_waiting_for_final_text() {
    let engine = FakeEngine::new(SCRIPT);
    let audio = engine.saying("fix the test. / run it. / please run it again");
    let (before, after) = audio.split_at(engine.saying("fix the test. / run it. / please run").len());
    let (gate, at_gate, open) = Gate::new();
    let (watch, _) = Watch::new();
    let dictation = Dictation::start(
        move || Ok(Box::new(Watched { engine: engine.clone(), watch: watch.clone(), gate: Some(gate.clone()) })),
        KEEP,
    )
    .unwrap();
    let (recording, updates) = dictation.record(AudioIn::Fed, crate::Hints::default(), crate::Language::Auto);

    feed(&recording, before);
    at_gate.recv_timeout(waiting::LIMIT).unwrap();
    until(&updates, &hearing("fix the test. run it. please"));
    feed(&recording, after);
    until(&updates, &hearing("fix the test. run it. please run it"));

    recording.stop();
    assert_eq!(updates.recv_timeout(waiting::LIMIT).unwrap(), hearing("fix the test. run it. please run it again"));
    assert!(at_gate.is_empty(), "only one sentence is being heard whole");

    drop(open);
    assert_eq!(
        the_rest(&updates),
        [
            finalized("Fix the test.", "run it. please run it again"),
            finalized("Run it.", "please run it again"),
            finalized("Please run it again.", ""),
            Update::Ended(Ending::Heard),
        ]
    );
}

#[test]
fn a_hyphenated_hint_heard_as_words_is_written_as_hinted_live_and_final() {
    let engine = FakeEngine::new(&["load", "sqlite", "vec", "now"]);
    let audio = engine.saying("load sqlite vec now");
    let dictation = dictation(engine);
    let (recording, updates) = dictation.record(AudioIn::Fed, crate::Hints::new(["sqlite-vec"]), crate::Language::Auto);

    feed(&recording, &audio);
    let live = until(&updates, &hearing("load sqlite-vec"));
    recording.stop();

    assert!(
        !live.iter().any(|u| matches!(u, Update::Transcript { live: text, .. } if text.contains("sqlite vec"))),
        "{live:?}"
    );
    assert!(the_rest(&updates).contains(&finalized("Load sqlite-vec now.", "")));
}

#[test]
fn a_pause_in_the_middle_of_a_sentence_ends_nothing_and_it_is_heard_whole() {
    let engine = FakeEngine::new(SCRIPT);
    let audio = engine.saying("fix the flaky test / run it again");
    let dictation = dictation(engine);
    let (recording, updates) = dictation.record(AudioIn::Fed, crate::Hints::default(), crate::Language::Auto);

    feed(&recording, &audio);

    let before = until(&updates, &hearing("fix the flaky test run it"));
    assert!(finals(&before).is_empty(), "{before:?}");
    recording.stop();
    assert_eq!(
        the_rest(&updates),
        [
            hearing("fix the flaky test run it again"),
            finalized("Fix the flaky test run it again.", ""),
            Update::Ended(Ending::Heard)
        ]
    );
}

#[test]
fn a_sentence_whose_final_text_leaves_off_its_full_stop_takes_the_live_texts() {
    let engine = FakeEngine::new(SCRIPT).leaving_off_the_last_full_stop();
    let audio = engine.saying("fix the test. / run it.");
    let dictation = dictation(engine);
    let (recording, updates) = dictation.record(AudioIn::Fed, crate::Hints::default(), crate::Language::Auto);

    feed(&recording, &audio);
    recording.stop();

    // The last too, which the live text ends a sentence with as the recording ends.
    assert_eq!(finals(&the_rest(&updates)), ["Fix the test.", "Run it."]);
}

#[test]
fn a_sentence_heard_whole_as_nothing_goes_in_as_its_live_text() {
    let engine = FakeEngine::new(SCRIPT).hearing_nothing_whole();
    let audio = engine.saying("fix the test. / run it");
    let dictation = dictation(engine);
    let (recording, updates) = dictation.record(AudioIn::Fed, crate::Hints::default(), crate::Language::Auto);

    feed(&recording, &audio);
    recording.stop();

    let rest = the_rest(&updates);
    // As the live text had them: the first with the full stop it gave, the last with none, as it gave none at the end.
    assert_eq!(finals(&rest), ["fix the test.", "run it"]);
    assert_eq!(rest.last(), Some(&Update::Ended(Ending::Heard)));
}

#[test]
fn the_last_sentence_keeps_its_own_ending_where_the_live_text_ends_none() {
    let engine = FakeEngine::new(SCRIPT).leaving_off_the_last_full_stop();
    let audio = engine.saying("fix the test. / run it again");
    let dictation = dictation(engine);
    let (recording, updates) = dictation.record(AudioIn::Fed, crate::Hints::default(), crate::Language::Auto);

    feed(&recording, &audio);
    recording.stop();

    assert_eq!(finals(&the_rest(&updates)), ["Fix the test.", "Run it again"]);
}

#[test]
fn a_long_pause_in_a_sentence_takes_none_of_the_room_the_engine_has() {
    // Heard whole with its pause, the sentence would be too long for the engine.
    let engine = FakeEngine::new(SCRIPT).with_longest_piece(Samples::from_millis(3500));
    let audio = engine.saying("fix the / / / test");
    assert!(audio.len() > Samples::from_millis(4500).0);
    let dictation = dictation(engine);
    let (recording, updates) = dictation.record(AudioIn::Fed, crate::Hints::default(), crate::Language::Auto);

    feed(&recording, &audio);
    recording.stop();

    assert_eq!(finals(&the_rest(&updates)), ["Fix the test."]);
}

#[test]
fn the_live_text_of_a_sentence_goes_once_it_is_final_however_late_it_comes() {
    // Held back longer than the pause, the first sentence's words come after its piece has ended.
    for held_back in [500, 2500] {
        let engine = FakeEngine::new(SCRIPT).holding_back(Samples::from_millis(held_back));
        let audio = engine.saying("fix the test. / run it");
        let dictation = dictation(engine);
        let (recording, updates) = dictation.record(AudioIn::Fed, crate::Hints::default(), crate::Language::Auto);

        feed(&recording, &audio);
        recording.stop();

        let all = the_rest(&updates);
        let at_final = all.iter().position(|u| matches!(u, Update::Transcript { final_text: Some(_), .. })).unwrap();
        let after = &all[at_final..];
        assert!(
            !after.iter().any(|u| matches!(u, Update::Transcript { live: text, .. } if text.contains("fix"))),
            "{all:?}"
        );
        assert_eq!(finals(after), ["Fix the test.", "Run it."], "{all:?}");
    }
}

#[test]
fn a_last_word_said_right_up_to_the_stop_is_final_even_in_a_sentence_as_long_as_the_engine_takes() {
    // Stopped as the last word ends, as when Space is let go of then, and an engine that leaves out a word with nothing
    // after it. In the second case the sentence leaves the engine room for only 60 ms of silence after it.
    for longest in [Samples::from_secs(15), Samples::from_millis(1200)] {
        let engine = FakeEngine::new(SCRIPT).leaving_out_a_word_with_nothing_after().with_longest_piece(longest);
        let mut audio = engine.saying("fix the test");
        audio.truncate(audio.iter().rposition(|x| x.abs() > 0.01).unwrap() + 1);
        let dictation = dictation(engine);
        let (recording, updates) = dictation.record(AudioIn::Fed, crate::Hints::default(), crate::Language::Auto);

        feed(&recording, &audio);
        recording.stop();

        assert_eq!(finals(&the_rest(&updates)), ["Fix the test."], "{longest:?}");
    }
}

#[test]
fn a_recording_with_no_speech_ends_with_nothing_heard() {
    let engine = FakeEngine::new(SCRIPT);
    let quiet = engine.saying("/ /");
    let dictation = dictation(engine);
    let (recording, updates) = dictation.record(AudioIn::Fed, crate::Hints::default(), crate::Language::Auto);

    feed(&recording, &quiet);
    recording.stop();

    assert_eq!(the_rest(&updates), [Update::Ended(Ending::NothingHeard)]);
}

#[test]
fn a_sentence_too_long_for_the_engine_is_cut_between_words_and_goes_on_as_the_live_text_has_it() {
    let engine = FakeEngine::new(SCRIPT).with_longest_piece(Samples::from_millis(3000));
    let said = "fix the flaky test run it again please fix the flaky test";
    let audio = engine.saying(said);
    let dictation = dictation(engine);
    let (recording, updates) = dictation.record(AudioIn::Fed, crate::Hints::default(), crate::Language::Auto);

    feed(&recording, &audio);
    recording.stop();

    let all = the_rest(&updates);
    let finals = finals(&all);
    assert!(finals.len() >= 2, "{finals:?}");
    let words: Vec<String> =
        finals.iter().flat_map(|text| text.trim_end_matches('.').split(' ')).map(str::to_lowercase).collect();
    assert_eq!(words.join(" "), said, "no word lost or split between pieces");
    // One sentence, as the live text has it, with no full stop where it was cut, and no capital after one.
    let (last, before) = finals.split_last().unwrap();
    assert!(last.ends_with('.') && before.iter().all(|text| !text.ends_with('.')), "{finals:?}");
    assert!(finals[1..].iter().all(|text| text.starts_with(char::is_lowercase)), "{finals:?}");
}
