use protocol::event::{EventBody, SessionEvent};
use protocol::fixtures::{self, event};
use protocol::model::{ApprovalId, OpenApproval, Place, QueuedPrompt, Seq};
use protocol::prompt::{Prompt, PromptFrom};

use super::super::pages::page_range;
use super::super::tests::{is_rewritten, page, rewritten};
use super::super::{Position, RecordedApprovals, Row, SessionLog};

fn waiting(seq: Seq) -> RecordedApprovals {
    RecordedApprovals { open: vec![OpenApproval { seq, approval_id: ApprovalId::from("a") }], through: seq }
}

fn asked(seq: Seq, note: &str) -> SessionEvent {
    let mut request = fixtures::approval_request("a", fixtures::to_run("ls"));
    request.request.why = Some(note.into());
    event(seq, request.into())
}

fn notes(log: &SessionLog, recorded: &RecordedApprovals) -> Vec<String> {
    let note = |event: &&SessionEvent| {
        let EventBody::ApprovalRequested { request, .. } = &event.body else { panic!("only requests are open") };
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

    log.reaches(Place::default());
    assert_eq!(log.pending(), [prompt]);
    assert_eq!(log.received(), Position::default());
    assert!(notes(&log, &waiting(seq)).is_empty());
    assert_eq!(log.requests_to_fetch(), [seq]);
    let changes = log.take_changes();
    assert!(changes.requests_fetched);
    assert_eq!(changes.rows, Some(0..601));
}

#[test]
fn a_request_fetched_on_its_own_is_fetched_again_and_shown_until_it_comes() {
    let seq = Seq::new(5);
    let mut log = SessionLog::new(Place::new(600));
    log.waiting_on(&waiting(seq));
    assert_eq!(log.requests_to_fetch(), vec![seq]);
    log.install_request(seq, Some(asked(seq, "before")));

    log.read_again();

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
    log.read_again();
    log.requests_to_fetch();

    log.install_request(seq, None);
    log.retry_failed();

    assert_eq!(notes(&log, &waiting(seq)), ["before"]);
    assert_eq!(log.requests_to_fetch(), vec![seq]);
}

#[test]
fn a_request_whose_page_is_let_go_of_before_it_came_again_is_fetched_again() {
    let last = 15_000;
    let mut log = SessionLog::new(Place::new(last));
    log.waiting_on(&waiting(Seq::FIRST));
    let mut first = page(1..251);
    first[0] = asked(Seq::FIRST, "before");
    log.focus_on(0..1, Some(0));
    log.install_page(page_range(0).start, first);
    log.read_again();

    for start in (251..last).step_by(250) {
        let position = Position::of_place(Place::new(start));
        log.focus_on(position.row().unwrap()..position.row().unwrap() + 1, Some(position.row().unwrap()));
        log.install_page(position, page(start..start + 250));
    }

    assert_eq!(log.row(0), Row::Unloaded, "its page went");
    assert_eq!(notes(&log, &waiting(Seq::FIRST)), ["before"]);
    assert_eq!(log.requests_to_fetch(), vec![Seq::FIRST]);
}

#[test]
fn the_hub_is_asked_for_the_prompts_and_compactions_again() {
    let mut log = SessionLog::new(Place::new(600));
    assert!(!log.outline_ready());
    let line = protocol::model::PromptLine::new(Seq::FIRST, "earlier", 0).placed(Place::FIRST);
    log.list_prompts(vec![line.clone()]);
    log.list_compactions(Vec::new());
    assert!(!log.wants_prompt_list() && !log.wants_compaction_list());

    log.read_again();

    assert!(log.wants_prompt_list() && log.wants_compaction_list());
    assert!(log.outline_ready(), "the previous list stays on screen through an update");
    log.prompt_list_failed();
    log.compaction_list_failed();
    log.retry_failed();
    assert!(log.outline_ready());
    assert_eq!(log.prompt_lines().next(), Some(&line));

    log.reaches(Place::new(500));
    assert!(!log.outline_ready(), "a restore can replace even the earlier prompts");
    assert_eq!(log.prompt_lines().len(), 0);
}

#[test]
fn the_newest_pages_come_live_and_are_not_fetched_again() {
    let mut log = SessionLog::new(Place::new(600));
    for event in page(251..601) {
        log.apply_event(event);
    }
    log.focus_on(300..301, Some(300));
    assert_eq!(log.pages_to_fetch(), vec![page_range(0)]);
    log.install_page(page_range(0).start, page(1..251));

    log.read_again();

    assert_eq!(log.received(), Position::of_place(Place::new(250)), "the subscription starts after the first page");
    assert_eq!(log.pages_to_fetch(), vec![page_range(0)]);
    log.install_page(page_range(0).start, rewritten(1..251));
    assert!(matches!(log.row(0), Row::Event(event) if is_rewritten(event)));
    assert!(log.pages_to_fetch().is_empty());
}
