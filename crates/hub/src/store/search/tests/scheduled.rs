//! The scheduler's prompts, which wait in the log and in its own table.

use std::path::Path;

use protocol::event::TurnOutcome;
use protocol::fixtures::events;
use protocol::model::RunId;
use protocol::prompt::{Prompt, PromptFrom};
use protocol::worker::executions::{PromptFailure, WorkerEvent};

use super::fixtures::{count, groups, preview, reply, search, shown};
use crate::scheduling::{Submission, Timing};
use crate::store::Store;
use crate::store::follows::scripted::turn_result;
use crate::store::tests::store_with_chat;

/// `alpha` has a turn running, and `beta` was sent during it.
fn mid_turn(dir: &Path) -> Store {
    let store = store_with_chat(dir);
    store.meets_its_worker("s");
    send(&store, "alpha");
    takes(&store, "alpha");
    send(&store, "beta");
    store
}

fn send(store: &Store, prompt: &str) {
    store.sends("s", &Submission::new(prompt.into(), Prompt::new(prompt), PromptFrom::Person, Timing::Now));
}

fn takes(store: &Store, prompt: &str) {
    store.hears("s", WorkerEvent::PromptAccepted { prompt: prompt.into(), run: RunId::new(1) });
}

fn answers(store: &Store, number: u64, text: &str) {
    let mut ended = turn_result(number, TurnOutcome::Success);
    let WorkerEvent::TurnEnded { end, .. } = &mut ended else { unreachable!("{ended:?}") };
    end.result = Some(text.into());
    store.hears("s", ended);
}

/// Stops the chat while the worker has `prompt` and hasn't said what came of it.
fn stop_with(store: &Store, prompt: &str) {
    store.hands_over("s", &prompt.into());
    store.stops("s");
}

/// The prompt and the reply shown for the one message with `text` in it.
fn pair(store: &Store, text: &str) -> [Option<String>; 2] {
    let needle = search(text);
    let (mode, found) = groups(store, &needle);
    let (exchange, count) = shown(preview(store, &needle, mode, &found[0], 0));
    assert_eq!(count, 1, "{text}");
    [exchange.prompt, exchange.reply]
}

fn shows(prompt: &str, reply: &str) -> [Option<String>; 2] {
    [Some(prompt.into()), Some(reply.into())]
}

#[test]
fn a_prompt_and_a_reply_are_shown_together_only_once_the_agent_has_taken_the_prompt() {
    for withdrawn in [false, true] {
        let dir = tempfile::tempdir().unwrap();
        let store = mid_turn(dir.path());
        if withdrawn {
            stop_with(&store, "beta");
        }
        answers(&store, 1, "first answer");
        assert_eq!(pair(&store, "beta"), [Some("beta".into()), None], "withdrawn: {withdrawn}");
        assert_eq!(pair(&store, "first answer"), shows("alpha", "first answer"), "withdrawn: {withdrawn}");

        takes(&store, "beta");
        answers(&store, 2, "second answer");
        for (prompt, reply) in [("alpha", "first answer"), ("beta", "second answer")] {
            assert_eq!(pair(&store, prompt), shows(prompt, reply), "withdrawn: {withdrawn}");
            assert_eq!(pair(&store, reply), shows(prompt, reply), "withdrawn: {withdrawn}");
        }
    }
}

#[test]
fn an_unconfirmed_prompt_is_found_and_shown_without_a_reply() {
    for withdrawn in [false, true] {
        let dir = tempfile::tempdir().unwrap();
        let store = mid_turn(dir.path());
        if withdrawn {
            stop_with(&store, "beta");
        }
        let failure = PromptFailure::Unconfirmed("the agent exited without saying whether it took the prompt".into());
        store.hears("s", WorkerEvent::PromptFailed { prompt: "beta".into(), failure });
        answers(&store, 1, "first answer");
        answers(&store, 2, "second answer");
        assert_eq!(pair(&store, "beta"), [Some("beta".into()), None], "withdrawn: {withdrawn}");
        assert_eq!(pair(&store, "first answer"), shows("alpha", "first answer"), "withdrawn: {withdrawn}");
        assert_eq!(pair(&store, "second answer"), [None, Some("second answer".into())], "withdrawn: {withdrawn}");
    }
}

#[test]
fn a_dropped_prompt_isnt_found_or_shown_with_a_reply() {
    let dir = tempfile::tempdir().unwrap();
    let store = mid_turn(dir.path());
    store.stops("s");
    answers(&store, 1, "first answer");
    assert_eq!(count(&store, "beta"), []);
    assert_eq!(pair(&store, "first answer"), shows("alpha", "first answer"));
}

#[test]
fn a_prompt_from_before_outcomes_were_logged_is_shown_with_the_reply_after_it() {
    let dir = tempfile::tempdir().unwrap();
    let store = store_with_chat(dir.path());
    store.seed_events(&"s".into(), &[(1, events::user_prompt("alpha")), (2, reply("first answer"))]).unwrap();
    store.meets_its_worker("s");
    send(&store, "beta");
    answers(&store, 1, "second answer");

    assert_eq!(pair(&store, "alpha"), shows("alpha", "first answer"));
    assert_eq!(pair(&store, "first answer"), shows("alpha", "first answer"));
    assert_eq!(pair(&store, "beta"), [Some("beta".into()), None]);
    assert_eq!(pair(&store, "second answer"), [None, Some("second answer".into())]);
}
