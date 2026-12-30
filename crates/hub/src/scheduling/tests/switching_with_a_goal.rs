//! A prompt for another agent while the chat's goal isn't finished. The change would leave the goal with a conversation
//! that nobody can go back to.

use protocol::capability::turns::GoalStatus;
use protocol::model::DraftToKeep;
use protocol::prompt::Prompt;
use protocol::worker::executions::Intent;

use super::super::{Disposition, Refusal, SavedSchedule, SubmitError, Timing, Waiting};
use super::bench::{Bench, another_agent, on, queued, run, running, submission};
use crate::store::AddedBy;

impl Bench {
    pub(super) async fn sends_elsewhere(&self, id: &str) -> Result<(), SubmitError> {
        let mut sent = submission(id, Timing::Now);
        sent.prompt = sent.prompt.with_selection(another_agent());
        self.chat.submit(sent).await.map(|_| ())
    }

    fn all_of_it(&self) -> (SavedSchedule, Vec<String>) {
        (self.saved(), self.log())
    }

    /// Sends `new`, and asks for `waiting` to go now. Neither changes anything.
    pub(super) async fn refuses_to_switch(&self, new: &str, waiting: &str) {
        self.settled().await;
        let (before, view) = (self.all_of_it(), self.controls());
        for refused in [self.sends_elsewhere(new).await, self.chat.send_now(waiting.into()).await] {
            assert!(matches!(refused, Err(SubmitError::Refused(Refusal::UnfinishedGoal))), "{refused:?}");
        }
        self.settled().await;
        assert_eq!((self.all_of_it(), self.controls()), (before, view));
        assert_eq!(self.store.scheduled_prompt(&"s".into(), &new.into()), None);
    }
}

#[tokio::test]
async fn a_refused_switch_leaves_the_draft_and_its_file_to_send_again() {
    let mut bench = Bench::between_turns(GoalStatus::Paused).await;
    let file = protocol::fixtures::image("shot");
    bench.store.add_attachment(&"s".into(), &file, AddedBy::Client).unwrap();
    let typed = DraftToKeep { files: vec![file.id.clone()], ..DraftToKeep::new("review this") };
    bench.store.set_draft(&"s".into(), &typed, None).unwrap();
    let draft = |bench: &Bench| bench.store.draft(&"s".into());
    let before = draft(&bench);
    let mut sent = submission("b", Timing::Now);
    sent.prompt = Prompt::carrying("review this", vec![file.id.clone()]).with_selection(another_agent());

    let refused = bench.chat.submit(sent.clone()).await;
    assert!(matches!(refused, Err(SubmitError::Refused(Refusal::UnfinishedGoal))), "{refused:?}");
    assert_eq!(draft(&bench), before);
    assert_eq!(draft(&bench).files, [file]);

    bench.goal_is(1, None);
    bench.next_is("c", Intent::SeparateTurn).await;
    assert!(matches!(bench.chat.submit(sent.clone()).await, Err(SubmitError::Refused(Refusal::AgentBusy))));
    assert_eq!(draft(&bench), before);

    bench.runs(super::bench::running_turn(2));
    bench.accepts("c");
    bench.ends_its_turn(2);
    bench.settled().await;
    bench.chat.submit(sent).await.unwrap();
    assert_eq!(bench.disposition("b"), Disposition::Pending);
    bench.prepared("b").await;
    bench.end_idle(1).await;
    bench.next_is("b", Intent::Immediate).await;
}

#[tokio::test]
async fn a_queued_switch_keeps_its_place_while_the_agent_gets_help_with_its_goal() {
    let mut bench = Bench::running_a().await;
    bench.submit_elsewhere("e", Timing::Later).await;
    bench.queue("f").await;
    let before = bench.all_of_it();
    assert!(matches!(bench.sends_elsewhere("b").await, Err(SubmitError::Refused(Refusal::AgentBusy))));
    assert!(matches!(bench.chat.send_now("e".into()).await, Err(SubmitError::Refused(Refusal::AgentBusy))));
    assert_eq!(bench.all_of_it(), before);

    bench.goal_is(1, Some(GoalStatus::Blocked));
    bench.refuses_to_switch("b", "e").await;
    bench.send_to_worker("help").await;
    bench.accepts("help");
    bench.ends_its_turn(1);
    bench.settled().await;
    assert_eq!(bench.controls().delivery.waiting, Some(Waiting::Goal));
    assert_eq!(bench.saved_queue(), ["e", "f"].map(queued));

    bench.goal_is(1, Some(GoalStatus::Met));
    bench.prepared("e").await;
    bench.end_idle(1).await;
    bench.next_is("e", Intent::SeparateTurn).await;
    assert_eq!(bench.saved().goal, None);
}

#[tokio::test]
async fn send_now_can_switch_after_the_goal_is_cleared_and_only_the_new_agents_goal_counts() {
    let mut bench = Bench::running_a().await;
    bench.submit_elsewhere("e", Timing::Later).await;
    bench.goal_is(1, Some(GoalStatus::Blocked));
    bench.ends_its_turn(1);
    bench.refuses_to_switch("b", "e").await;
    bench.goal_is(1, None);
    bench.settled().await;
    bench.chat.send_now("e".into()).await.unwrap();
    bench.prepared("e").await;
    bench.end_idle(1).await;
    let next = bench.next_is("e", Intent::Immediate).await.opening.run.get();
    bench.runs(on(next, &another_agent(), running()));
    bench.accepts_on(next, "e");
    bench.goal_is(1, Some(GoalStatus::Active));
    bench.settled().await;
    assert_eq!(bench.saved().goal, None);

    bench.goal_is(next, Some(GoalStatus::Paused));
    bench.settled().await;
    let mut back = submission("d", Timing::Now);
    back.prompt = back.prompt.with_selection(run().selection);
    assert!(matches!(bench.chat.submit(back).await, Err(SubmitError::Refused(Refusal::UnfinishedGoal))));
    bench.sends_elsewhere("f").await.unwrap();
    bench.next_is("f", Intent::Immediate).await;
}

#[tokio::test]
async fn asking_again_for_what_was_already_taken_isnt_refused() {
    let bench = Bench::running_a().await;
    bench.ends_its_turn(1);
    bench.settled().await;
    bench.sends_elsewhere("b").await.unwrap();
    bench.goal_is(1, Some(GoalStatus::Active));
    bench.settled().await;
    let before = bench.all_of_it();
    bench.sends_elsewhere("b").await.unwrap();
    bench.chat.send_now("b".into()).await.unwrap();
    assert_eq!(bench.all_of_it(), before);
}
