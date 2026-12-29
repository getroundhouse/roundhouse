//! What the hub does about each thing a worker can report, for a prompt that joins the turn and one that doesn't.

use protocol::capability::settings::{Effort, LiveChanges, Speed, Takes};
use protocol::capability::turns::GoalStatus;
use protocol::model::{AgentKind, ApprovalId, Interaction, QueueOrigin, Seq};
use protocol::prompt::{Prompt, PromptFrom};
use protocol::worker::sessions::{AgentRun, Execution, Foreground, Input, Intent};

use crate::testing::{another_agent, busy, claude, codex, idle, run, running, starting};
use crate::{
    Agents, Answered, Conversation, Disposition, Facts, InMemory, Next, PreparedFor, PromptRecord, PromptState,
    PromptView, Refusal, SavedSession, SentCommand, SessionControl, SessionStatus, Stream, ToPrepare, Waiting,
};

/// Why it has to wait in a chat with the agent of its runs. `None` if it goes.
fn waits(execution: Execution, intent: Intent, change: impl FnOnce(&mut PromptRecord)) -> Option<Waiting> {
    waits_in_a_chat_with(run().selection.agent, prepared, execution, intent, change)
}

/// The worker has what it needs for the prompt.
fn prepared(prompt: &PromptRecord) -> InMemory {
    let mut memory = InMemory::default();
    memory.prepared(PreparedFor::Prompt(prompt.id.clone()), *prompt.prompt.selection.clone().unwrap());
    memory
}

fn waits_in_a_chat_with(
    agent: AgentKind,
    memory: impl FnOnce(&PromptRecord) -> InMemory,
    execution: Execution,
    intent: Intent,
    change: impl FnOnce(&mut PromptRecord),
) -> Option<Waiting> {
    let mut prompt = pending(intent);
    change(&mut prompt);
    let memory = memory(&prompt);
    let mut saved = chat(agent, execution);
    saved.queue.push(prompt);
    let agents = Agents::new([claude(), codex()].into());
    match (Facts { saved: &saved, memory: &memory, agents: &agents, stream: Stream::CaughtUp }).next() {
        Next::Offer(_) => None,
        Next::Wait(waiting) => Some(waiting),
        Next::Nothing | Next::Stop(_) | Next::Ask(_) => panic!("neither goes nor waits"),
    }
}

pub(crate) fn pending(intent: Intent) -> PromptRecord {
    let prompt = Prompt { selection: Some(Box::new(run().selection)), ..Prompt::new("do a") };
    PromptRecord {
        id: "a".into(),
        prompt,
        from: PromptFrom::Person,
        origin: QueueOrigin::Person,
        compaction: None,
        intent,
        disposition: Disposition::Pending,
        logged: Some(Seq::FIRST),
    }
}

fn sent(state: PromptState) -> PromptView {
    PromptView::Sent { id: "a".into(), logged: Seq::FIRST, state }
}

pub(crate) fn chat(agent: AgentKind, execution: Execution) -> SavedSession {
    SavedSession {
        control: SessionControl::Active,
        queue: Vec::new(),
        unconfirmed: Vec::new(),
        handoff: None,
        launch: None,
        execution: Some(execution),
        ended: None,
        goal: None,
        cursor: None,
        hold: None,
        conversation: Conversation { agent, id: None, opened: false },
        mode: protocol::fixtures::full_access(),
        interaction: Interaction::Typing,
        answered: Vec::new(),
        undecided: Vec::new(),
    }
}

const UNFINISHED: [GoalStatus; 7] = [
    GoalStatus::Active,
    GoalStatus::Paused,
    GoalStatus::Blocked,
    GoalStatus::Limited,
    GoalStatus::OverBudget,
    GoalStatus::Proposed,
    GoalStatus::Unknown,
];

