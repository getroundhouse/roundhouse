use protocol::client::admin::ClientInUse;
use protocol::client::machines::ReadBuildLog;
use protocol::client::{ClientRequest, ClientResponse, ReplyOutcome};

use super::stand_ins::{doesnt_know, listing};
use crate::stand_in_hub::{self, Does};
use crate::{Connection, Hub};

/// Answers whether its client is in use, and refuses everything else, such as a build log read, which a test asks for
/// to know the hub has heard everything sent before it.
fn hub_that_hears() -> (Connection, flume::Receiver<ClientRequest>) {
    hub_that_hears_holding(None)
}

/// As [`hub_that_hears`], answering the first it hears of whether its client is in use only once `held` is sent
/// something.
fn hub_that_hears_holding(mut held: Option<flume::Receiver<()>>) -> (Connection, flume::Receiver<ClientRequest>) {
    stand_in_hub::pipe(move |request| {
        if let ClientRequest::Subscribe(subscribe) = &request {
            listing(subscribe)
        } else if in_use_said(&request).is_some() {
            let answers = Does::Answers(Box::new(ReplyOutcome::Response(ClientResponse::Ok)));
            match held.take() {
                Some(held) => Does::After(held, Box::new(answers)),
                None => answers,
            }
        } else {
            doesnt_know()
        }
    })
}

/// What `heard` says of whether its client is in use, in the order it heard them, until it has heard `count`.
fn said(heard: &flume::Receiver<ClientRequest>, count: usize) -> Vec<bool> {
    let mut said = Vec::new();
    waiting::thread::wait(format!("never heard {count}, only {said:?}"), || {
        said.extend(heard.try_iter().filter_map(|request| in_use_said(&request)));
        said.len() >= count
    });
    said
}

/// Everything `heard` hears of whether its client is in use, once any in-flight JSON report has finished and `hub` has
/// completed a subsequent request on the same connection.
fn said_by_now(hub: &Hub, heard: &flume::Receiver<ClientRequest>) -> Vec<bool> {
    waiting::thread::wait("in-use reports to settle", || hub.in_use_in_flight() == 0);
    let _ = hub.ask(ReadBuildLog { project: "p".into(), image: "i".into() }).wait();
    heard.try_iter().filter_map(|request| in_use_said(&request)).collect()
}

/// Whether its client is in use, if that's what `request` says.
fn in_use_said(request: &ClientRequest) -> Option<bool> {
    if let ClientRequest::ClientInUse(ClientInUse { in_use }) = request { Some(*in_use) } else { None }
}

#[test]
fn a_client_says_when_it_stops_and_starts_being_in_use_and_on_each_new_connection_only_that_it_isnt() {
    let (first, first_heard) = hub_that_hears();
    let (next, next_heard) = hub_that_hears();
    let (last, last_heard) = hub_that_hears();
    let hub = Hub::caught_up_on(&first);
    let on_connecting = said_by_now(&hub, &first_heard);

    hub.set_in_use(false);
    let stopping = said(&first_heard, 1);
    hub.set_in_use(false);
    let again = said_by_now(&hub, &first_heard);
    hub.set_in_use(true);
    let starting = said(&first_heard, 1);
    hub.set_in_use(false);
    let _ = said(&first_heard, 1);
    hub.carry_on_to(&next);
    let on_the_next = said(&next_heard, 1);
    hub.set_in_use(true);
    let _ = said(&next_heard, 1);
    hub.carry_on_to(&last);
    let on_the_last = said_by_now(&hub, &last_heard);

    assert_eq!(on_connecting, Vec::<bool>::new(), "said so on a new connection while in use");
    assert_eq!(stopping, [false]);
    assert_eq!(again, Vec::<bool>::new(), "said so again without a change");
    assert_eq!(starting, [true]);
    assert_eq!(on_the_next, [false], "didn't say so on a new connection while not in use");
    assert_eq!(on_the_last, Vec::<bool>::new(), "said so on a new connection once in use again");
}

/// Each change is sent on a separate thread, so without waiting their turn, quick changes could reach the hub in any
/// order, and the last it heard be older than the newest.
#[test]
fn a_hub_hears_each_change_in_turn_and_each_says_whats_newest_as_it_goes() {
    let (answer, held) = flume::bounded(1);
    let (connection, heard) = hub_that_hears_holding(Some(held));
    let hub = Hub::caught_up_on(&connection);

    hub.set_in_use(false);
    let first = said(&heard, 1);
    for in_use in [true, false, true] {
        hub.set_in_use(in_use);
    }
    waiting::thread::wait("queued in-use reports to wait their turn or send early", || {
        hub.in_use_waiting() == 3 || hub.in_use_in_flight() < 4 || !heard.is_empty()
    });
    let _ = hub.ask(ReadBuildLog { project: "p".into(), image: "i".into() }).wait();
    let while_unanswered: Vec<bool> = heard.try_iter().filter_map(|request| in_use_said(&request)).collect();
    answer.send(()).unwrap();
    let once_answered = said(&heard, 3);

    assert_eq!(first, [false]);
    assert_eq!(while_unanswered, Vec::<bool>::new(), "said more before the first was answered");
    assert_eq!(once_answered, [true, true, true], "said what was newest when it was sent");
}
