//! A prompt for another agent. The chat changes to it in the commit that lets the prompt go, once nothing is running.

use protocol::capability::approvals::ApprovalMode;
use protocol::capability::conversation::Start;
use protocol::capability::settings::Settings;
use protocol::event::TurnOutcome;
use protocol::fixtures::{full_access, plan_mode};
use protocol::model::{AgentKind, StoppedBy};
use protocol::prompt::ModelSelection;
use protocol::worker::executions::{Execution, Intent, PromptFailure, WorkerEvent};

use super::super::{Agents, Attempt, Conversation, Lost, PromptState, ScheduleControl, Timing, Waiting};
use super::bench::{
    Bench, another_agent, claude, codex, idle, on, opened, pending, queued, run, running, starting, withdrawn,
};
use crate::store::Schedule;
use crate::store::scheduling::tests::refuse_to_settle;

const CLAUDES: &str = "claude's";

/// To a conversation whose ID is Codex's to choose.
fn handoff(bench: &Bench, prompts: &[&str]) -> Start {
    Start::Handoff { conversation: None, history: bench.history(prompts) }
}

impl Bench {
    /// Claude has gone, after a turn that took `a`.
    async fn after_claude() -> Self {
        Self::new().await.with_claude_gone().await
    }

    async fn with_claude_gone(mut self) -> Self {
        self.send("a").await;
        self.start_of("a").await;
        self.takes(1, &run().selection, "a", CLAUDES).await;
        self.agent_goes(1);
        self.settled().await;
        self
    }

    /// In a turn that ends, which leaves the agent warm.
    pub(super) async fn takes(&self, run: u64, selection: &ModelSelection, prompt: &str, conversation: &str) {
        self.runs(on(run, selection, starting()));
        self.opens(run, conversation);
        self.runs(on(run, selection, running()));
        self.accepts_on(run, prompt);
        self.turn_ends_on(run, 1, TurnOutcome::Success);
        self.runs(on(run, selection, idle()));
        self.settled().await;
    }

    fn chosen(&self) -> (ModelSelection, ApprovalMode) {
        self.store.chat_settings(&"s".into()).unwrap()
    }

    async fn plans(&self, planning: bool) {
        let mode = if planning { plan_mode() } else { full_access() };
        let mode = Settings { mode: Some(mode), ..Settings::default() };
        self.store.configures(&"s".into(), &mode).unwrap();
        self.chat.reconsider().await.unwrap();
    }

    fn changes(&self) -> Vec<String> {
        self.log().into_iter().filter(|line| line.starts_with("changed")).collect()
    }
}

#[tokio::test]
async fn the_chat_takes_on_the_prompts_agent_and_settings_as_the_prompt_goes() {
    let logs = [(Timing::Now, ["b sent", "changed to Codex"]), (Timing::Later, ["changed to Codex", "b sent"])];
    for (timing, log) in logs {
        let mut bench = Bench::after_claude().await;
        let (before, said) = (bench.chosen(), bench.log().len());
        bench.submit_elsewhere("b", timing).await;
        bench.settled().await;
        assert_eq!(bench.saved().handoff, None);
        assert_eq!((bench.chosen(), bench.changes().len()), (before, 0));

        bench.prepared("b").await;
        let delivery = bench.delivery().await;
        let intent = if timing == Timing::Now { Intent::Immediate } else { Intent::SeparateTurn };
        assert_eq!((delivery.id.as_str(), delivery.intent), ("b", intent));
        assert_eq!(delivery.prompt.selection.as_deref(), Some(&another_agent()));
        assert_eq!(delivery.opening.start, handoff(&bench, &["a"]), "without b, which it's about to be sent");
        assert_eq!(bench.log()[said..], log);
        assert_eq!(bench.chosen(), (another_agent(), codex().default_mode().unwrap()));
        let unopened = Conversation { agent: AgentKind::Codex, id: None, opened: false };
        assert_eq!(bench.saved().conversation, unopened);
    }
}

