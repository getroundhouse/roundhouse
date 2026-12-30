//! A Send and a queued prompt, one event at a time.

use protocol::capability::settings::{Effort, Speed};
use protocol::event::{EventBody, TurnOutcome};
use protocol::model::{FollowNews, ModelName, PullRequestNumber};
use protocol::prompt::{ModelSelection, PromptFrom};
use protocol::worker::executions::{Intent, PromptFailure};

use super::super::{
    ChatStatus, Disposition, Ending, PromptState, Refusal, ScheduleControl, Submission, SubmitError, Timing, Waiting,
};
use super::bench::{Bench, busy, delivery_in, idle, on, pending, queued, running, running_turn, submission};

#[tokio::test]
async fn a_prompt_stays_in_the_queue_until_the_agent_takes_it_whenever_the_worker_replies() {
    for replies_first in [true, false] {
        let mut bench = Bench::new().await;
        bench.send("a").await;
        bench.queue("c").await;
        let mut command = Some(bench.commanded().await);
        let delivery = delivery_in(command.as_ref().unwrap());
        assert_eq!((delivery.id.as_str(), delivery.intent), ("a", Intent::Immediate));
        assert!(delivery.prompt.selection.is_some());
        if replies_first {
            command = None;
        }
        bench.settled().await;
        assert_eq!(bench.saved_queue(), [pending("a"), queued("c")]);
        assert_eq!(bench.saved().handoff, Some("a".into()));
        assert_eq!(bench.controls().activity.status, ChatStatus::Preparing);
        assert_eq!(bench.sent(), [("a".into(), PromptState::Sending)]);
        assert_eq!(bench.still_queued(), ["c".into()]);

        bench.runs(running());
        bench.accepts("a");
        bench.turn_ends(TurnOutcome::Success);
        bench.settled().await;
        assert_eq!(bench.disposition("a"), Disposition::Delivered);
        assert_eq!(bench.saved_queue(), [queued("c")], "the agent hasn't finished with the turn");

        bench.runs(idle());
        bench.settled().await;
        assert_eq!(bench.saved().handoff, Some("c".into()));
        assert_eq!(bench.sent(), [("c".into(), PromptState::Sending)]);
        assert!(bench.still_queued().is_empty());
        drop(command);
        bench.next_is("c", Intent::SeparateTurn).await;
        assert_eq!(bench.log(), ["a sent", "a taken", "turn ended: Success", "c sent"]);
    }
}

#[tokio::test]
async fn reconnect_delivers_offline_prompts_in_order_and_leaves_queued_work_for_later() {
    let mut bench = Bench::running_a().await;
    bench.disconnect().await;
    bench.send("b").await;
    bench.queue("c").await;
    bench.send("d").await;
    bench.settled_offline().await;
    assert_eq!(bench.saved_queue(), [pending("b"), queued("c"), pending("d")]);
    assert_eq!(bench.log(), ["a sent", "a taken", "b sent", "d sent"]);

    let mut bench = bench.restart_the_hub().await;
    bench.connect().await;
    bench.start_of("b").await;
    bench.send("a").await;
    bench.send("b").await;
    bench.settled().await;
    assert_eq!(bench.saved().handoff, Some("b".into()));
    assert_eq!(bench.controls().delivery.waiting, Some(Waiting::Handoff));
    assert_eq!(bench.sent(), [("b".into(), PromptState::Sending), ("d".into(), PromptState::Pending)]);
    assert_eq!(bench.still_queued(), ["c".into()]);
    assert_eq!(bench.saved_queue(), [pending("b"), queued("c"), pending("d")]);
    bench.accepts("b");
    bench.start_of("d").await;
    bench.accepts("d");
    bench.settled().await;
    assert_eq!(bench.log(), ["a sent", "a taken", "b sent", "d sent", "b taken", "d taken"]);
    assert_eq!(bench.saved().turn(), running().turn());
    assert_eq!(bench.saved_queue(), [queued("c")]);
}

#[tokio::test]
async fn a_rejected_prompt_ends_alone() {
    let mut bench = Bench::running_a().await;
    bench.send("b").await;
    bench.send("d").await;
    bench.delivery().await;
    let refusal = PromptFailure::Rejected("can't read that file".into());
    bench.fails("b", refusal.clone());
    assert_eq!(bench.delivery().await.id.as_str(), "d");
    bench.settled().await;
    assert_eq!(bench.disposition("b"), Disposition::Ended { how: Ending::Failed(refusal) });
    assert_eq!(bench.saved().control, ScheduleControl::Active);
    assert_eq!(bench.saved().turn(), running().turn());
}

#[tokio::test]
async fn only_a_prompt_the_agent_takes_changes_the_chats_execution_settings() {
    let mut bench = Bench::running_a().await;
    bench.ends_its_turn(1);
    bench.settled().await;
    let before = bench.controls();
    let choice = ModelSelection {
        agent: before.agent.selection.agent,
        model: ModelName::named("haiku"),
        effort: Effort::Low,
        speed: Speed::Fast,
    };
    bench.submit_with(choice.clone(), "b", Timing::Now).await;
    bench.next_is("b", Intent::Immediate).await;
    assert_eq!(bench.controls().agent.selection, before.agent.selection);
    bench.fails("b", PromptFailure::Rejected("model unavailable".into()));
    bench.settled().await;
    assert_eq!(bench.controls().agent.selection, before.agent.selection);

    bench.submit_with(choice.clone(), "d", Timing::Now).await;
    bench.next_is("d", Intent::Immediate).await;
    bench.runs(on(1, &choice, running_turn(2)));
    bench.accepts("d");
    bench.settled().await;
    let after = bench.controls();
    assert_eq!(after.agent.selection, choice);
    assert_eq!(after.composer, before.composer);
}

