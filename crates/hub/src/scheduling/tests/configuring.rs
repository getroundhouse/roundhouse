//! A change of settings, which a running agent has to take before the hub saves it.

use protocol::capability::approvals::ApprovalMode;
use protocol::capability::settings::{Effort, LiveChanges, Settings, Takes};
use protocol::client::chat_controls::ChatControlState;
use protocol::event::EventBody;
use protocol::model::{ModelName, Title};
use protocol::worker::executions::{ControlOutcome, Execution};

use super::super::ControlError;
use super::bench::{Bench, idle};
use super::controlling::answer;
use crate::store::operations::{Operation, Pending, Previous, Saved};
use crate::store::tests::chat_meta;

fn takes_changes(mut execution: Execution) -> Execution {
    let claims = execution.run.as_mut().unwrap().capabilities.as_mut().unwrap();
    let now = Some(Takes::Now);
    claims.settings.live_changes = Some(LiveChanges { model: now, mode: now, effort: now, ..LiveChanges::default() });
    execution
}

async fn between_turns() -> Bench {
    let bench = Bench::running_a().await;
    bench.turn_ends(protocol::event::TurnOutcome::Success);
    bench.runs(takes_changes(idle()));
    bench.settled().await;
    bench
}

fn everything() -> Settings {
    Settings {
        model: Some(ModelName::named("haiku")),
        effort: Some(Effort::Low),
        mode: Some(protocol::fixtures::plan_mode()),
        ..Settings::default()
    }
}

fn planning() -> Settings {
    Settings { mode: everything().mode, ..Settings::default() }
}

impl Bench {
    fn configures(&self, op: Option<Operation>, change: Settings) -> tokio::task::JoinHandle<Result<(), ControlError>> {
        let chat = self.chat.clone();
        let title = Some(Title::typed("Renamed").unwrap());
        let configuring = async move { chat.configure(title, move |_| Ok(change)).await };
        match op {
            Some(op) => tokio::spawn(op.run(configuring)),
            None => tokio::spawn(configuring),
        }
    }
}

fn choices(chat: &ChatControlState) -> (&str, &Effort, ApprovalMode) {
    (chat.agent.selection.model.as_str(), &chat.agent.selection.effort, chat.agent.mode)
}

#[tokio::test]
async fn a_change_the_running_agent_refuses_leaves_the_whole_chat_as_it_was() {
    let mut bench = between_turns().await;
    let (before, log) = (bench.controls(), bench.bodies());
    let meta = chat_meta(&bench.store, &before.id);
    let op = Operation::new([1; 32], [2; 32]);
    for outcome in [
        ControlOutcome::Refused("model not found".into()),
        ControlOutcome::AfterTheTurn,
        ControlOutcome::Unconfirmed("no answer".into()),
    ] {
        let first = matches!(outcome, ControlOutcome::Refused(_));
        let changing = bench.configures(first.then_some(op), everything());
        let asked = bench.asked().await;
        assert_eq!(choices(&bench.controls()), choices(&before), "nothing is saved before the agent agrees");
        assert_eq!(chat_meta(&bench.store, &before.id), meta);
        bench.completes(asked, outcome);
        let refused = answer(changing).await.unwrap_err();
        assert!(!first || refused.to_string() == "model not found", "{refused}");
        bench.settled().await;
        assert_eq!(bench.controls(), before);
        assert_eq!(chat_meta(&bench.store, &before.id), meta);
        assert_eq!(bench.saved().mode, before.agent.mode);
        assert_eq!(bench.bodies(), log);
    }
    let receipt = bench.store.previous(op).unwrap();
    assert!(matches!(receipt, Previous::Same(Saved::Unconfirmed(Pending::Control))));
}

#[tokio::test]
async fn a_change_the_agent_takes_is_saved_with_the_title_and_the_receipt() {
    let mut bench = between_turns().await;
    let (log, op) = (bench.bodies(), Operation::new([1; 32], [2; 32]));
    let changing = bench.configures(Some(op), everything());
    let asked = bench.asked().await;
    bench.completes(asked, ControlOutcome::Done);
    answer(changing).await.unwrap();
    let (chat, change) = (bench.controls(), everything());
    let mode = change.mode.unwrap();
    assert_eq!(chat_meta(&bench.store, &chat.id).title.as_deref(), Some("Renamed"));
    assert_eq!(choices(&chat), ("haiku", &Effort::Low, mode));
    assert_eq!(bench.saved().mode, mode);
    assert_eq!(bench.bodies(), log, "the agent says it changed mode");
    assert!(matches!(bench.store.previous(op).unwrap(), Previous::Same(Saved::Chat(_))));
}

#[tokio::test]
async fn with_no_agent_running_each_change_is_saved_at_once_and_only_a_new_mode_is_logged() {
    let bench = Bench::new().await;
    let before = bench.controls();
    let low = Settings { effort: Some(Effort::Low), ..Settings::default() };
    for change in [planning(), planning(), low] {
        answer(bench.configures(None, change)).await.unwrap();
    }
    let (chat, mode) = (bench.controls(), planning().mode.unwrap());
    assert_eq!(chat_meta(&bench.store, &chat.id).title.as_deref(), Some("Renamed"));
    assert_eq!(choices(&chat), (before.agent.selection.model.as_str(), &Effort::Low, mode));
    assert_eq!(bench.bodies(), [EventBody::AgentMode { mode, from: None }]);
}

#[tokio::test]
async fn a_mode_chosen_with_the_agent_out_of_reach_is_saved_and_told_to_it_later_and_put_back_if_it_refuses() {
    for takes in [true, false] {
        let mut bench = between_turns().await;
        let was = bench.controls().agent.mode;
        bench.disconnect().await;
        answer(bench.configures(None, planning())).await.unwrap();
        let mode = planning().mode.unwrap();
        assert_eq!(bench.controls().agent.mode, mode);
        assert!(matches!(bench.bodies().last(), Some(EventBody::AgentMode { mode: logged, .. }) if *logged == mode));

        let mut bench = bench.restart_the_hub().await;
        bench.connect().await;
        let asked = bench.asked().await;
        let outcome = if takes {
            let mut told = takes_changes(idle());
            told.run.as_mut().unwrap().mode = mode;
            bench.runs(told);
            ControlOutcome::Done
        } else {
            ControlOutcome::Refused("no".into())
        };
        bench.completes(asked, outcome);
        bench.settled().await;
        assert_eq!(bench.controls().agent.mode, if takes { mode } else { was });
        let warned = matches!(bench.bodies().last(), Some(EventBody::Notice { .. }));
        assert_eq!(warned, !takes);
        bench.send_to_worker("b").await;
    }
}

#[tokio::test]
async fn settings_wait_for_a_prompt_already_sent_to_be_taken() {
    let mut bench = Bench::new().await;
    bench.send_to_worker("b").await;
    assert!(answer(bench.configures(None, everything())).await.is_err());
    answer(bench.configures(None, planning())).await.unwrap();
}
