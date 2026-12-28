use super::*;
use crate::capability::settings::{Effort, Speed};
use crate::event::{AgentTask, TaskKind};
use crate::model::{AgentKind, AskingToCompact, Seq, SessionStatus};
use crate::prompt::ModelSelection;
use crate::worker::sessions::Steering;

fn selection() -> ModelSelection {
    ModelSelection::execution(&crate::fixtures::session("s"))
}

fn view(status: ChatStatus) -> ChatView {
    ChatView {
        status,
        stale: false,
        prompts: Vec::new(),
        unconfirmed: Vec::new(),
        waiting: None,
        suspended: None,
        tasks: Vec::new(),
        agent: selection().agent,
        steering: None,
        switch_refused: None,
        compacting: AskingToCompact::Now,
    }
}

fn working() -> ChatView {
    let steering = Steering { selection: selection(), live_effort: false };
    ChatView { steering: Some(steering), ..view(ChatStatus::Working) }
}

fn sent(state: PromptState) -> PromptView {
    PromptView::Sent { id: "a".into(), logged: Seq::FIRST, state }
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
    working.steering.as_mut().unwrap().live_effort = true;
    assert_eq!([&harder, &faster].map(|selection| working.sending(selection)), [Sending::Joins, Sending::Waits]);

    working.prompts.push(sent(PromptState::Pending));
    assert_eq!(working.sending(&same), Sending::Waits, "nothing passes a prompt already sent");
}

#[test]
fn another_agent_waits_for_the_hubs_word_and_stopping_refuses_every_prompt() {
    let other = ModelSelection { agent: AgentKind::Codex, ..selection() };
    let mut idle = view(ChatStatus::Idle);
    assert_eq!(idle.sending(&other), Sending::Starts);
    idle.switch_refused = Some(PromptRefusal::UnfinishedGoal);
    assert_eq!(idle.sending(&other), Sending::Refused(PromptRefusal::UnfinishedGoal));
    assert_eq!(idle.sending(&selection()), Sending::Starts);
    let stopping = view(ChatStatus::Stopping(None));
    assert_eq!(stopping.sending(&selection()), Sending::Refused(PromptRefusal::Stopping));
}

#[test]
fn the_record_and_restarts_read_the_chats_work_differently() {
    use SessionStatus as Recorded;
    let with = |kind, view: ChatView| ChatView { tasks: vec![AgentTask::new("t", kind)], ..view };
    let failed = |why| ChatView { suspended: Some(why), ..view(ChatStatus::Failed) };
    let after_a_turn = || failed(Failure::Turn { errors: Vec::new() });
    for (view, recorded, running) in [
        (view(ChatStatus::Preparing), Recorded::Running, false),
        (view(ChatStatus::Working), Recorded::Running, true),
        (ChatView { stale: true, ..view(ChatStatus::Working) }, Recorded::Running, false),
        (view(ChatStatus::WaitingApproval), Recorded::WaitingApproval, true),
        (view(ChatStatus::Idle), Recorded::Idle, false),
        (with(TaskKind::Command, view(ChatStatus::Idle)), Recorded::Background, true),
        (with(TaskKind::Wait, view(ChatStatus::Idle)), Recorded::Background, false),
        (after_a_turn(), Recorded::Idle, false),
        (with(TaskKind::Command, after_a_turn()), Recorded::Background, true),
        (failed(Failure::Interrupted), Recorded::Interrupted, false),
        (view(ChatStatus::Stopping(None)), Recorded::Running, true),
        (view(ChatStatus::Stopping(Some("a server still runs".into()))), Recorded::Interrupted, false),
        (view(ChatStatus::Stopped), Recorded::Idle, false),
    ] {
        let status = view.status.recorded(view.suspended.as_ref(), &view.tasks);
        let read = (status, view.counts_as_running());
        assert_eq!(read, (recorded, running), "{:?}", view.status);
    }
}
