use std::path::PathBuf;

use protocol::capability::Report;
use protocol::capability::calls::Call;
use protocol::capability::output::{CoverLine, CoverWait};
use protocol::event::{ContentBlock, EventBody, TurnOutcome};
use protocol::fixtures::turn_ended;
use protocol::model::InteractionMode;
use protocol::prompt::Prompt;
use protocol::tail::{BlockKind, DeltaChange, StreamDelta};
use tokio::sync::mpsc;

use super::Starting;
use super::waits::{BUSY, Covering, THINKING};
use crate::claude::normalize::PromptProgress;
use crate::{AgentOutput, Handoff};

/// Its spare never starts, since its CLI isn't there.
fn launched(mode: InteractionMode) -> (Covering, mpsc::Sender<AgentOutput>) {
    let (output, _) = mpsc::channel(1);
    let starting = Starting { bin: PathBuf::from("not-claude"), login: None, environment: process::Environment::NONE };
    (Covering::new(starting, mode, &output), output)
}

fn on() -> (Covering, mpsc::Sender<AgentOutput>) {
    launched(InteractionMode::Conversation)
}

fn spoken(id: &str, text: &str) -> Handoff {
    crate::testing::handoff(id, Prompt::new(text).said_out_loud())
}

fn says(call: Option<&str>, block: ContentBlock) -> AgentOutput {
    AgentOutput::event(
        EventBody::Assistant {
            message_id: Some("m1".into()),
            subagent: call.map(Into::into),
            model: None,
            blocks: vec![block],
            first_index: None,
        },
        None,
    )
}

fn heard(body: EventBody) -> AgentOutput {
    AgentOutput::event(body, None)
}

fn words(text: &str) -> ContentBlock {
    ContentBlock::text(text)
}

fn streams(call: Option<&str>, change: DeltaChange) -> AgentOutput {
    AgentOutput::Delta(StreamDelta { run: None, message_id: "m2".into(), subagent: call.map(Into::into), change })
}

fn line(wait: u32) -> Report {
    Report::Covering(CoverLine { wait: CoverWait(wait), number: 1, text: "Hold on.".into() })
}

#[tokio::test]
async fn only_what_was_said_out_loud_in_the_mode_opens_a_wait_and_a_busy_agent_has_less_time() {
    let (covering, _output) = on();

    let typed = crate::testing::handoff("1", Prompt::new("Fix the test"));
    assert!(covering.opening(&typed, false).is_none(), "typed");
    let (wait, asked, time, _) = covering.opening(&spoken("2", "How's it going?"), false).unwrap();
    assert_eq!((wait, time), (CoverWait(1), THINKING), "it's thinking about what was said");
    assert!(asked.starts_with("The person just said: \"How's it going?\""), "{asked}");
    assert!(asked.contains("- the person said: Fix the test"), "what was typed is what it's been doing: {asked}");

    let (wait, asked, time, _) = covering.opening(&spoken("3", "And the docs?"), true).unwrap();
    assert_eq!((wait, time), (CoverWait(2), BUSY), "it's on a turn, whoever started it");
    assert!(asked.contains("You're in the middle of something else."), "{asked}");
    let (off, _output) = launched(InteractionMode::Typing);
    assert!(off.opening(&spoken("5", "Anyone there?"), false).is_none(), "the mode is off");
}

fn accept(covering: &Covering, prompt: &str) {
    assert_eq!(covering.progress(&prompt.into(), PromptProgress::Started), None);
}

#[tokio::test]
async fn the_agents_own_words_or_its_turn_ending_close_the_wait_and_nothing_else_does() {
    let thinks = says(None, ContentBlock::Thinking { form: None, text: "Which test?".into() });
    let answers = [
        says(None, words("Found it.")),
        heard(turn_ended(TurnOutcome::Success)),
        streams(None, DeltaChange::Text { index: 0, text: "Found".into() }),
        streams(None, DeltaChange::BlockStart { index: 0, kind: BlockKind::Text, tool_name: None }),
    ];
    let busy = [
        thinks,
        says(Some("toolu-1"), words("Found it.")),
        streams(None, DeltaChange::Thinking { form: None, index: 0, text: "Hmm".into() }),
        streams(Some("toolu-1"), DeltaChange::Text { index: 0, text: "Found".into() }),
    ];
    let before_its_taken = answers.iter().map(|said| (false, said));
    for (n, (taken, said)) in busy.iter().map(|said| (true, said)).chain(before_its_taken).enumerate() {
        let (covering, _output) = on();
        covering.opening(&spoken("1", "Done yet?"), false);
        if taken {
            accept(&covering, "1");
        }
        assert_eq!(covering.took_in(said), None, "busy {n}");
        assert_eq!(covering.unanswered(CoverWait(1), "Hold on.".into()), Some(line(1)), "busy {n}");
    }
    for (n, answer) in answers.iter().enumerate() {
        let (covering, _output) = on();
        covering.opening(&spoken("1", "Done yet?"), false);
        accept(&covering, "1");
        covering.unanswered(CoverWait(1), "Hold on.".into());
        assert_eq!(covering.took_in(answer), Some(Report::Covered { wait: CoverWait(1) }), "answer {n}");
        assert_eq!(covering.unanswered(CoverWait(1), "Hold on.".into()), None, "answer {n}");
    }
}