#[tokio::test]
async fn each_prompt_goes_to_the_agent_it_was_sent_to_and_an_agent_that_comes_back_gets_a_new_conversation() {
    let mut bench = Bench::after_claude().await;
    let (claude, codex) = (run().selection, another_agent());
    bench.submit_elsewhere("b", Timing::Now).await;
    bench.queue("c").await;
    bench.submit_elsewhere("d", Timing::Later).await;
    bench.queue("e").await;
    bench.prepared("b").await;
    assert_eq!(bench.start_of("b").await, handoff(&bench, &["a"]));
    bench.takes(2, &codex, "b", "codex's").await;
    assert_eq!(bench.saved().handoff, None);
    assert_eq!(bench.saved_queue(), ["c", "d", "e"].map(queued));

    bench.prepared("c").await;
    bench.end_idle(2).await;
    let Start::Handoff { conversation: Some(second), history: given } = bench.start_of("c").await else {
        panic!("Claude's old conversation has none of b")
    };
    assert_eq!(given, bench.history(&["a", "b"]));
    assert!(!["s", CLAUDES].contains(&second.as_str()));
    bench.takes(3, &claude, "c", second.as_str()).await;
    bench.prepared("d").await;
    bench.end_idle(3).await;
    assert_eq!(bench.start_of("d").await, handoff(&bench, &["a", "b", "c"]));
    bench.takes(4, &codex, "d", "codex's second").await;
    bench.prepared("e").await;
    bench.end_idle(4).await;
    assert!(matches!(bench.start_of("e").await, Start::Handoff { conversation: Some(third), .. } if third != second));
    assert_eq!(bench.changes(), ["changed to Codex", "changed to Claude", "changed to Codex", "changed to Claude"]);
}

#[tokio::test]
async fn switching_back_after_failure_gives_the_next_agent_only_the_prompts_that_were_taken() {
    for taken in [false, true] {
        let mut bench = Bench::after_claude().await;
        bench.submit_elsewhere("b", Timing::Now).await;
        bench.prepared("b").await;
        let run_id = bench.next_is("b", Intent::Immediate).await.opening.run.get();
        bench.runs(on(run_id, &another_agent(), starting()));
        if taken {
            bench.runs(on(run_id, &another_agent(), running()));
            bench.accepts_on(run_id, "b");
            bench.exits_on(run_id, true);
        } else {
            bench.fails("b", PromptFailure::Launch("no CLI".into()));
        }
        bench.runs(Execution::without_an_agent());
        bench.settled().await;
        assert!(matches!(bench.saved().control, ScheduleControl::Failed { .. }));
        bench.submit_with(run().selection, "c", Timing::Now).await;
        bench.prepared("c").await;
        let Start::Handoff { history: given, .. } = bench.start_of("c").await else { panic!("missing history") };
        assert_eq!(given, if taken { bench.history(&["a", "b"]) } else { bench.history(&["a"]) });
    }
}

#[tokio::test]
async fn a_stop_before_the_change_withdraws_the_prompt_and_leaves_the_chat_on_its_agent() {
    let bench = Bench::after_claude().await;
    bench.submit_elsewhere("b", Timing::Now).await;
    bench.settled().await;
    let mut bench = bench.restart_the_hub().await;
    assert_eq!(bench.saved_queue(), [pending("b")]);
    assert_eq!(bench.sent(), [("b".into(), PromptState::Pending)]);
    bench.connect().await;
    assert_eq!(bench.caught_up().await.delivery.waiting, Some(Waiting::Login));
    assert_eq!(bench.saved().handoff, None);
    bench.submit_elsewhere("c", Timing::Later).await;
    bench.chat.stop(StoppedBy::Person).await.unwrap();
    bench.chat.prepared("b".into(), another_agent()).await.unwrap();
    bench.settled().await;
    assert_eq!(bench.saved().control, ScheduleControl::Stopped, "nothing was running, so nobody has to say so");
    assert_eq!(bench.disposition("b"), withdrawn(Attempt::NotDelivered));
    assert_eq!(bench.log().last().unwrap(), "b dropped");

    bench.send("d").await;
    let resumed = Start::Resume { conversation: CLAUDES.into(), history: bench.history(&["a"]) };
    assert_eq!(bench.start_of("d").await, resumed, "what was prepared for b is no use to it now");
    assert_eq!((bench.changes().len(), bench.saved_queue()), (0, vec![queued("c"), pending("d")]));
}

#[tokio::test]
async fn a_stop_once_the_prompt_is_on_its_way_leaves_the_chat_on_the_new_agent() {
    let mut bench = Bench::after_claude().await;
    bench.submit_elsewhere("b", Timing::Now).await;
    bench.prepared("b").await;
    bench.start_of("b").await;
    bench.request_stop().await;
    bench.report(WorkerEvent::Stopped);
    bench.settled().await;
    assert_eq!(bench.saved().control, ScheduleControl::Stopped);
    assert_eq!(bench.disposition("b"), withdrawn(Attempt::Unknown));

    bench.send("c").await;
    assert_eq!(bench.start_of("c").await, handoff(&bench, &["a"]), "a prompt that names no agent is for the chat's");
    assert_eq!(bench.changes(), ["changed to Codex"]);
}

