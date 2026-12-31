use protocol::event::TaskOutcome::Finished;

use super::super::*;
use super::recording::{ended, reading, record, started, subagent};
use crate::store::tests::store_with_chat;

const REPORT: &str = "Two places.\n\nBoth compare directly.";

fn said(id: Option<&str>, blocks: Vec<ContentBlock>) -> EventBody {
    let message_id = id.map(Into::into);
    EventBody::Assistant { message_id, subagent: Some("agent".into()), model: None, blocks, first_index: None }
}

fn text(text: &str) -> ContentBlock {
    ContentBlock::text(text)
}

fn after(said: Vec<EventBody>) -> (tempfile::TempDir, Store, Vec<u64>) {
    let dir = tempfile::tempdir().unwrap();
    let store = store_with_chat(dir.path());
    for body in [vec![started("agent")], said, vec![ended("agent", Finished, Some(REPORT))]].concat() {
        record(&store, &body);
    }
    let repeated = subagent(&store, "agent").report_repeats.iter().map(|seq| seq.get()).collect();
    (dir, store, repeated)
}

#[test]
fn a_report_repeats_a_subagents_last_message_only_when_it_says_all_of_it() {
    let repeated = |events| after(events).2;
    let thinking = || ContentBlock::Thinking { form: None, text: "Where?".into() };
    let halves = || [said(Some("m"), vec![text("Two places.")]), said(Some("m"), vec![text("Both compare directly.")])];

    let sent = [vec![said(None, vec![reading("a")]), said(Some("m"), vec![thinking()])], halves().to_vec()].concat();
    assert_eq!(repeated(sent), [4, 5], "an event a block, as the CLI sends them, without its thinking");
    assert_eq!(repeated(vec![said(None, vec![text(REPORT)])]), [2]);
    assert_eq!(repeated(vec![said(None, vec![text("Two places."), text("Both compare directly.")])]), [2]);
    assert_eq!(repeated(vec![said(None, vec![text(REPORT), reading("a")])]), [0; 0], "a call beside its words");
    assert_eq!(repeated(vec![said(Some("m"), vec![text("Two places.")])]), [0; 0], "only part of it");
    let more = [halves().to_vec(), vec![said(Some("n"), vec![text("Done.")])]].concat();
    assert_eq!(repeated(more), [0; 0], "words before its last message");
    assert_eq!(repeated(halves().map(|_| said(None, vec![text("Two places.")])).to_vec()), [0; 0], "two messages");
    assert_eq!(repeated(Vec::new()), [0; 0], "it said nothing");
}

#[test]
fn a_subagent_that_starts_again_has_no_report_to_repeat_its_words() {
    let (_dir, store, repeated) = after(vec![said(None, vec![text(REPORT)])]);
    assert_eq!(repeated, [2]);

    record(&store, &started("agent"));

    let again = subagent(&store, "agent");
    assert_eq!((again.report, again.report_repeats), (None, Vec::new()));
}
