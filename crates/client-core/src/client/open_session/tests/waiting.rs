use protocol::model::{OpenApproval, Seq, Session};

use super::super::View;
use super::session;
use super::views::server;
use crate::Hub;
use crate::session_log::RecordedApprovals;

/// Pages before the newest two, which a view opened at the end doesn't load.
const ASKED_AT: Seq = Seq::new(9);

#[test]
fn a_chat_opened_while_a_request_from_long_before_waits_fetches_that_request() {
    let peer = server(1);
    let waiting = vec![OpenApproval { seq: ASKED_AT, approval_id: "z".into() }];
    let session = Session { open_approvals: waiting, ..session() };
    let recorded = RecordedApprovals::of(&session);

    let hub = Hub::caught_up_on(&peer.connection);
    let open = hub.open_transcript(&session, View::Own);

    let asked =
        || open.read(|log| log.open_approvals(&recorded).iter().map(|item| item.order.id.seq).collect::<Vec<_>>());
    waiting::thread::wait("the request is fetched", || asked() == [ASKED_AT]);
    assert_eq!(peer.approvals.try_iter().collect::<Vec<_>>(), [ASKED_AT]);
}
