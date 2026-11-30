//! A hub and a worker on a link each, over connections that come and go: what each writes to use the link, and what
//! the link sees to for them.

#![cfg(test)]

mod room;
mod support;
mod unreadable;

use link::{Arrived, Ended, Failed, Withdrawn};

use support::{Prompt, PullRequest, SetupLog, SetupWorkspace, ToHub, ToWorker, connect, hub, soon, until, worker};

#[tokio::test]
async fn setup_is_taken_once_and_answered_once_though_its_connection_drops_while_it_runs() {
    let ((hub, _from_worker), (worker, mut from_hub)) = (hub(1), worker(2));
    let first = connect(&hub, &worker);

    let setup = hub.deliver(SetupWorkspace { path: "/work" });
    let Some(Arrived::Delivered(Ok(asked), taken)) = soon(from_hub.next()).await else { panic!("setup arrived") };
    first.dropped().await;
    let _second = connect(&hub, &worker);
    taken.answer(ToHub::SetupDone { code: 0 });
    let done = soon(setup).await;
    hub.say(ToWorker::WatchTerminal).await;
    let next = soon(from_hub.next()).await;

    assert_eq!(asked, ToWorker::SetupWorkspace { path: "/work".to_owned() });
    assert_eq!(done, Ok(0), "its answer came on the connection after the one it was asked on");
    assert!(matches!(next, Some(Arrived::Said(Ok(ToWorker::WatchTerminal)))), "and setup didn't arrive again");
    until(|| hub.kept() + worker.kept() == 0).await;
}

#[tokio::test]
async fn a_read_fails_with_its_connection_and_is_asked_again_on_the_next() {
    let ((hub, _from_worker), (worker, mut from_hub)) = (hub(1), worker(2));
    let with_no_connection = hub.read(SetupLog { path: "/work" }).await;
    let first = connect(&hub, &worker);
    let reading = tokio::spawn({
        let hub = hub.clone();
        async move { hub.read(SetupLog { path: "/work" }).await }
    });
    let Some(Arrived::Read(Ok(_), replying)) = soon(from_hub.next()).await else { panic!("the read arrived") };

    first.dropped().await;
    let failed = soon(reading).await.expect("the read ended");
    let replied_late = replying.answer(ToHub::SetupLogIs { text: "too late".to_owned() });
    let _second = connect(&hub, &worker);
    let again = tokio::spawn(async move { hub.read(SetupLog { path: "/work" }).await });
    let Some(Arrived::Read(Ok(_), replying)) = soon(from_hub.next()).await else { panic!("it was asked again") };
    replying.answer(ToHub::SetupLogIs { text: "+ cargo build".to_owned() });

    assert_eq!((with_no_connection, failed), (Err(Failed::Lost), Err(Failed::Lost)));
    assert!(!replied_late, "a reply goes only on the connection its read came on");
    assert_eq!(soon(again).await.expect("the read ended"), Ok("+ cargo build".to_owned()));
}

#[tokio::test]
async fn each_connection_starts_with_what_is_held_then_what_was_kept_then_the_picture_of_what_that_led_to() {
    let ((hub, mut from_worker), (worker, mut from_hub)) = (hub(1), worker(2));
    let credential = |credential: &str| ToWorker::GitCredentialSet { credential: credential.to_owned() };
    hub.hold("git credential", credential("first"));
    worker.tell(ToHub::AgentEvent { seq: 1 });
    worker.picture(|| vec![ToHub::AgentTail { text: "writing".to_owned() }]);

    let first = connect(&hub, &worker);
    let held = soon(from_hub.next()).await;
    let (kept, picture) = (soon(from_worker.next()).await, soon(from_worker.next()).await);
    worker.say(ToHub::AgentDelta { text: "a".to_owned() }).await;
    worker.tell(ToHub::AgentEvent { seq: 2 });
    worker.say(ToHub::AgentDelta { text: "b".to_owned() }).await;
    let since = [soon(from_worker.next()).await, soon(from_worker.next()).await, soon(from_worker.next()).await];
    hub.hold("git credential", credential("changed"));
    let changed = soon(from_hub.next()).await;
    first.dropped().await;
    hub.hold("git credential", credential("second"));
    let _second = connect(&hub, &worker);
    let (held_again, picture_again) = (soon(from_hub.next()).await, soon(from_worker.next()).await);

    assert!(matches!(&held, Some(Arrived::Said(Ok(set))) if *set == credential("first")));
    let Some(Arrived::Delivered(Ok(ToHub::AgentEvent { seq: 1 }), first_event)) = kept else {
        panic!("the event kept from before the connection arrived")
    };
    assert!(matches!(picture, Some(Arrived::Said(Ok(ToHub::AgentTail { .. })))), "after what was kept");
    let [Some(Arrived::Said(Ok(a))), Some(Arrived::Delivered(Ok(event), second_event)), Some(Arrived::Said(Ok(b)))] =
        since
    else {
        panic!("a delta, an event and a delta arrived, in the order they were sent")
    };
    assert_eq!(event, ToHub::AgentEvent { seq: 2 });
    assert_eq!((a, b), (ToHub::AgentDelta { text: "a".to_owned() }, ToHub::AgentDelta { text: "b".to_owned() }));
    assert!(matches!(&changed, Some(Arrived::Said(Ok(set))) if *set == credential("changed")), "said as it changes");
    assert!(matches!(&held_again, Some(Arrived::Said(Ok(set))) if *set == credential("second")), "the latest held");
    assert!(matches!(picture_again, Some(Arrived::Said(Ok(ToHub::AgentTail { .. })))), "the events came once");
    assert_eq!(worker.kept(), 2, "the worker keeps both events until the hub is done with them");
    first_event.done();
    second_event.done();
    until(|| worker.kept() == 0).await;
}