#[test]
fn an_unfinished_goal_holds_the_queue_and_refuses_a_switch_but_takes_help() {
    let agents = Agents::new([claude(), codex()].into());
    let mut saved = chat(run().selection.agent, idle());
    let immediate = pending(Intent::Immediate);
    let mut switch = immediate.clone();
    switch.prompt.selection = Some(Box::new(another_agent()));
    let mut queued = pending(Intent::SeparateTurn);
    (queued.disposition, queued.logged) = (Disposition::Queued, None);
    let memory = prepared(&queued);
    saved.queue.push(queued);
    let cases = UNFINISHED.map(|status| (Some(status), true));
    for (goal, held) in cases.into_iter().chain([(Some(GoalStatus::Met), false), (None, false)]) {
        saved.goal = goal;
        let facts = Facts { saved: &saved, memory: &memory, agents: &agents, stream: Stream::CaughtUp };
        let next = if held { Next::Wait(Waiting::Goal) } else { Next::Offer(&saved.queue[0]) };
        assert_eq!(facts.next(), next, "{goal:?}");
        if held {
            let view = facts.view();
            assert_eq!((view.status, view.suspended), (SessionStatus::Idle, None), "{goal:?}");
        }
        saved.control = SessionControl::Stopped;
        assert_eq!(saved.resume_for(&immediate), Ok(SessionControl::Active), "{goal:?}");
        let switched = if held { Err(Refusal::UnfinishedGoal) } else { Ok(SessionControl::Active) };
        assert_eq!(saved.resume_for(&switch), switched, "{goal:?}");
        saved.control = SessionControl::Active;
    }
}

#[test]
fn only_an_active_goal_holds_a_change_the_agent_cant_apply_live() {
    let agents = Agents::new([claude(), codex()].into());
    for mut execution in [idle(), running()] {
        let agent = execution.run.as_mut().unwrap();
        agent.capabilities.as_mut().unwrap().settings.live_changes =
            Some(LiveChanges { effort: Some(Takes::Now), ..LiveChanges::default() });
        let in_turn = execution.foreground != Foreground::Idle;
        let mut saved = chat(agent.selection.agent, execution);
        let same = pending(Intent::Immediate);
        let mut harder = same.clone();
        harder.prompt.selection.as_mut().unwrap().effort = Effort::Max;
        let mut faster = same.clone();
        faster.prompt.selection.as_mut().unwrap().speed = Speed::Fast;
        for goal in UNFINISHED {
            saved.goal = Some(goal);
            let wait = if in_turn {
                Some(Waiting::TurnEnd)
            } else {
                (goal == GoalStatus::Active).then_some(Waiting::GoalTurns)
            };
            for (prompt, waiting) in [(&same, None), (&harder, None), (&faster, wait)] {
                saved.queue = vec![prompt.clone()];
                let memory = prepared(prompt);
                let facts = Facts { saved: &saved, memory: &memory, agents: &agents, stream: Stream::CaughtUp };
                assert_eq!(facts.next(), waiting.map_or(Next::Offer(prompt), Next::Wait), "{goal:?}");
            }
        }
        saved.execution = Some(Execution::without_an_agent());
        saved.goal = Some(GoalStatus::Active);
        saved.queue = vec![faster.clone()];
        let memory = prepared(&faster);
        let facts = Facts { saved: &saved, memory: &memory, agents: &agents, stream: Stream::CaughtUp };
        assert_eq!(facts.next(), Next::Offer(&faster), "no agent left to work on the goal");
    }
}

#[test]
fn a_prompt_shown_as_sending_holds_the_next_offer_until_its_outcome() {
    let mut saved = chat(run().selection.agent, idle());
    let prompt = pending(Intent::Immediate);
    let command = SentCommand::Deliver(prompt.id.clone());
    saved.queue.push(prompt);
    let mut memory = InMemory::default();
    let agents = Agents::new([claude(), codex()].into());
    saved.handoff = Some("a".into());
    memory.sent(&command);
    let facts = Facts { saved: &saved, memory: &memory, agents: &agents, stream: Stream::CaughtUp };
    assert_eq!(facts.next(), Next::Wait(Waiting::Handoff));
    let view = facts.view();
    assert_eq!(view.waiting, Some(Waiting::Handoff));
    assert_eq!(view.prompts, [sent(PromptState::Sending)]);
    assert!(memory.awaits(&command));
    let source = rrpc::SourceId { source: [1; 16], generation: [1; 16] };
    memory.learned(source, &protocol::worker::sessions::WorkerEvent::PromptBlocked { prompt: "a".into() });
    saved.handoff = None;
    assert!(!memory.awaits(&command));
    let facts = Facts { saved: &saved, memory: &memory, agents: &agents, stream: Stream::CaughtUp };
    assert_eq!(facts.next(), Next::Wait(Waiting::Preparing), "what the last attempt had may have expired");
    assert_eq!(facts.to_prepare(), Some(ToPrepare::Prompt(&saved.queue[0])));
    let memory = prepared(&saved.queue[0]);
    let facts = Facts { saved: &saved, memory: &memory, agents: &agents, stream: Stream::CaughtUp };
    assert_eq!((facts.next(), facts.to_prepare()), (Next::Offer(&saved.queue[0]), None));
    assert_eq!(facts.view().prompts, [sent(PromptState::Pending)]);
}

