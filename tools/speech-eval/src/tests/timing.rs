//! Against `FakeEngine`, so the command doesn't break between runs by hand.

use std::num::NonZeroUsize;
use std::time::Duration;

use dictation::fake::FakeEngine;
use dictation::{Engine as _, Hints, Samples};
use model_asr_nemotron::Window;

use crate::clip::{Clip, Condition, Set, Source};
use crate::timing::{Spread, heard, recording, timings};

const SCRIPT: &[&str] = &["fix", "the", "test", "run", "it"];

fn clip(id: &str, audio: Vec<f32>) -> Clip {
    Clip {
        set: Set::TechSentences,
        id: id.to_string(),
        text: String::new(),
        terms: vec![format!("{id}-term")],
        sound_alikes: Vec::new(),
        unrelated: vec![format!("{id}-unrelated")],
        audio: Source::Samples(audio),
    }
}

fn given(clip: &Clip) -> anyhow::Result<Vec<f32>> {
    match &clip.audio {
        Source::Samples(samples) => Ok(samples.clone()),
        Source::Range { .. } | Source::Cached(_) => anyhow::bail!("only given samples"),
    }
}

#[test]
fn a_recording_is_the_clips_in_order_until_it_is_long_enough_with_the_first_ones_hints() {
    let second = Samples::SECOND.0;
    let clips: Vec<Clip> = ["a", "b", "c"].into_iter().map(|id| clip(id, vec![0.0; second])).collect();

    let joined = recording(&clips, Samples(second * 3 / 2), &given).unwrap();

    assert_eq!(joined.audio.len(), 2 * second);
    assert_eq!(joined.clips, ["tech-sentences/a", "tech-sentences/b"]);
    assert_eq!(joined.hints, Hints::new(clips[0].hint_words(Condition::AmongOthers)));
    assert!(recording(&clips, Samples(second * 4), &given).is_err(), "the clips are 3 s");
}

#[test]
fn a_timing_hears_a_whole_window_then_times_each_stride_and_offline_pass() {
    let engine = FakeEngine::new(SCRIPT).with_longest_piece(Samples::SECOND);
    let runs = NonZeroUsize::new(3).unwrap();
    let said = engine.saying(&["fix the test. run it."; 6].join(" / "));
    let long = heard(Window::CORE_ML, runs, engine.longest_piece());
    let joined = recording(&[clip("a", said)], long, &given).unwrap();

    let timed = timings(&engine, Window::CORE_ML, runs, &joined).unwrap();

    assert_eq!((timed.live.len(), timed.offline.len()), (3, 3));
    assert!(timed.words.live > 5 && timed.words.offline > 0, "{:?}", timed.words);
    assert_eq!(engine.last_hints(), joined.hints);
    assert!(timed.peak_after_offline >= timed.peak_after_live && timed.peak_after_live > 0);
}

#[test]
fn a_spread_is_the_times_at_the_10th_50th_and_90th_percentiles() {
    let times: Vec<Duration> = (1..=10).rev().map(Duration::from_millis).collect();

    assert_eq!(Spread::of(&times), Spread { p10: 1.0, median: 5.0, p90: 9.0 });
    assert_eq!(Spread::of(&[Duration::from_micros(2_340)]), Spread { p10: 2.3, median: 2.3, p90: 2.3 });
}
