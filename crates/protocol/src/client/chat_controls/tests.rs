use super::*;
use crate::capability::settings::{Effort, Speed};
use crate::model::AgentKind;
use crate::prompt::ModelSelection;
use crate::worker::executions::Steering;

fn selection() -> ModelSelection {
    ModelSelection {
        agent: crate::model::AgentKind::Claude,
        model: crate::model::ModelName::named("opus"),
        effort: Effort::Xhigh,
        speed: Speed::Standard,
    }
}

fn view(status: ChatStatus) -> ChatControlState {
    let mut chat = crate::fixtures::open_chat("s");
    chat.activity.status = status;
    chat
}
fn working() -> ChatControlState {
    let mut chat = view(ChatStatus::Working);
    chat.delivery.steering = Some(Steering { selection: selection(), live_effort: false });
    chat
}

#[test]
fn a_prompt_sent_now_joins_the_turn_that_takes_its_settings_and_otherwise_waits_its_turn() {
    let same = selection();
    let harder = ModelSelection { effort: Effort::Max, ..selection() };
    let faster = ModelSelection { speed: Speed::Fast, ..selection() };
    assert_eq!(view(ChatStatus::Idle).sending(&faster), Sending::Starts);
    assert_eq!(view(ChatStatus::Starting).sending(&same), Sending::Waits);

    let mut working = working();
    let sending = [&same, &harder, &faster].map(|selection| working.sending(selection));
    assert_eq!(sending, [Sending::Joins, Sending::Waits, Sending::Waits]);
    working.delivery.steering.as_mut().unwrap().live_effort = true;
    assert_eq!([&harder, &faster].map(|selection| working.sending(selection)), [Sending::Joins, Sending::Waits]);

    working.delivery.has_pending = true;
    assert_eq!(working.sending(&same), Sending::Waits, "nothing passes a prompt already sent");
}

#[test]
fn another_agent_waits_for_the_hubs_word_and_stopping_refuses_every_prompt() {
    let other = ModelSelection { agent: AgentKind::Codex, ..selection() };
    let mut idle = view(ChatStatus::Idle);
    assert_eq!(idle.sending(&other), Sending::Starts);
    idle.delivery.switch_refused = Some(PromptRefusal::UnfinishedGoal);
    assert_eq!(idle.sending(&other), Sending::Refused(PromptRefusal::UnfinishedGoal));
    assert_eq!(idle.sending(&selection()), Sending::Starts);
    let stopping = view(ChatStatus::Stopping(false));
    assert_eq!(stopping.sending(&selection()), Sending::Refused(PromptRefusal::Stopping));
}

#[test]
fn new_controls_replace_the_last_turn() {
    use rrpc::Apply as _;

    let mut current = crate::fixtures::open_chat("s");
    let mut updated = working();
    updated.activity.turn = Some(crate::worker::executions::TurnId { run: crate::model::RunId::new(1), number: 2 });
    updated.activity.turn_started_at_ms = Some(5);
    updated.activity.has_tasks = true;
    let decoded = rrpc::decode(&rrpc::encode(updated.clone()).unwrap()).unwrap();

    current.apply(decoded, 1).unwrap();
    assert_eq!(current, updated);
    assert!(current.in_turn());

    updated.activity.status = ChatStatus::Idle;
    updated.activity.turn = None;
    current.apply(updated, 2).unwrap();
    assert!(!current.in_turn());
    assert_eq!(current.activity.turn_started_at_ms, Some(5));
}
