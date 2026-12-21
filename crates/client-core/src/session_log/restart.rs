use protocol::client::reader::{Body, Item};
use protocol::fixtures::{self, event};
use protocol::model::{ApprovalId, OpenApproval, Place, QueuedPrompt, Seq};
use protocol::prompt::{Prompt, PromptFrom};

use super::{RecordedApprovals, SessionLog};

fn waiting(seq: Seq) -> RecordedApprovals {
    RecordedApprovals { open: vec![OpenApproval { seq, approval_id: ApprovalId::from("a") }], through: seq }
}

fn asked(seq: Seq, note: &str) -> Item {
    let mut request = fixtures::approval_request("a", fixtures::to_run("ls"));
    request.request.why = Some(note.into());
    super::fixtures::recorded(&event(seq, request.into()), 0).unwrap()
}

fn notes(log: &SessionLog, recorded: &RecordedApprovals) -> Vec<String> {
    let note = |event: &&Item| {
        let Body::ApprovalRequested { request, .. } = &event.body else { panic!("only requests are open") };
        request.why.clone().unwrap_or_default()
    };
    log.open_approvals(recorded).iter().map(note).collect()
}

#[test]
fn a_restored_log_keeps_local_prompts_and_refetches_the_requests_still_wanted() {
    let mut log = SessionLog::new(Place::new(600));
    let seq = Seq::new(5);
    log.waiting_on(&waiting(seq));
    log.install_request(seq, Some(asked(seq, "before")));
    assert_eq!(notes(&log, &waiting(seq)), ["before"]);
    let prompt = QueuedPrompt {
        intent: None,
        client_msg_id: "m1".into(),
        prompt: Prompt::new("next"),
        from: PromptFrom::Person,
        compaction: None,
    };
    log.add_pending(prompt.clone());
    log.take_changes();

    log.reconnected();
    assert_eq!(log.pending(), [prompt]);
    assert_eq!(log.requests_to_fetch(), [seq]);
}

#[test]
fn a_request_fetched_on_its_own_is_fetched_again_and_shown_until_it_comes() {
    let seq = Seq::new(5);
    let mut log = SessionLog::new(Place::new(600));
    log.waiting_on(&waiting(seq));
    assert_eq!(log.requests_to_fetch(), vec![seq]);
    log.install_request(seq, Some(asked(seq, "before")));

    log.reconnected();

    assert_eq!(notes(&log, &waiting(seq)), ["before"], "it's shown until it comes again");
    assert_eq!(log.requests_to_fetch(), vec![seq]);
    log.install_request(seq, Some(asked(seq, "after")));
    assert_eq!(notes(&log, &waiting(seq)), ["after"]);
    assert!(log.requests_to_fetch().is_empty(), "and isn't fetched a third time");
}

#[test]
fn a_request_that_fails_to_come_again_is_fetched_again_on_retrying() {
    let seq = Seq::new(5);
    let mut log = SessionLog::new(Place::new(600));
    log.waiting_on(&waiting(seq));
    log.requests_to_fetch();
    log.install_request(seq, Some(asked(seq, "before")));
    log.reconnected();
    log.requests_to_fetch();

    log.install_request(seq, None);
    log.reconnected();

    assert_eq!(notes(&log, &waiting(seq)), ["before"]);
    assert_eq!(log.requests_to_fetch(), vec![seq]);
}

#[test]
fn a_reconnect_keeps_the_outline_on_screen_until_the_new_list_arrives() {
    let mut log = SessionLog::new(Place::new(600));
    assert!(!log.outline_ready());
    let line = protocol::model::PromptLine::new(Seq::FIRST, "earlier", 0).placed(Place::FIRST);
    log.list_outline(vec![line.clone()], Vec::new());
    log.reconnected();
    assert!(log.outline_ready());
    assert_eq!(log.prompt_lines().next(), Some(&line));

    log.replace_outline(Vec::new(), Vec::new());
    assert_eq!(log.prompt_lines().len(), 0);
}

#[test]
fn an_approval_lookup_still_in_flight_is_asked_fresh() {
    let mut log = SessionLog::default();
    let seq = Seq::new(9);
    log.waiting_on(&waiting(seq));
    assert_eq!(log.requests_to_fetch(), [seq]);
    log.reconnected();
    assert_eq!(log.requests_to_fetch(), [seq]);
}
