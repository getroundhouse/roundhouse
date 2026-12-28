use protocol::client::reader::{Approval, Document, Item, ItemId};
use protocol::client::window::{Change, Delta, Window};
use protocol::event::{EventBody, NoticeLevel, SessionEvent};
use protocol::fixtures::{self, allow_once, decided, event};
use protocol::model::{ApprovalId, OpenApproval, Place, Seq};

use super::RecordedApprovals;
use crate::session_log::SessionLog;
use crate::session_log::fixtures::recorded as member;

fn asked(seq: Seq, id: &str) -> SessionEvent {
    event(seq, fixtures::approval_request(id, fixtures::to_run("ls")).into())
}

fn answered(seq: Seq, id: &str) -> SessionEvent {
    event(seq, decided(id, allow_once()))
}

fn later(seq: Seq) -> SessionEvent {
    event(seq, EventBody::Notice { level: NoticeLevel::Info, message: "later".into(), subagent: None })
}

fn recorded(open: &[(Seq, &str)], through: Seq) -> RecordedApprovals {
    let open = open.iter().map(|&(seq, id)| OpenApproval { seq, approval_id: ApprovalId::from(id) }).collect();
    RecordedApprovals { open, through }
}

fn seqs(open: &[&Item]) -> Vec<Seq> {
    open.iter().map(|item| item.order.id.seq).collect()
}

#[test]
fn the_record_says_which_are_open_whatever_is_loaded() {
    let mut log = SessionLog::new(Place::default());
    log.apply_event(asked(Seq::new(1), "a"));
    log.apply_event(asked(Seq::new(2), "b"));
    log.apply_event(later(Seq::new(4)));

    assert_eq!(
        seqs(&log.open_approvals(&recorded(&[(Seq::new(1), "a")], Seq::new(4)))),
        [Seq::new(1)],
        "b's answer is the one"
    );
    assert_eq!(seqs(&log.open_approvals(&recorded(&[], Seq::new(4)))), [] as [Seq; 0], "none, said");
    assert_eq!(seqs(&log.open_approvals(&recorded(&[(Seq::new(9), "z")], Seq::new(9)))), [] as [Seq; 0], "not loaded");
}

#[test]
fn what_is_loaded_after_the_record_was_read_says_what_has_changed_since() {
    let mut log = SessionLog::new(Place::default());
    log.apply_event(asked(Seq::new(1), "a"));
    let read_then = recorded(&[(Seq::new(1), "a")], Seq::new(1));

    log.apply_event(answered(Seq::new(2), "a"));
    log.apply_event(asked(Seq::new(3), "b"));
    log.apply_event(asked(Seq::new(3), "b"));

    assert_eq!(seqs(&log.open_approvals(&read_then)), [Seq::new(3)]);
    assert_eq!(seqs(&log.open_approvals(&recorded(&[(Seq::new(3), "b")], Seq::new(3)))), [Seq::new(3)]);
}

#[test]
fn a_waiting_request_no_page_holds_is_fetched_on_its_own_once_and_let_go_once_answered() {
    let (z, last) = (Seq::new(9), Seq::new(600));
    let mut log = SessionLog::new(Place::default());
    log.apply_event(later(last));
    let waiting = recorded(&[(z, "z")], last);
    log.waiting_on(&waiting);
    log.take_changes();

    assert_eq!(log.requests_to_fetch(), [z]);
    assert_eq!(log.requests_to_fetch(), [] as [Seq; 0], "it's on its way");
    log.install_request(z, member(&asked(z, "z"), 0));
    assert_eq!(seqs(&log.open_approvals(&waiting)), [z]);
    let changes = log.take_changes();
    assert!(changes.requests_fetched && changes.rows.is_none(), "a view asks again, and no row changed");
    assert_eq!(log.requests_to_fetch(), [] as [Seq; 0], "it's here");

    log.waiting_on(&recorded(&[], last.next()));
    log.waiting_on(&waiting);
    assert_eq!(log.requests_to_fetch(), [z], "let go of, so fetched again");
}

#[test]
fn a_missing_request_is_asked_for_once_per_subscription() {
    let (z, y, last) = (Seq::new(9), Seq::new(10), Seq::new(600));
    let mut log = SessionLog::new(Place::default());
    log.apply_event(later(last));
    log.waiting_on(&recorded(&[(z, "z"), (y, "y")], last));

    assert_eq!(log.requests_to_fetch(), [z, y]);
    assert_eq!(log.requests_to_fetch(), [] as [Seq; 0]);
    log.reconnected();
    assert_eq!(log.requests_to_fetch(), [z, y]);
    log.install_request(z, None);
    log.install_request(y, member(&asked(z, "z"), 0));
    assert!(log.open_approvals(&recorded(&[(z, "z"), (y, "y")], last)).is_empty(), "nor is one not asked for");
    assert_eq!(log.requests_to_fetch(), [] as [Seq; 0], "until the next subscription");
    log.reconnected();
    assert_eq!(log.requests_to_fetch(), [z, y]);

    // One fetched after it no longer waits is let go of, and fetched again if it waits again.
    log.waiting_on(&recorded(&[], last.next()));
    log.install_request(z, member(&asked(z, "z"), 0));
    log.waiting_on(&recorded(&[(z, "z")], last.next()));
    assert_eq!(log.requests_to_fetch(), [z]);
}

fn replace(log: &mut SessionLog, newest: Vec<Item>) {
    let doc = Document { chat: "s".into(), child: None };
    let delta = Delta {
        window: Window::LATEST,
        generation: 0,
        through: Seq::new(600),
        last: Place::new(600),
        earlier: true,
        later: false,
        change: Change::Replace { newest, complete: true, writing: None, groups: Vec::new() },
    };
    log.deliver(&doc, delta).unwrap();
}

#[test]
fn a_waiting_request_whose_page_is_let_go_of_is_kept() {
    let mut log = SessionLog::default();
    let waiting = recorded(&[(Seq::FIRST, "a")], Seq::new(600));
    replace(&mut log, vec![member(&asked(Seq::FIRST, "a"), 0).unwrap()]);
    log.waiting_on(&waiting);
    replace(&mut log, vec![member(&later(Seq::new(600)), 0).unwrap()]);
    assert_eq!(log.item_at(0), None, "its page went");
    assert_eq!(seqs(&log.open_approvals(&waiting)), [Seq::FIRST]);
    assert_eq!(log.requests_to_fetch(), [] as [Seq; 0], "and it isn't fetched again");
}

#[test]
fn a_linked_decision_supersedes_a_fetched_request_even_if_its_own_row_is_missing() {
    let mut log = SessionLog::default();
    let waiting = recorded(&[(Seq::FIRST, "a")], Seq::FIRST);
    log.waiting_on(&waiting);
    let request = member(&asked(Seq::FIRST, "a"), 0).unwrap();
    log.install_request(Seq::FIRST, Some(request.clone()));
    assert_eq!(seqs(&log.open_approvals(&waiting)), [Seq::FIRST]);

    let mut answered = request.clone();
    answered.approval = Some(Box::new(Approval {
        source: ItemId { seq: Seq::new(500), member: 0 },
        decision: Some(Box::new(allow_once())),
        by_setting: false,
    }));
    replace(&mut log, vec![answered]);
    assert!(log.open_approvals(&waiting).is_empty());
    assert!(log.open_approvals(&RecordedApprovals::default()).is_empty());
    replace(&mut log, vec![member(&later(Seq::new(600)), 0).unwrap()]);
    log.install_request(Seq::FIRST, Some(request));
    assert!(log.open_approvals(&waiting).is_empty());
}
