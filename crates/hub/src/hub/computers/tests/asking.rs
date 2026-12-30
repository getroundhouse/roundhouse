//! Who can answer a request, and for how long.

use std::time::Instant;

use protocol::capability::approvals::{Decision, Remember};
use protocol::client::ErrorCode;
use protocol::client::reader::CommandState as State;
use protocol::computer::{Answer, Refusal};
use protocol::event::{AgentRunState, EventBody, ExitReason, TurnOutcome};
use protocol::fixtures::turn_ended;
use tokio::runtime::Handle;

use super::super::{CommandState, Ran};
use super::{Desk, Settled, Working, refused};
use crate::hub::Edit;
use crate::hub::stand_in_workers::the_agent_says;
use crate::incoming::ClientAccess;

fn allows() -> Decision {
    Decision::Allow { remember: Remember::Conversation }
}

#[tokio::test]
async fn a_computer_approval_needs_time_and_the_original_registration_at_the_writer() {
    let work = Working::new().await;
    let desk = Desk::allowing(&work.hub, "studio").await;

    let (ran, ()) = tokio::join!(work.run("call-1", &desk, "touch ran"), async {
        let (id, _) = work.waiting().await;
        let (access, _registered) = ClientAccess::for_test("phone");
        let expired = Edit::new(&work.hub, &access, Instant::now()).unwrap();
        assert_eq!(expired.answer_computer_request(&work.chat, &id, Answer::RunOnce).await, Err(rrpc::Error::Timeout));
        for failure in [rrpc::Error::Unauthorized, rrpc::Error::Unavailable] {
            let (access, registration) = ClientAccess::for_test("phone");
            let edit = Edit::new(&work.hub, &access, Instant::now() + waiting::LIMIT).unwrap();
            let mut call = std::pin::pin!(edit.answer_computer_request(&work.chat, &id, Answer::CommandsForChat));
            {
                let _writer = work.hub.store.holding_writes();
                let mut cx = std::task::Context::from_waker(std::task::Waker::noop());
                assert!(call.as_mut().poll(&mut cx).is_pending());
                if failure == rrpc::Error::Unauthorized {
                    registration.send_replace(true);
                } else {
                    drop(registration);
                }
            }
            assert_eq!(call.await, Err(failure));
            assert_eq!(work.requests()[0].2, None);
        }
        work.answer(&id, Answer::Deny).await.unwrap();
    });

    assert_eq!(refused(ran), Refusal::Declined);
    assert!(!desk.has("ran"));
}

/// An agent speaks to the hub only through its worker's events and its tools.
#[tokio::test]
async fn neither_an_agent_nor_an_earlier_client_can_allow_its_request() {
    let work = Working::new().await;
    let desk = Desk::allowing(&work.hub, "studio").await;

    let (ran, (from_client, open)) = tokio::join!(work.run("call-1", &desk, "touch ran"), async {
        let (id, _) = work.waiting().await;
        let status = work.hub.store.saved_schedule(&work.chat).unwrap().status();
        assert_eq!(status, protocol::client::chat_controls::ChatStatus::WaitingApproval);
        let resolved = EventBody::ApprovalResolved {
            approval_id: id.clone(),
            decision: Some(Box::new(allows())),
            by_setting: true,
        };
        the_agent_says(&work.hub, &work.asked, &work.chat, [resolved]).await;
        let scheduler = work.hub.scheduler(&work.chat).await.unwrap();
        let from_client = protocol::client::ApiError::from(scheduler.decide(id.clone(), allows()).await.unwrap_err());
        let open = work.requests()[0].2;
        scheduler.decide(id, Answer::Deny.decision()).await.unwrap();
        (from_client, open)
    });

    assert_eq!(from_client.code, ErrorCode::Unsupported);
    assert_eq!(open, None, "the person is still being asked");
    assert_eq!(refused(ran), Refusal::Declined);
    assert!(!desk.has("ran"));
}