#[tokio::test]
async fn a_blocked_prompt_goes_again_once_the_agent_can_take_it() {
    // The agent can be ready again before the worker says what came of the attempt.
    for ready_first in [false, true] {
        let mut bench = Bench::running_a().await;
        bench.send_to_worker("b").await;
        bench.runs(busy());
        if ready_first {
            bench.runs(running());
        }
        bench.blocks("b");
        if !ready_first {
            bench.settled().await;
            assert_eq!(bench.saved_queue(), [pending("b")]);
            assert_eq!(bench.saved().handoff, None);
            assert_eq!(bench.saved().execution, Some(busy()));
            assert_eq!(bench.sent(), [("b".into(), PromptState::Pending)]);
            assert_eq!(bench.controls().delivery.waiting, Some(Waiting::Input));
            bench.runs(running());
        }
        assert_eq!(bench.delivery().await.id.as_str(), "b");
        bench.accepts("b");
        bench.settled().await;
        assert_eq!(bench.log(), ["a sent", "a taken", "b sent", "b taken"]);
    }
}

#[tokio::test]
async fn send_now_moves_a_queued_prompt_to_the_end_and_steers_with_it() {
    let mut bench = Bench::running_a().await;
    bench.runs(busy());
    bench.settled().await;
    for later in ["c", "e"] {
        bench.queue(later).await;
    }
    bench.send("b").await;
    for _ in 0..2 {
        bench.chat.send_now("c".into()).await.unwrap();
        assert_eq!(bench.saved_queue(), [queued("e"), pending("b"), pending("c")]);
    }

    bench.runs(running());
    assert_eq!(bench.delivery().await.id.as_str(), "b");
    bench.accepts("b");
    bench.next_is("c", Intent::Immediate).await;
    bench.accepts("c");
    bench.settled().await;
    assert_eq!(bench.saved_queue(), [queued("e")]);
    bench.ends_its_turn(1);
    bench.next_is("e", Intent::SeparateTurn).await;
    assert_eq!(
        bench.log(),
        ["a sent", "a taken", "b sent", "c sent", "b taken", "c taken", "turn ended: Success", "e sent"]
    );
}

#[tokio::test]
async fn steering_keeps_each_prompts_sending_device_across_retries_and_later_turns() {
    let mut bench = Bench::running_a().await;
    let id = "s".into();
    let queued = |device| Submission { device: Some(device), ..submission("b", Timing::Later) };
    bench.chat.submit(queued("studio".into())).await.unwrap();
    assert!(bench.chat.submit(queued("laptop".into())).await.unwrap().again);
    bench.chat.send_now("b".into()).await.unwrap();
    let b = bench.store.submitted(&id, &"b".into()).unwrap().unwrap().at.unwrap();
    bench.delivery().await;
    bench.blocks("b");
    bench.delivery().await;
    bench.accepts("b");
    bench.settled().await;

    let steer = Submission { device: Some("laptop".into()), ..submission("c", Timing::Now) };
    let c = bench.chat.submit(steer).await.unwrap().at.unwrap();
    let delivery = bench.delivery().await;
    assert_eq!(delivery.context, Some(format!("[prompt {}]", c.get())));
    bench.accepts("c");
    bench.settled().await;
    bench.ends_its_turn(1);
    bench.runs(running_turn(2));
    bench.settled().await;

    let device = |at| bench.store.prompt_device(&id, at).unwrap();
    assert_eq!(device(b), Some("studio".into()));
    assert_eq!(device(c), Some("laptop".into()));
    assert_eq!(device(bench.store.end_of_log(&id).unwrap()), None);
    assert_eq!(bench.store.prompt_device(&"another".into(), b).unwrap(), None);
}

#[tokio::test]
async fn a_message_id_too_long_for_a_final_report_never_enters_the_queue() {
    let bench = Bench::offline().await;
    let id = "x".repeat(protocol::worker::executions::MAX_PROMPT_ID_BYTES + 1);
    let result = bench.chat.submit(submission(&id, Timing::Later)).await;
    assert!(matches!(result, Err(SubmitError::Refused(Refusal::IdTooLong))));
}

/// Otherwise the agent takes what the hub or another chat's agent wrote for the person's words.
#[tokio::test]
async fn the_agent_is_told_who_else_wrote_a_prompt_while_the_log_keeps_what_a_person_reads() {
    let mut bench = Bench::new().await;
    let other = PromptFrom::Chat { chat: "s-split".into() };
    let news = FollowNews::Closed { pull_request: PullRequestNumber::try_from(7).unwrap() };
    let news = PromptFrom::Follow { follow: "f".into(), news };
    let as_read = protocol::worker::reads::follow_prompt(&news).unwrap().to_string();
    for (id, from, text) in [("a", PromptFrom::Person, "do a"), ("b", other, "do b"), ("c", news, as_read.as_str())] {
        let submitted =
            bench.chat.submit(Submission { from: from.clone(), ..submission(id, Timing::Now) }).await.unwrap();
        let context = Some(from.agent_context(submitted.at.unwrap()));
        let sent = bench.delivery().await;
        assert_eq!((sent.id.as_str(), sent.prompt.text.as_str(), sent.context), (id, text, context));
        bench.runs(running());
        bench.accepts(id);
    }
    bench.settled().await;
    let logged = bench.bodies().into_iter().filter_map(|body| {
        let EventBody::UserPrompt { prompt, .. } = body else { return None };
        Some(prompt.text)
    });
    assert_eq!(logged.collect::<Vec<_>>(), ["do a", "do b", "do c"]);
}
