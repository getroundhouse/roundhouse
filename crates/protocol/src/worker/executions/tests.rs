#![cfg(test)]
use rrpc::{Kind, Processing};

use super::*;
use crate::capability::Control;
use crate::capability::approvals::{ApprovalMode, Decision, Remember};
use crate::capability::settings::{Effort, LiveChanges, Speed, Takes};
use crate::event::AgentTask;
use crate::model::{InteractionMode, RunId};
use crate::prompt::ModelSelection;
use crate::worker::v8::RPC_TIMEOUT;

fn run() -> AgentRun {
    AgentRun {
        id: RunId::new(1),
        selection: ModelSelection {
            agent: crate::model::AgentKind::Claude,
            model: crate::model::ModelName::named("opus"),
            effort: Effort::Xhigh,
            speed: Speed::Standard,
        },
        capabilities: None,
        mode: crate::fixtures::full_access(),
        interaction: InteractionMode::Typing,
        pid: None,
    }
}

#[test]
fn the_hub_must_record_every_event_before_the_worker_lets_go_of_it() {
    #[rrpc::protocol(subscription_open_timeout = RPC_TIMEOUT, subscription_read_timeout = RPC_TIMEOUT)]
    trait Direction: Executions {}

    let spec = Direction::spec();
    assert_eq!(spec.method("Executions.events").unwrap().kind, Kind::Events(Processing::AtLeastOnce));
    for command in ["Executions.deliver", "Executions.stop", "Executions.control"] {
        assert_eq!(spec.method(command).unwrap().kind, Kind::Command);
    }
}

#[test]
fn a_turn_takes_only_a_prompt_its_run_can_steer_with() {
    let selection = run().selection;
    let mut capabilities = crate::fixtures::claude_claims();
    capabilities.prompts.steer = Some(crate::capability::Claimed {});
    capabilities.settings.live_changes = None;
    let running = |capabilities| Execution {
        run: Some(AgentRun { capabilities, ..run() }),
        foreground: Foreground::Running { turn: 1 },
        ..Execution::without_an_agent()
    };
    let steers = running(Some(capabilities.clone()));
    let other_effort = ModelSelection { effort: Effort::Low, ..selection.clone() };
    assert!(steers.can_join(Intent::Immediate, &selection));
    assert!(!steers.can_join(Intent::SeparateTurn, &selection));
    let idle = Execution { foreground: Foreground::Idle, ..steers.clone() };
    assert!(!idle.can_join(Intent::Immediate, &selection));
    assert!(!steers.can_join(Intent::Immediate, &other_effort));
    assert!(!steers.can_join(Intent::Immediate, &ModelSelection { speed: Speed::Fast, ..selection.clone() }));

    let mut adjusts = capabilities.clone();
    adjusts.settings.live_changes = Some(LiveChanges { effort: Some(Takes::Now), ..LiveChanges::default() });
    assert!(running(Some(adjusts)).can_join(Intent::Immediate, &other_effort));

    capabilities.prompts.steer = None;
    assert!(!running(Some(capabilities)).can_join(Intent::Immediate, &selection));
    assert!(!running(None).can_join(Intent::Immediate, &selection), "an agent that has yet to say what it can do");
    assert!(!Execution::without_an_agent().can_join(Intent::Immediate, &selection));
}

#[test]
fn an_execution_reads_back_from_the_wire_and_from_the_hubs_database() {
    let execution = Execution {
        run: Some(AgentRun {
            capabilities: Some(crate::fixtures::claude_claims()),
            mode: ApprovalMode { plan: true, ..run().mode },
            interaction: InteractionMode::Conversation,
            pid: Some(7),
            ..run()
        }),
        foreground: Foreground::Running { turn: 1 },
        input: Input::Unavailable,
        tasks: vec![AgentTask::new("task-1", crate::event::TaskKind::Command)],
    };
    let wire = rrpc::encode(execution.clone()).unwrap();
    assert_eq!(rrpc::decode::<Execution>(&wire), Ok(execution.clone()));
    let stored = serde_json::to_string(&execution).unwrap();
    assert_eq!(serde_json::from_str::<Execution>(&stored).unwrap(), execution);
}

#[test]
fn an_unconfirmed_delivery_reads_back_from_the_wire_and_the_hubs_database() {
    let failure = PromptFailure::Unconfirmed("the agent exited".into());
    let event = WorkerEvent::PromptFailed { prompt: "a".into(), failure: failure.clone() };
    let wire = rrpc::encode(event.clone()).unwrap();
    assert_eq!(rrpc::decode::<WorkerEvent>(&wire), Ok(event));
    let stored = serde_json::to_string(&failure).unwrap();
    assert_eq!(serde_json::from_str::<PromptFailure>(&stored).unwrap(), failure);
}

#[test]
fn a_run_can_exit_while_the_agent_still_owes_both_answers() {
    let prompt = crate::model::ClientMessageId::from("a");
    let outstanding = WorkerEvent::Outstanding { prompt: Some(prompt.clone()), stop: true, control: None };
    let exit =
        WorkerEvent::RunExited { run: RunId::new(1), requested: true, during_a_turn: false, exit: RunExit::default() };
    let unanswered =
        WorkerEvent::PromptFailed { prompt: prompt.clone(), failure: PromptFailure::Unconfirmed("no answer".into()) };
    assert_eq!(outstanding.answers(), None);
    assert_eq!(exit.answers(), None);
    assert_eq!(unanswered.answers(), Some(SentCommand::Deliver(&prompt)));
    assert_eq!(WorkerEvent::Stopped.answers(), Some(SentCommand::Stop));
}

#[test]
fn an_outcome_reads_back_with_what_was_asked() {
    let decide = Control::Decide { approval: "a".into(), decision: Decision::Allow { remember: Remember::Once } };
    let request = ControlRequest {
        id: "c".into(),
        run: RunId::new(1),
        launch: None,
        control: Some(Box::new(decide.clone())),
        without_secrets: None,
    };
    let wire = rrpc::encode(request.clone()).unwrap();
    assert_eq!(rrpc::decode::<ControlRequest>(&wire), Ok(request));
    let completed = WorkerEvent::ControlCompleted {
        id: "c".into(),
        run: RunId::new(1),
        control: Some(Box::new(decide)),
        outcome: ControlOutcome::Refused("no longer waiting".into()),
    };
    let wire = rrpc::encode(completed.clone()).unwrap();
    assert_eq!(rrpc::decode::<WorkerEvent>(&wire), Ok(completed.clone()));
    assert_eq!(completed.answers(), Some(SentCommand::Control("c".into())));
}
