use protocol::client::{ClientRequest, ClientResponse, ErrorCode, ReplyOutcome, log};
use protocol::event::CompactedBy;
use protocol::model::{CompactionLine, Place, Seq};

use super::super::{FollowError, OpenSession, View};
use super::{answered_simply, answers, follows_session, refused, requests_until_unsubscribed, session, until};
use crate::{ClientError, Connection, Hub, stand_in_hub};

fn connect(list: ReplyOutcome) -> (Connection, flume::Receiver<ClientRequest>) {
    stand_in_hub::pipe(move |request| {
        answers(if matches!(request, ClientRequest::SessionCompactionList(_)) {
            Some(list.clone())
        } else if matches!(request, ClientRequest::SessionPromptList(_)) {
            Some(ReplyOutcome::Response(ClientResponse::Prompts(log::Prompts { prompts: Vec::new() })))
        } else {
            answered_simply(&request)
        })
    })
}

fn listed(lines: Vec<CompactionLine>) -> ReplyOutcome {
    ReplyOutcome::Response(ClientResponse::Compactions(log::Compactions { compactions: lines }))
}

fn far_back(seq: Seq) -> CompactionLine {
    CompactionLine {
        seq,
        place: Place::new(seq.get()),
        by: CompactedBy::Agent,
        before_tokens: Some(467_499),
        after_tokens: Some(15_694),
    }
}

fn seqs(open: &OpenSession) -> Vec<Seq> {
    open.read(|log| log.compaction_lines().map(|line| line.seq).collect())
}

fn lists_asked(requests: &[ClientRequest]) -> usize {
    requests.iter().filter(|r| matches!(r, ClientRequest::SessionCompactionList(_))).count()
}

#[test]
fn the_hubs_compactions_are_listed_once_its_subscription_has_started() {
    let (client, heard) = connect(listed(vec![far_back(Seq::new(3))]));

    let hub = Hub::caught_up_on(&client);
    let open = hub.open_session(&session(), View::Own);
    until("listed", || seqs(&open) == [Seq::new(3)]);
    let errors = open.take_errors();
    drop(open);

    assert!(errors.is_empty(), "{errors:?}");
    let requests = requests_until_unsubscribed(&heard, Vec::new());
    assert_eq!(lists_asked(&requests), 1, "{requests:?}");
    let subscribed = requests.iter().position(|r| follows_session(r).is_some());
    let listed = requests.iter().position(|r| matches!(r, ClientRequest::SessionCompactionList(_)));
    assert!(subscribed < listed, "it subscribes before it lists, so the list misses nothing: {requests:?}");
}

#[test]
fn a_hub_that_fails_to_list_compactions_goes_on_being_followed_and_is_asked_again_on_a_new_connection() {
    let (client, heard) = connect(refused(ErrorCode::Internal, "the disk is full"));
    let hub = Hub::caught_up_on(&client);
    let open = hub.open_session(&session(), View::Own);
    let mut errors = Vec::new();

    until("told of the failure", || {
        errors.extend(open.take_errors());
        !errors.is_empty()
    });

    assert!(open.follow.connected(), "the chat goes on without the list");
    assert!(
        matches!(&errors[..], [FollowError::Asked(ClientError::Api(e))] if e.message == "the disk is full"),
        "{errors:?}"
    );
    assert!(seqs(&open).is_empty());

    // Kept here too, so the connection is still open for the follower to let go of its subscription on.
    let (again, heard_again) = connect(listed(vec![far_back(Seq::new(3))]));
    hub.carry_on_to(&again);
    until("listed on the new connection", || seqs(&open) == [Seq::new(3)]);

    assert!(open.take_errors().is_empty());
    drop(open);
    for connection in [heard, heard_again] {
        let requests = requests_until_unsubscribed(&connection, Vec::new());
        assert_eq!(lists_asked(&requests), 1, "once on each connection: {requests:?}");
    }
}