#[tokio::test]
async fn the_new_agent_plans_only_if_the_chat_does_when_the_prompt_goes() {
    for planning in [true, false] {
        let mut bench = Bench::running_a().await;
        bench.plans(!planning).await;
        bench.submit_elsewhere("b", Timing::Later).await;
        bench.settled().await;
        bench.plans(planning).await;
        bench.turn_ends(TurnOutcome::Success);
        bench.agent_goes(1);
        bench.prepared("b").await;
        bench.start_of("b").await;
        assert_eq!(bench.chosen(), (another_agent(), codex().mode_for(planning).unwrap()));
    }
}

#[tokio::test]
async fn an_agent_that_cant_plan_gets_nothing_until_the_chat_stops_planning() {
    let mut never_plans = codex();
    never_plans.capabilities.approvals.modes.as_mut().unwrap().others.clear();
    let agents = [claude(), never_plans];
    let mut bench = Bench::offline_with(agents.clone()).await;
    bench.connect().await;
    bench.caught_up().await;
    let mut bench = bench.with_claude_gone().await;
    bench.plans(true).await;
    bench.submit_elsewhere("b", Timing::Later).await;
    bench.settled().await;
    let (before, log) = (bench.saved(), bench.log());
    assert_eq!(bench.saved_queue(), [queued("b")]);

    // As when the chat starts planning just after the hub has decided that the prompt can go.
    let released =
        bench.store.release_prompt(&mut Schedule::new("s".into()), &"b".into(), &Agents::new(agents.into())).unwrap();
    assert_eq!((released, bench.saved(), bench.log()), (None, before, log));

    bench.plans(false).await;
    bench.prepared("b").await;
    assert_eq!(bench.start_of("b").await, handoff(&bench, &["a"]));
}

#[tokio::test]
async fn a_change_that_cant_be_saved_with_the_prompts_release_isnt_saved_at_all() {
    let mut bench = Bench::after_claude().await;
    bench.submit_elsewhere("b", Timing::Later).await;
    bench.settled().await;
    let (before, chosen, log) = (bench.saved(), bench.chosen(), bench.log());
    refuse_to_settle(&bench.store, true);
    bench.prepared("b").await;
    assert!(matches!(bench.lost().await, Lost::Storage));
    assert_eq!((bench.saved(), bench.chosen(), bench.log()), (before, chosen, log.clone()));

    refuse_to_settle(&bench.store, false);
    bench.connect().await;
    bench.prepared("b").await;
    assert_eq!(bench.start_of("b").await, handoff(&bench, &["a"]));
    assert_eq!(bench.log()[log.len()..], ["changed to Codex", "b sent"]);
}

#[tokio::test]
async fn the_change_is_made_once_whatever_is_lost_before_the_prompts_outcome() {
    let mut bench = Bench::after_claude().await;
    bench.submit_elsewhere("b", Timing::Later).await;
    bench.prepared("b").await;
    let sent = bench.delivery().await;
    let (log, conversation) = (bench.log(), bench.saved().conversation);

    bench.disconnect().await;
    bench.blocks("b");
    bench.connect().await;
    let after_replay = bench.delivery().await;
    assert_eq!((&after_replay.id, &after_replay.opening.start), (&sent.id, &sent.opening.start));
    bench.report(opened(1, CLAUDES, true));
    bench.settled().await;
    assert_eq!(bench.saved().conversation, conversation, "Claude has no say in Codex's");

    let mut bench = bench.restart_the_hub().await;
    assert_eq!(bench.saved().handoff, Some("b".into()));
    assert_eq!(bench.sent(), [("b".into(), PromptState::Uncertain)]);
    bench.blocks("b");
    bench.connect().await;
    assert_eq!(bench.start_of("b").await, sent.opening.start, "the chat is on Codex already");
    assert_eq!(bench.log().iter().filter(|line| !line.ends_with("opened")).count(), log.len() - 1);

    bench.lose_the_worker().await;
    bench.send("c").await;
    assert_eq!(bench.start_of("c").await, sent.opening.start, "the chat stays on Codex, which may never have got b");
    assert_eq!(bench.changes(), ["changed to Codex"]);
}
