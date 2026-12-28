use protocol::event::EventBody;
use protocol::fixtures;
use protocol::model::{ApprovalId, OpenApproval};

use super::*;
use crate::store::tests::store_with_session;
use crate::store::{cancelled_approval, lock};

fn asked(id: &str) -> EventBody {
    fixtures::approval_request(id, fixtures::to_run("ls")).into()
}

fn answered(id: &str) -> EventBody {
    cancelled_approval(ApprovalId::from(id))
}

/// What's open once `body` is logged.
fn append(store: &Store, body: &EventBody) -> Vec<OpenApproval> {
    store.append(&"s".into(), None, body).unwrap();
    store.get_session(&"s".into()).unwrap().session.open_approvals
}

fn open(at: &[(u64, &str)]) -> Vec<OpenApproval> {
    at.iter().map(|&(seq, id)| OpenApproval { seq: Seq::new(seq), approval_id: ApprovalId::from(id) }).collect()
}

/// It's open in the same commit as the event. A list the hub can't read fails the chat's row, rather than say nothing
/// waits.
#[test]
fn an_approval_is_open_on_the_record_from_its_request_until_its_resolved() {
    let dir = tempfile::tempdir().unwrap();
    let store = store_with_session(dir.path());

    assert_eq!(append(&store, &asked("a")), open(&[(1, "a")]));
    assert_eq!(append(&store, &EventBody::Unknown), open(&[(1, "a")]));
    assert_eq!(append(&store, &asked("b")), open(&[(1, "a"), (3, "b")]));
    assert_eq!(append(&store, &asked("b")), open(&[(1, "a"), (3, "b")]), "asked again, it's open already");

    let before = store.get_session(&"s".into()).unwrap().session.rev;
    assert_eq!(append(&store, &answered("a")), open(&[(3, "b")]));
    assert!(store.get_session(&"s".into()).unwrap().session.rev > before, "a copy from before is older");
    assert_eq!(append(&store, &answered("a")), open(&[(3, "b")]), "resolved already");
    assert_eq!(store.open_approvals(&"s".into()).unwrap(), [ApprovalId::from("b")]);
    assert_eq!(append(&store, &answered("b")), []);

    lock(&store.writer).execute("UPDATE chats SET open_approvals = 'not a list' WHERE id = 's'", []).unwrap();
    assert!(store.get_session(&"s".into()).is_err(), "and isn't read as none");
}