#[tokio::test]
async fn a_request_takes_just_one_answer() {
    let work = Working::new().await;
    let desk = Desk::allowing(&work.hub, "studio").await;

    let (ran, (command, (first, second))) = tokio::join!(work.run("call-1", &desk, "true"), async {
        let (id, _) = work.waiting().await;
        let [item] = work.items().try_into().unwrap();
        assert_eq!(item.state, State::Asked { approval: id.clone() });
        (item.id, tokio::join!(work.answer(&id, Answer::RunOnce), work.answer(&id, Answer::Deny)))
    });

    let answered = [first, second];
    assert!(answered.contains(&Ok(())) && answered.contains(&Err(Refusal::AlreadyAnswered)), "{answered:?}");
    let ran = ran.unwrap();
    assert_eq!(matches!(ran.state, CommandState::Done(Ran::Finished(_))), first.is_ok());
    assert_eq!(ran.id, command);
    let [item] = work.items().try_into().unwrap();
    assert_eq!(item.id, command);
    assert!(matches!(item.state, State::Ended(_)));
}

#[tokio::test]
async fn a_request_lapses_with_the_turn_that_made_it() {
    let work = Working::new().await;
    let desk = Desk::allowing(&work.hub, "studio").await;

    let (ran, id) = tokio::join!(work.run("call-1", &desk, "touch ran"), async {
        let (id, _) = work.waiting().await;
        let ended = [turn_ended(TurnOutcome::Success), EventBody::AgentState { state: AgentRunState::Idle }];
        the_agent_says(&work.hub, &work.asked, &work.chat, ended).await;
        id
    });
    let between_turns = work.run("call-2", &desk, "touch ran").await;

    assert_eq!(refused(ran), Refusal::Expired);
    assert_eq!(between_turns.err(), Some(Refusal::ChatUnavailable));
    assert_eq!(work.requests().len(), 1, "nobody is asked between turns");
    assert_eq!(work.requests()[0].2, Some(Settled::Withdrawn));
    assert_eq!(work.answer(&id, Answer::RunOnce).await, Err(Refusal::Expired));
    assert!(!desk.has("ran"));
}

#[tokio::test]
async fn an_agent_that_has_been_replaced_can_use_nothing() {
    let work = Working::new().await;
    let desk = Desk::allowing(&work.hub, "studio").await;
    let earlier = work.run("call-1", &desk, "touch ran");

    let exited =
        EventBody::AgentExited { reason: ExitReason::Requested, code: None, signal: None, stderr_tail: Vec::new() };
    the_agent_says(&work.hub, &work.asked, &work.chat, [exited]).await;
    let gone = earlier.await.err();

    assert_eq!(gone, Some(Refusal::ChatUnavailable));
    assert!(!desk.has("ran"));
}

/// Only the device a connection has proved can offer a computer, and only while it's connected.
#[tokio::test]
async fn a_connected_computer_is_listed_once_its_person_allows_the_hub_and_until_it_goes() {
    let work = Working::new().await;
    let prompt = work.hub.store.submitted(&work.chat, &"work".into()).unwrap().unwrap().at;
    let listed = async |prompt| {
        work.hub
            .computers_offered(&work.chat, prompt)
            .await
            .unwrap()
            .into_iter()
            .map(|found| (found.device.id, found.here))
            .collect::<Vec<_>>()
    };

    let desk = Desk::connected(&work.hub, "studio");
    let _phone = work.hub.seven_for_test("phone", Handle::current());
    let before = (listed(prompt).await, work.run("call-1", &desk, "true").await.err());
    desk.advertise().await;
    let still_off = work.run("call-1", &desk, "true").await.err();
    desk.allow(Some("first")).await;
    let on = listed(prompt).await;
    assert_eq!(listed(None).await, [("studio".into(), false)]);
    desk.disconnect(&work.hub).await;
    let after = (listed(prompt).await, work.run("call-1", &desk, "true").await.err());

    assert_eq!(before, (vec![], Some(Refusal::AccessOff)));
    assert_eq!(still_off, Some(Refusal::AccessOff));
    assert_eq!(on, [("studio".into(), true)]);
    assert_eq!(after, (vec![], Some(Refusal::NotConnected)));
}
