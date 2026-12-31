//! The workspace can close admission after a chat decided what to offer.

use protocol::worker::executions::{Execution, WorkerEvent};

use super::super::{Agents, Hold, Refusal, ScheduleControl, Timing, Waiting};
use super::bench::{Bench, claude, codex, pending, queued};
use crate::lifecycle::{Evidence, Input};
use crate::store::{Schedule, StoreError};

fn release_workspace(b: &Bench) {
    let w = "w".into();
    let action = b.store.lifecycle(&w).unwrap().action().unwrap();
    let checked = Evidence::Inspected { files_at_risk: true };
    b.store.advance_workspace(&w, Input::Observed(action, checked), None).unwrap().unwrap();
}

#[tokio::test]
async fn claiming_a_workspace_keeps_earlier_input_and_refuses_new_input_even_before_the_chats_hear() {
    let b = Bench::beside_other_chats().await;
    let w = "w".into();
    b.submits("t", "b", Timing::Now).unwrap();
    b.submits("s", "c", Timing::Later).unwrap();
    assert!(b.store.advance_workspace(&w, Input::Archive, None).unwrap().is_some());
    assert!(b.store.advance_workspace(&w, Input::Archive, None).unwrap().is_none());

    assert_eq!(b.store.saved_schedule(&"t".into()).unwrap().queue[0].id.as_str(), "b");
    assert_eq!(b.saved_queue(), [queued("c")]);
    for chat in ["s", "t"] {
        for timing in [Timing::Now, Timing::Later] {
            assert!(matches!(b.submits(chat, "late", timing), Err(StoreError::Refused(Refusal::WorkspaceNotOpen))));
        }
    }
    assert!(b.store.send_prompt_now(&mut Schedule::new("s".into()), &"c".into()).is_err());
    b.submits("t", "b", Timing::Now).unwrap();
    b.submits("u", "elsewhere", Timing::Now).unwrap();
}

#[tokio::test]
async fn an_earlier_decision_cannot_switch_promote_or_start_delivery_after_a_hold() {
    for hold in [Hold::WorkspaceUnavailable, Hold::ChatClosed, Hold::SetupRunning] {
        let mut b = Bench::new().await;
        b.disconnect().await;
        b.send("a").await;
        b.submit_elsewhere("b", Timing::Later).await;
        let w = "w".into();
        assert_eq!(b.saved().hold, None);
        match hold {
            Hold::EndingForArchive | Hold::Unknown => unreachable!(),
            Hold::WorkspaceUnavailable => {
                assert!(b.store.advance_workspace(&w, Input::Archive, None).unwrap().is_some());
            }
            Hold::ChatClosed => {
                b.chat.close_anyway().await.unwrap();
            }
            Hold::SetupRunning => {
                assert!(b.store.advance_workspace(&w, Input::StartSetup, None).unwrap().is_some());
            }
        }
        let agents = Agents::new([claude(), codex()].into());
        let before = b.saved();
        assert_eq!(b.store.release_prompt(&mut Schedule::new("s".into()), &"b".into(), &agents).unwrap(), None);
        assert_eq!(b.store.hand_over(&mut Schedule::new("s".into()), &"a".into(), None).unwrap(), None);
        assert_eq!(before.hold, Some(hold));
        assert_eq!(b.saved(), before);
        if hold == Hold::ChatClosed {
            assert_eq!(b.saved_queue(), [queued("b")]);
            assert_eq!(b.log(), ["a sent", "a dropped"]);
        } else {
            assert_eq!(b.saved_queue(), [pending("a"), queued("b")]);
            assert_eq!(b.log(), ["a sent"]);
        }
    }
}

#[tokio::test]
async fn a_claim_allows_stop_and_late_answers_across_a_hub_restart() {
    let mut b = Bench::running_a().await;
    b.send_to_worker("b").await;
    b.queue("c").await;
    let w = "w".into();
    assert!(b.store.advance_workspace(&w, Input::Archive, None).unwrap().is_some());
    assert_eq!(b.saved().handoff, Some("b".into()));
    b.accepts("b");
    let mut b = b.restart_the_hub().await;
    b.connect().await;
    b.caught_up().await;
    assert_eq!(b.controls().delivery.waiting, Some(Waiting::Held(Hold::WorkspaceUnavailable)));
    assert_eq!(b.saved().handoff, None);
    assert_eq!(b.log().last().unwrap(), "b taken");
    b.request_stop().await;
    b.report(WorkerEvent::ExecutionChanged(Box::new(Execution::without_an_agent())));
    b.report(WorkerEvent::Stopped);
    b.settled().await;
    release_workspace(&b);
    b.settled().await;
    assert_eq!(b.saved().control, ScheduleControl::Stopped);
    assert_eq!(b.saved_queue(), [queued("c")]);
}

#[tokio::test]
async fn fresh_input_can_go_as_soon_as_the_workspace_is_ready_again() {
    let mut b = Bench::running_a().await;
    b.queue("later").await;
    let w = "w".into();
    assert!(b.store.advance_workspace(&w, Input::Archive, None).unwrap().is_some());
    b.chat.reconsider().await.unwrap();
    assert_eq!(b.controls().delivery.waiting, Some(Waiting::Held(Hold::WorkspaceUnavailable)));
    release_workspace(&b);
    // The notification can still be on its way.
    b.send_to_worker("fresh").await;
}
