use std::time::Duration;

use crate::Engine;
use crate::dictation::{Dictation, Recording, Update};
use crate::fake::FakeEngine;

/// Longer than any test, so the engine is kept for all of it.
pub(super) const KEEP: Duration = Duration::from_secs(600);

pub(super) const SCRIPT: &[&str] = &["fix", "the", "flaky", "test", "run", "it", "again", "please"];

pub(super) fn dictation(engine: FakeEngine) -> Dictation {
    Dictation::start(move || Ok(Box::new(engine.clone()) as Box<dyn Engine>), KEEP).unwrap()
}

/// Every update until the recording ends, or its channel closes.
pub(super) fn the_rest(updates: &flume::Receiver<Update>) -> Vec<Update> {
    let mut all = Vec::new();
    loop {
        match updates.recv_timeout(waiting::LIMIT) {
            Ok(update) => {
                let ended = matches!(update, Update::Ended(_) | Update::Failed(_));
                all.push(update);
                if ended {
                    break;
                }
            }
            Err(flume::RecvTimeoutError::Disconnected) => break,
            Err(flume::RecvTimeoutError::Timeout) => panic!("timed out waiting for dictation updates after {all:?}"),
        }
    }
    all
}

/// Updates until one is `wanted`, which is the last.
pub(super) fn until(updates: &flume::Receiver<Update>, wanted: &Update) -> Vec<Update> {
    let mut seen = Vec::new();
    while !seen.last().is_some_and(|last| last == wanted) {
        match updates.recv_timeout(waiting::LIMIT) {
            Ok(update) => seen.push(update),
            Err(e) => panic!("{e} waiting for {wanted:?}, after {seen:?}"),
        }
    }
    seen
}

pub(super) fn feed(recording: &Recording, audio: &[f32]) {
    for buffer in audio.chunks(160) {
        recording.feed(buffer.to_vec());
    }
}

pub(super) fn hearing(text: &str) -> Update {
    Update::Transcript { final_text: None, live: text.to_string() }
}

pub(super) fn finalized(text: &str, live: &str) -> Update {
    Update::Transcript { final_text: Some(text.to_string()), live: live.to_string() }
}

pub(super) fn finals(updates: &[Update]) -> Vec<String> {
    updates
        .iter()
        .filter_map(|u| match u {
            Update::Transcript { final_text, .. } => final_text.clone(),
            Update::Opened(_) | Update::Ended(_) | Update::Failed(_) => None,
        })
        .collect()
}