#[tokio::test]
async fn a_terminal_answer_closes_only_its_own_wait() {
    for (prompt, progress, closes) in [
        ("1", PromptProgress::Cancelled, true),
        ("1", PromptProgress::Discarded, true),
        ("1", PromptProgress::Refused, true),
        ("1", PromptProgress::Completed, true),
        ("1", PromptProgress::Queued, false),
        ("1", PromptProgress::Other, false),
        ("9", PromptProgress::Cancelled, false),
    ] {
        let (covering, _output) = on();
        covering.opening(&spoken("1", "Done yet?"), false);
        covering.unanswered(CoverWait(1), "Hold on.".into());
        let closed = closes.then_some(Report::Covered { wait: CoverWait(1) });
        assert_eq!(covering.progress(&prompt.into(), progress), closed, "{prompt} {progress:?}");
    }
}

#[tokio::test]
async fn a_wait_has_one_line_and_a_newer_one_takes_its_place() {
    let (covering, _output) = on();
    covering.opening(&spoken("1", "Done yet?"), false);
    let (_, _, _, closed) = covering.opening(&spoken("2", "Actually, stop"), false).unwrap();
    assert_eq!(closed, None, "nothing was said in it");

    assert_eq!(covering.unanswered(CoverWait(1), "Hold on.".into()), None, "an older wait");
    assert_eq!(covering.unanswered(CoverWait(2), "Hold on.".into()), Some(line(2)));
    assert_eq!(covering.unanswered(CoverWait(2), "Hold on.".into()), None, "once");
    let (_, _, _, closed) = covering.opening(&spoken("3", "And then?"), false).unwrap();
    assert_eq!(closed, Some(Report::Covered { wait: CoverWait(2) }));
}

#[tokio::test]
async fn turning_the_mode_off_closes_the_wait() {
    let (covering, _output) = on();
    covering.opening(&spoken("1", "Done yet?"), false);
    covering.unanswered(CoverWait(1), "Hold on.".into());

    assert_eq!(covering.turned(InteractionMode::Typing), Some(Report::Covered { wait: CoverWait(1) }));
    assert!(covering.opening(&spoken("2", "Still there?"), false).is_none(), "nobody is listening");
    covering.turned(InteractionMode::Conversation);
    let (wait, ..) = covering.opening(&spoken("3", "Still there?"), false).unwrap();
    assert_eq!(covering.turned(InteractionMode::Typing), None, "nothing was said in it");
    assert_eq!(covering.unanswered(wait, "Hold on.".into()), None, "said after the mode went off");
}

#[tokio::test]
async fn the_stand_in_is_told_what_the_agent_did_in_a_line_each() {
    let (covering, _output) = on();
    let command: Call =
        serde_json::from_value(serde_json::json!({"kind": "command", "command": "cargo test -p hub"})).unwrap();
    covering.took_in(&says(None, ContentBlock::Call { id: "toolu-2".into(), call: command }));
    covering.took_in(&says(None, words("The pump\ntests fail.")));

    let (_, asked, _, _) = covering.opening(&spoken("1", "Why?"), false).unwrap();

    assert!(asked.ends_with("- called command: cargo test -p hub\n- said: The pump tests fail."), "{asked}");
}

#[tokio::test]
async fn the_end_of_the_turn_before_it_was_taken_doesnt_close_the_wait() {
    let (covering, _output) = on();
    accept(&covering, "1");
    covering.opening(&spoken("2", "And the docs?"), false);

    covering.took_in(&heard(turn_ended(TurnOutcome::Success)));
    assert_eq!(covering.unanswered(CoverWait(1), "Hold on.".into()), Some(line(1)), "the turn before it ended");

    covering.opening(&spoken("3", "And the docs?"), true);
    accept(&covering, "3");
    covering.took_in(&heard(turn_ended(TurnOutcome::Success)));
    assert_eq!(covering.unanswered(CoverWait(2), "Hold on.".into()), None, "its own turn ended");
}