#[tokio::test]
async fn a_prompt_taken_back_says_whether_the_worker_can_have_it() {
    let ((hub, _from_worker), (worker, mut from_hub)) = (hub(1), worker(2));

    let never_written = hub.deliver(Prompt { seq: 1 }).withdraw();
    let _connected = connect(&hub, &worker);
    let written = hub.deliver(Prompt { seq: 2 });
    let Some(Arrived::Delivered(Ok(arrived), taken)) = soon(from_hub.next()).await else { panic!("it arrived") };
    let written = written.withdraw();
    taken.answer(ToHub::PromptTaken { seq: 2 });

    assert_eq!(never_written, Withdrawn::Unsent(ToWorker::Prompt { seq: 1 }), "so the worker never gets it");
    assert_eq!(arrived, ToWorker::Prompt { seq: 2 });
    assert_eq!(written, Withdrawn::MaybeTaken(ToWorker::Prompt { seq: 2 }));
    until(|| hub.kept() + worker.kept() == 0).await;
}

#[tokio::test]
async fn what_is_taken_and_dropped_is_done_with_and_what_nobody_waits_for_still_arrives() {
    let ((hub, mut from_worker), (worker, mut from_hub)) = (hub(1), worker(2));
    let _connected = connect(&hub, &worker);

    worker.tell(ToHub::AgentEvent { seq: 1 });
    let Some(Arrived::Delivered(Ok(_), taken)) = soon(from_worker.next()).await else { panic!("it arrived") };
    drop(taken);
    until(|| worker.kept() == 0).await;
    drop(hub.deliver(Prompt { seq: 3 }));
    let Some(Arrived::Delivered(Ok(arrived), taken)) = soon(from_hub.next()).await else { panic!("it arrived") };
    taken.answer(ToHub::PromptTaken { seq: 3 });

    assert_eq!(arrived, ToWorker::Prompt { seq: 3 }, "giving up on the answer doesn't take the prompt back");
    until(|| hub.kept() + worker.kept() == 0).await;
}

#[tokio::test]
async fn a_worker_asks_again_the_hub_that_starts_in_place_of_one_that_took_what_it_asked_and_never_answered() {
    let ((hub, mut from_worker), (worker, _from_hub)) = (hub(1), worker(2));
    let first = connect(&hub, &worker);
    let asked = worker.deliver(PullRequest);
    let Some(Arrived::Delivered(Ok(ToHub::PullRequest), _taken)) = soon(from_worker.next()).await else {
        panic!("the first hub was asked")
    };

    first.dropped().await;
    let (started_again, mut from_worker) = support::hub(3);
    let _second = connect(&started_again, &worker);
    let Some(Arrived::Delivered(Ok(ToHub::PullRequest), taken)) = soon(from_worker.next()).await else {
        panic!("the hub that started again was asked")
    };
    taken.answer(ToWorker::PullRequestIs { number: 7 });

    assert_eq!(soon(asked).await, Ok(7));
}

#[tokio::test]
async fn a_worker_gone_for_good_fails_whatever_waited_for_it() {
    let ((hub, _from_worker), (worker, mut from_hub)) = (hub(1), worker(2));
    let connected = connect(&hub, &worker);
    let setup = hub.deliver(SetupWorkspace { path: "/work" });
    let reading = tokio::spawn({
        let hub = hub.clone();
        async move { hub.read(SetupLog { path: "/work" }).await }
    });
    let _arrived = (soon(from_hub.next()).await, soon(from_hub.next()).await);

    hub.gone();

    assert_eq!(
        (soon(setup).await, soon(reading).await.expect("the read ended")),
        (Err(Failed::Gone), Err(Failed::Gone))
    );
    assert_eq!(hub.kept(), 0, "nothing is kept for whatever takes its place");
    assert!(matches!(soon(connected.hub).await, Ok(Ended::LetGo)), "and its connection is let go of");
}

#[tokio::test]
async fn a_connection_takes_the_place_of_the_one_before_it_which_is_let_go_of() {
    let ((hub, _from_worker), (worker, mut from_hub)) = (hub(1), worker(2));
    let first = connect(&hub, &worker);
    until(|| worker.connection().is_some()).await;
    let asked_on = worker.connection().expect("there's a connection");

    let _second = connect(&hub, &worker);
    let let_go = (soon(first.hub).await, soon(first.worker).await);
    let for_the_first_only = worker.say_on(asked_on, ToHub::TerminalPicture { rows: 24 }).await;
    hub.say(ToWorker::WatchTerminal).await;

    // Whichever end is let go of first closes the connection, which may be how the other hears of it.
    let let_go_or_closed = |ended: &Result<Ended, _>| matches!(ended, Ok(Ended::LetGo | Ended::Closed));
    assert!(let_go_or_closed(&let_go.0) && let_go_or_closed(&let_go.1), "{let_go:?}");
    assert!(!for_the_first_only, "what was only for the connection that asked for it isn't said on the next");
    assert!(matches!(soon(from_hub.next()).await, Some(Arrived::Said(Ok(ToWorker::WatchTerminal)))));
}
