use std::time::Duration;

use protocol::client::{ClientRequest, ClientResponse, ErrorCode, ReplyOutcome, log, subscriptions};
use protocol::model::{PromptLine, Seq, Session};

use super::super::{FollowError, OpenSession, View};
use super::{answered_simply, answers, follows_session, refused, requests_until_unsubscribed, session, until};
use crate::stand_in_hub::refusing_every_start;
use crate::{ClientError, Connection, Hub, stand_in_hub};

const GONE: &str = "gone";

fn connect(list: ReplyOutcome) -> (Connection, flume::Receiver<ClientRequest>) {
    stand_in_hub::pipe(move |request| {
        answers(if matches!(request, ClientRequest::SessionPromptList(_)) {
            Some(list.clone())
        } else if follows(&request, GONE) {
            Some(refusing_every_start(&request, ErrorCode::NotFound, "no such session"))
        } else {
            answered_simply(&request)
        })
    })
}

fn follows(request: &ClientRequest, id: &str) -> bool {
    let ClientRequest::Subscribe(subscribe) = request else { return false };
    let follows = |start: &subscriptions::Subscription| matches!(&start.subject, subscriptions::Subject::Session { id: followed, .. } if followed.as_str() == id);
    subscribe.start.iter().any(follows)
}

fn listed(lines: Vec<PromptLine>) -> ReplyOutcome {
    ReplyOutcome::Response(ClientResponse::Prompts(log::Prompts { prompts: lines }))
}

fn seqs(open: &OpenSession) -> Vec<Seq> {
    open.read(|log| log.prompt_lines().map(PromptLine::seq).collect())
}

fn lists_asked(requests: &[ClientRequest]) -> usize {
    requests.iter().filter(|r| matches!(r, ClientRequest::SessionPromptList(_))).count()
}

#[test]
fn the_hubs_prompts_are_listed_once_its_subscription_has_started() {
    let (client, heard) = connect(listed(vec![PromptLine::new(Seq::new(3), "far back", 0)]));

    let hub = Hub::caught_up_on(&client);
    let open = hub.open_session(&session(), View::Own);
    until("listed", || seqs(&open) == [Seq::new(3)]);
    let errors = open.take_errors();
    drop(open);

    assert!(errors.is_empty(), "{errors:?}");
    let requests = requests_until_unsubscribed(&heard, Vec::new());
    assert_eq!(lists_asked(&requests), 1, "{requests:?}");
    let subscribed = requests.iter().position(|r| follows_session(r).is_some());
    let listed = requests.iter().position(|r| matches!(r, ClientRequest::SessionPromptList(_)));
    assert!(subscribed < listed, "it subscribes before it lists, so the list misses nothing: {requests:?}");
}

#[test]
fn a_hub_that_fails_to_list_prompts_goes_on_being_followed_and_is_asked_again_on_a_new_connection() {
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
    let (again, heard_again) = connect(listed(vec![PromptLine::new(Seq::new(3), "far back", 0)]));
    hub.carry_on_to(&again);
    until("listed on the new connection", || seqs(&open) == [Seq::new(3)]);

    assert!(open.take_errors().is_empty());
    drop(open);
    for connection in [heard, heard_again] {
        let requests = requests_until_unsubscribed(&connection, Vec::new());
        assert_eq!(lists_asked(&requests), 1, "once on each connection: {requests:?}");
    }
}

#[test]
fn a_session_thats_been_deleted_is_let_go_of_rather_than_reported() {
    let (client, heard) = connect(listed(Vec::new()));

    let hub = Hub::caught_up_on(&client);
    let open = hub.open_session(&Session { id: GONE.into(), ..session() }, View::Own);

    open.follow.changed.recv_timeout(Duration::from_secs(10)).expect("never heard back");
    let mut requests = std::iter::from_fn(|| heard.recv_timeout(Duration::from_secs(10)).ok());
    assert!(requests.any(|r| follows_session(&r).is_some()), "it never asked");
    let errors = open.take_errors();
    assert!(errors.is_empty(), "{errors:?}");
    assert!(!open.follow.connected());
}
