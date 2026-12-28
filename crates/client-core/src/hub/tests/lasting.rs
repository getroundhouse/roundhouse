use std::path::Path;

use protocol::client::chat_view::{PromptRefusal, Saved};
use protocol::client::machines::{BuildLog, ReadBuildLog};
use protocol::client::v7::ClientToHub;
use protocol::client::{ClientRequest, ClientResponse, ReplyOutcome};
use protocol::prompt::Prompt;

use super::stand_ins::{doesnt_know, listing};
use crate::client::queries::{Peer, Query, control_pipe};
use crate::stand_in_hub::{self, Does};
use crate::{ClientError, Connection, Hub, View, Written};

fn log() -> BuildLog {
    BuildLog { text: "done".into() }
}

/// Holds a build log read until `release` is sent something, then does what `then` says.
fn hub_holding(
    socket: &Path,
    release: flume::Receiver<()>,
    then: fn() -> Does,
) -> (Connection, flume::Receiver<ClientRequest>) {
    let heard = stand_in_hub::listen(socket, move |request| {
        if let ClientRequest::Subscribe(subscribe) = &request {
            listing(subscribe)
        } else if reading_log(&request) {
            Does::After(release.clone(), Box::new(then()))
        } else {
            doesnt_know()
        }
    });
    (stand_in_hub::connect_at(socket, "test").unwrap(), heard)
}

fn answers() -> Does {
    Does::Answers(Box::new(ReplyOutcome::Response(ClientResponse::BuildLog(log()))))
}

/// A `Hub` carried on to another stand-in once the first has heard what `asks` asked, with what lets the first go on.
struct CarriedOn<T> {
    hub: Hub,
    asked: T,
    release: flume::Sender<()>,
    _dir: tempfile::TempDir,
}

fn carried_on_after<T>(
    then: fn() -> Does,
    asks: impl FnOnce(&Hub) -> T,
    heard: fn(&ClientRequest) -> bool,
) -> CarriedOn<T> {
    let dir = tempfile::tempdir().unwrap();
    let (release, released) = flume::bounded(1);
    let (first, first_heard) = hub_holding(&dir.path().join("first.sock"), released, then);
    let (_, never) = flume::bounded(1);
    let (next, _) = hub_holding(&dir.path().join("next.sock"), never, then);
    let hub = Hub::caught_up_on(&first);
    let asked = asks(&hub);
    waiting::thread::wait("the first connection never heard it", || first_heard.try_iter().any(|r| heard(&r)));
    hub.carry_on_to(&next);
    CarriedOn { hub, asked, release, _dir: dir }
}

fn reading_log(request: &ClientRequest) -> bool {
    matches!(request, ClientRequest::ReadBuildLog(_))
}

#[test]
fn the_calls_a_hub_waits_for_include_one_started_on_the_connection_before() {
    let on =
        carried_on_after(answers, |hub| hub.ask(ReadBuildLog { project: "p".into(), image: "i".into() }), reading_log);
    let finished = on.hub.commands().finished();
    let before = finished.try_recv().is_ok();
    on.release.send(()).unwrap();

    assert!(!before, "finished with the call on the connection before still under way");
    finished.recv_timeout(waiting::LIMIT).expect("never finished once it was answered");
    assert!(on.asked.wait().is_ok());
}

#[test]
fn a_call_whose_connection_goes_unanswered_is_waited_for_no_more() {
    let on = carried_on_after(
        || Does::HangsUp,
        |hub| hub.ask(ReadBuildLog { project: "p".into(), image: "i".into() }),
        reading_log,
    );
    let finished = on.hub.commands().finished();
    on.release.send(()).unwrap();

    finished.recv_timeout(waiting::LIMIT).expect("still waited for once its connection went");
    assert!(matches!(on.asked.wait(), Err(ClientError::Rpc(rrpc::Error::Disconnected))));
}

/// A `Hub` carried on to another connection with the prompt `asks` submitted still unanswered on the first.
fn submitted_on_the_connection_before<T>(asks: impl FnOnce(&Hub) -> T) -> (Hub, T, Query) {
    let connect = || {
        let (connection, _) = control_pipe("phone");
        let (send, submitted) = flume::unbounded();
        connection.use_client_seven(ClientToHub::client(Peer(send)), |_| panic!("unexpected read")).unwrap();
        (connection, submitted)
    };
    let ((first, submitted), (next, _never)) = (connect(), connect());
    let hub = Hub::caught_up_on(&first);
    let asked = asks(&hub);
    let query = submitted.recv_timeout(waiting::LIMIT).unwrap();
    hub.carry_on_to(&next);
    (hub, asked, query)
}

/// Whether it's answered or its connection goes first.
fn ends_either_way(query: &Query, answered: bool) {
    if answered {
        query.answers(Ok::<_, PromptRefusal>(Saved::Queued));
    } else {
        query.respond.send(Err(rrpc::Error::Disconnected)).unwrap();
    }
}

#[test]
fn a_prompt_sent_on_the_connection_before_is_on_its_way_until_that_ends() {
    let session = protocol::fixtures::session("s");
    for answered in [true, false] {
        let (hub, (sending, _chat), query) = submitted_on_the_connection_before(|hub| {
            let chat = hub.open_transcript(&session, View::Own);
            (chat.start_sending(Written::new(Prompt::new("hello"))), chat)
        });
        assert!(hub.is_sending(&session.id), "not on its way once the hub carried on");

        ends_either_way(&query, answered);

        assert_eq!(sending.wait().is_ok(), answered);
        assert!(!hub.is_sending(&session.id), "still on its way");
    }
}

#[test]
fn a_prompt_queued_on_the_connection_before_shows_until_that_ends() {
    let id = protocol::fixtures::session("s").id;
    for answered in [true, false] {
        let (hub, queueing, query) =
            submitted_on_the_connection_before(|hub| hub.start_queueing(&id, Written::new(Prompt::new("later"))));
        assert_eq!(hub.queueing(&id, None).len(), 1, "not shown once the hub carried on");

        ends_either_way(&query, answered);

        assert_eq!(queueing.wait().is_ok(), answered);
        assert!(hub.queueing(&id, None).is_empty(), "still shown");
    }
}
