//! What the hub does about each thing a worker can report, for a prompt that joins the turn and one that doesn't.

use protocol::capability::settings::{Effort, LiveChanges, Speed, Takes};
use protocol::capability::turns::GoalStatus;
use protocol::model::{AgentKind, ApprovalId, Interaction, QueueOrigin, Seq};
use protocol::prompt::{Prompt, PromptFrom};
use protocol::worker::executions::{AgentRun, Execution, Foreground, Input, Intent};

use crate::testing::{another_agent, busy, claude, codex, idle, run, running, starting};
use crate::{
    Agents, Conversation, Disposition, Facts, InMemory, Next, PreparedFor, PromptRecord, Refusal, SavedSchedule,
    ScheduleControl, SentCommand, Stream, ToPrepare, Waiting,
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
        Next::Prepare(ToPrepare::Prompt(next)) => {
            assert_eq!(next, &saved.queue[0]);
            Some(Waiting::Preparing)
        }
        Next::Prepare(ToPrepare::Control(..)) => panic!("no control requested"),
        Next::Nothing | Next::Stop(_) | Next::Ask(_) => panic!("neither goes nor waits"),
    }
}

pub(crate) fn pending(intent: Intent) -> PromptRecord {
    let prompt = Prompt { selection: Some(Box::new(run().selection)), ..Prompt::new("do a") };
    PromptRecord {
        id: "a".into(),
        revision: 0,
        prompt,
        from: PromptFrom::Person,
        origin: QueueOrigin::Person,
        device: None,
        compaction: None,
        intent,
        disposition: Disposition::Pending,
        logged: Some(Seq::FIRST),
    }
}

pub(crate) fn chat(agent: AgentKind, execution: Execution) -> SavedSchedule {
    SavedSchedule {
        control: ScheduleControl::Active,
        queue: Vec::new(),
        handoff: None,
        launch: None,
        execution: Some(execution),
        finished_through: None,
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
        saved.control = ScheduleControl::Stopped;
        assert_eq!(saved.resume_for(&immediate), Ok(ScheduleControl::Active), "{goal:?}");
        let switched = if held { Err(Refusal::UnfinishedGoal) } else { Ok(ScheduleControl::Active) };
        assert_eq!(saved.resume_for(&switch), switched, "{goal:?}");
        saved.control = ScheduleControl::Active;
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
fn a_prompt_in_flight_holds_the_next_offer_until_its_outcome() {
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
    assert!(memory.awaits(&command));
    let source = rrpc::SourceId { source: [1; 16], generation: [1; 16] };
    memory.learned(source, &protocol::worker::executions::WorkerEvent::PromptBlocked { prompt: "a".into() });
    saved.handoff = None;
    assert!(!memory.awaits(&command));
    let facts = Facts { saved: &saved, memory: &memory, agents: &agents, stream: Stream::CaughtUp };
    assert_eq!(
        facts.next(),
        Next::Prepare(ToPrepare::Prompt(&saved.queue[0])),
        "what the last attempt had may have expired"
    );
    let memory = prepared(&saved.queue[0]);
    let facts = Facts { saved: &saved, memory: &memory, agents: &agents, stream: Stream::CaughtUp };
    assert_eq!(facts.next(), Next::Offer(&saved.queue[0]));
}

#[test]
fn a_closed_chat_can_release_its_scheduler_after_confirmed_loss_but_not_on_disconnect() {
    let agents = Agents::new([claude(), codex()].into());
    let memory = InMemory::default();
    let mut saved = chat(run().selection.agent, Execution::without_an_agent());
    saved.hold = Some(crate::Hold::ChatClosed);
    saved.control = ScheduleControl::Stopped;
    let facts = Facts { saved: &saved, memory: &memory, agents: &agents, stream: Stream::Disconnected };
    assert!(!facts.settled());
    assert_eq!(facts.next(), Next::Wait(Waiting::Connection));

    saved.execution = None;
    let facts = Facts { saved: &saved, memory: &memory, agents: &agents, stream: Stream::Disconnected };
    assert!(facts.settled());
    assert_eq!(facts.next(), Next::Nothing);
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
    let approval = Execution { foreground: Foreground::WaitingApproval { turn: 1 }, ..busy() };
    let mut saved = chat(run().selection.agent, approval);
    saved.goal = Some(GoalStatus::Blocked);
    saved.queue.push(pending(Intent::Immediate));
    let agents = Agents::new([claude(), codex()].into());
    let facts = Facts { saved: &saved, memory: &InMemory::default(), agents: &agents, stream: Stream::CaughtUp };
    assert!(saved.awaits_approval());
    assert_eq!(facts.next(), Next::Wait(Waiting::Approval));
}

#[test]
fn a_change_to_settings_waits_for_the_person_only_while_its_turn_goes_on() {
    let agents = Agents::new([claude(), codex()].into());
    let memory = prepared(&pending(Intent::Immediate));
    for (execution, approval, waiting) in
        [(running(), true, None), (busy(), true, Some(Waiting::Approval)), (idle(), false, None)]
    {
        let mut saved = chat(run().selection.agent, execution);
        saved.undecided = vec![ApprovalId::for_settings_change("1")];
        saved.queue.push(pending(Intent::Immediate));
        let next = Facts { saved: &saved, memory: &memory, agents: &agents, stream: Stream::CaughtUp }.next();
        assert_eq!(saved.awaits_approval(), approval);
        assert_eq!(next, waiting.map_or(Next::Offer(&saved.queue[0]), Next::Wait));
    }
}

#[test]
fn a_prompt_waits_only_for_what_stands_in_its_way() {
    let approval = |input| Execution { foreground: Foreground::WaitingApproval { turn: 1 }, input, ..running() };
    let ending = Execution { foreground: Foreground::Terminating { turn: None }, ..running() };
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
    let approval = Execution { foreground: Foreground::WaitingApproval { turn: 1 }, ..busy() };
    let ending = Execution { foreground: Foreground::Terminating { turn: None }, ..busy() };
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
                assert_eq!(waits(old), waiting.or(Some(Waiting::Preparing)), "{doing}, {intent:?}");
                assert_eq!(waits(new), waiting.or(Some(Waiting::Preparing)), "{doing}, {intent:?}, already changed");
            }
            let waits = waits_in_a_chat_with(old, prepared, execution.clone(), intent, elsewhere);
            assert_eq!(waits, waiting, "{doing}, {intent:?}, with a login");
        }
    }
}

#[test]
fn an_immediate_switch_needs_an_idle_chat() {
    let approval = Execution { foreground: Foreground::WaitingApproval { turn: 1 }, ..busy() };
    let ending = Execution { foreground: Foreground::Terminating { turn: None }, ..busy() };
    let mut switch = pending(Intent::Immediate);
    switch.prompt.selection = Some(Box::new(another_agent()));
    for execution in [starting(), running(), busy(), approval, ending] {
        let saved = chat(run().selection.agent, execution);
        assert_eq!(saved.resume_for(&switch), Err(Refusal::AgentBusy));
    }
    let mut saved = chat(run().selection.agent, idle());
    assert_eq!(saved.resume_for(&switch), Ok(ScheduleControl::Active));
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