#[test]
fn an_idle_agent_that_cant_take_input_still_needs_a_stop() {
    let execution = Execution { input: Input::Unavailable, ..idle() };
    let saved = chat(run().selection.agent, execution);
    let agents = Agents::new([claude(), codex()].into());
    let facts = Facts { saved: &saved, memory: &InMemory::default(), agents: &agents, stream: Stream::CaughtUp };
    assert!(facts.may_be_running());
}

#[test]
fn a_goal_leaves_an_approval_and_the_prompt_behind_it_alone() {
    let approval = Execution { foreground: Foreground::WaitingApproval { turn: None }, ..busy() };
    let mut saved = chat(run().selection.agent, approval);
    saved.goal = Some(GoalStatus::Blocked);
    saved.queue.push(pending(Intent::Immediate));
    let agents = Agents::new([claude(), codex()].into());
    let facts = Facts { saved: &saved, memory: &InMemory::default(), agents: &agents, stream: Stream::CaughtUp };
    let view = facts.view();
    assert_eq!((view.status, view.waiting), (SessionStatus::WaitingApproval, Some(Waiting::Approval)));
    assert_eq!(view.prompts, [sent(PromptState::Pending)]);
}

#[test]
fn a_change_to_settings_waits_for_the_person_only_while_its_turn_goes_on() {
    let agents = Agents::new([claude(), codex()].into());
    let memory = prepared(&pending(Intent::Immediate));
    for (execution, status, waiting) in [
        (running(), SessionStatus::WaitingApproval, None),
        (busy(), SessionStatus::WaitingApproval, Some(Waiting::Approval)),
        (idle(), SessionStatus::Preparing, None),
    ] {
        let mut saved = chat(run().selection.agent, execution);
        saved.undecided = vec![ApprovalId::for_settings_change("1")];
        saved.queue.push(pending(Intent::Immediate));
        let view = Facts { saved: &saved, memory: &memory, agents: &agents, stream: Stream::CaughtUp }.view();
        assert_eq!((view.status, view.waiting), (status, waiting));
    }
}

#[test]
fn an_agent_yet_to_hear_an_answer_waits_for_the_person_only_if_something_else_is_undecided() {
    let approval = Execution { foreground: Foreground::WaitingApproval { turn: None }, ..busy() };
    let mut saved = chat(run().selection.agent, approval);
    let decision = protocol::fixtures::allow_once();
    saved.answered = vec![Answered { run: run().id, approval: "ls".into(), decision }];
    assert_eq!(saved.summary().status, protocol::model::SessionStatus::Running);
    saved.undecided = vec!["rm".into()];
    assert_eq!(saved.summary().status, protocol::model::SessionStatus::WaitingApproval);
}

#[test]
fn a_prompt_waits_only_for_what_stands_in_its_way() {
    let approval = |input| Execution { foreground: Foreground::WaitingApproval { turn: None }, input, ..running() };
    let ending = Execution { foreground: Foreground::Terminating, ..running() };
    let unknown = Execution { run: Some(AgentRun { capabilities: None, ..run() }), ..running() };
    let not_ready = Execution { input: Input::Unavailable, ..idle() };
    let cases = [
        ("no agent", Execution::without_an_agent(), None, None),
        ("idle", idle(), None, None),
        ("idle, not ready", not_ready, Some(Waiting::Input), Some(Waiting::Input)),
        ("starting", starting(), Some(Waiting::AgentStarting), Some(Waiting::AgentStarting)),
        ("running", running(), None, Some(Waiting::TurnEnd)),
        ("busy", busy(), Some(Waiting::Input), Some(Waiting::TurnEnd)),
        ("asking, ready", approval(Input::Ready), None, Some(Waiting::TurnEnd)),
        ("asking", approval(Input::Unavailable), Some(Waiting::Approval), Some(Waiting::TurnEnd)),
        ("has yet to say what it can do", unknown, Some(Waiting::TurnEnd), Some(Waiting::TurnEnd)),
        ("ending", ending, Some(Waiting::AgentEnding), Some(Waiting::AgentEnding)),
    ];
    for (doing, execution, immediate, separate) in cases {
        assert_eq!(waits(execution.clone(), Intent::Immediate, |_| {}), immediate, "{doing}, immediate");
        assert_eq!(waits(execution, Intent::SeparateTurn, |_| {}), separate, "{doing}, separate");
    }
}

#[test]
fn a_prompt_with_settings_the_turn_cant_take_waits_for_it_to_end() {
    let faster = |prompt: &mut PromptRecord| prompt.prompt.selection.as_mut().unwrap().speed = Speed::Fast;
    let harder = |prompt: &mut PromptRecord| prompt.prompt.selection.as_mut().unwrap().effort = Effort::Max;
    for change in [faster, harder] {
        assert_eq!(waits(running(), Intent::Immediate, change), Some(Waiting::TurnEnd));
        assert_eq!(waits(idle(), Intent::Immediate, change), None);
        assert_eq!(waits(idle(), Intent::SeparateTurn, change), None);
    }
}

#[test]
fn a_prompt_for_another_agent_waits_for_work_to_end_and_a_login() {
    let none = |_: &PromptRecord| InMemory::default();
    let wrong = |prompt: &PromptRecord| {
        let mut earlier = prompt.clone();
        earlier.prompt.selection.as_mut().unwrap().effort = Effort::Max;
        prepared(&earlier)
    };
    let another = |prompt: &PromptRecord| prepared(&PromptRecord { id: "b".into(), ..prompt.clone() });
    let approval = Execution { foreground: Foreground::WaitingApproval { turn: None }, ..busy() };
    let ending = Execution { foreground: Foreground::Terminating, ..busy() };
    let not_ready = Execution { input: Input::Unavailable, ..idle() };
    for (doing, execution, waiting) in [
        ("idle, not ready", not_ready, Some(Waiting::AnotherAgent)),
        ("running", running(), Some(Waiting::AnotherAgent)),
        ("busy", busy(), Some(Waiting::AnotherAgent)),
        ("asking", approval, Some(Waiting::AnotherAgent)),
        ("starting", starting(), Some(Waiting::AgentStarting)),
        ("ending", ending, Some(Waiting::AgentEnding)),
        ("no agent", Execution::without_an_agent(), None),
    ] {
        for intent in [Intent::Immediate, Intent::SeparateTurn] {
            let elsewhere = |prompt: &mut PromptRecord| prompt.prompt.selection = Some(Box::new(another_agent()));
            let (old, new) = (run().selection.agent, another_agent().agent);
            for unprepared in [none as fn(&PromptRecord) -> InMemory, wrong, another] {
                let waits = |chat| waits_in_a_chat_with(chat, unprepared, execution.clone(), intent, elsewhere);
                assert_eq!(waits(old), waiting.or(Some(Waiting::Login)), "{doing}, {intent:?}");
                assert_eq!(waits(new), waiting.or(Some(Waiting::Preparing)), "{doing}, {intent:?}, already changed");
            }
            let waits = waits_in_a_chat_with(old, prepared, execution.clone(), intent, elsewhere);
            assert_eq!(waits, waiting, "{doing}, {intent:?}, with a login");
        }
    }
}

#[test]
fn an_immediate_switch_needs_an_idle_chat() {
    let approval = Execution { foreground: Foreground::WaitingApproval { turn: None }, ..busy() };
    let ending = Execution { foreground: Foreground::Terminating, ..busy() };
    let mut switch = pending(Intent::Immediate);
    switch.prompt.selection = Some(Box::new(another_agent()));
    for execution in [starting(), running(), busy(), approval, ending] {
        let saved = chat(run().selection.agent, execution);
        assert_eq!(saved.resume_for(&switch), Err(Refusal::AgentBusy));
    }
    let mut saved = chat(run().selection.agent, idle());
    assert_eq!(saved.resume_for(&switch), Ok(SessionControl::Active));
    saved.queue.push(pending(Intent::Immediate));
    assert_eq!(saved.resume_for(&switch), Err(Refusal::AgentBusy));
}

#[test]
fn an_agent_that_doesnt_offer_the_chats_mode_starts_in_its_default() {
    let agents = Agents::new([claude(), codex()].into());
    let chat = protocol::fixtures::full_access();
    let default = codex().default_mode().unwrap();
    assert_ne!(default, chat);
    assert_eq!(agents.launch_mode(AgentKind::Claude, chat), chat);
    assert_eq!(agents.launch_mode(AgentKind::Codex, chat), default);
}
