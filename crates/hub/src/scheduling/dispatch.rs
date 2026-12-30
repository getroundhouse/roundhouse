use std::sync::Arc;

pub(super) use hub_scheduling::SentCommand;
use hub_scheduling::{
    Agents, Disposition, Facts, InMemory, Kept, Next, PreparedFor, PromptRecord, Question, Requested, ScheduleControl,
    Stream, ToPrepare, Waiting,
};
use protocol::capability::Control;
use protocol::capability::conversation::Start;
use protocol::client::error_chain;
use protocol::model::{AgentDescription, ChatId, ClientMessageId, RunId, StoppedBy};
use protocol::prompt::ModelSelection;
use protocol::worker::executions::{Compaction, ControlId, ControlRequest, Opening, PromptDelivery, WorkerEvent};
use protocol::worker::reads::follow_prompt;
use rrpc::{CommandReply, Cursor, Error, Event};
use tracing::error;

use super::PromptEdit;
use super::controls::Controls;
use super::hub_requests::Callers;
use super::letting_go::Waiters;
use super::link::{Link, Lost};
use crate::chat::{Now, Transcript, read_as_compaction};
use crate::hub;
use crate::logins::NO_ACCOUNT_TO_SPARE;
use crate::store::operations::for_operation;
use crate::store::{Closing, FromWorker, LaunchLogin, Report, RunLaunch, Schedule, Store, StoreError};

/// Every method can wait for the database, so none runs on an async thread.
pub(super) struct Dispatch {
    pub(super) store: Arc<Store>,
    pub(super) chat: Schedule,
    pub(super) agents: Agents,
    pub(super) memory: InMemory,
    /// The one that what `memory` has as prepared is to launch with.
    login: Option<LaunchLogin>,
    /// What the last command sent is to launch with, if it launches an agent.
    launched: Option<RunLaunch>,
    pub(super) callers: Callers,
    pub(super) letting_go: Waiters,
    pub(super) controls: Controls,
}

pub(super) struct Decided {
    pub(super) sent: Option<Sent>,
    pub(super) settled: bool,
    pub(super) needs_a_worker: bool,
    pub(super) to_prepare: Option<(PreparedFor, ModelSelection, hub::ToPrepare)>,
}

pub(super) struct Sent {
    pub(super) command: SentCommand,
    pub(super) reply: CommandReply<()>,
}

impl Dispatch {
    pub(super) fn open(
        store: Arc<Store>,
        chat: ChatId,
        agents: Arc<[AgentDescription]>,
    ) -> Result<(Self, bool), StoreError> {
        let mut chat = Schedule::new(chat);
        store.cancel_hub_requests(&mut chat)?;
        let refresh = chat.read(&store)?.execution.is_some();
        let (memory, agents) = (InMemory::default(), Agents::new(agents));
        let (callers, letting_go, controls) = (Callers::default(), Waiters::default(), Controls::default());
        Ok((Self { store, chat, agents, memory, login: None, launched: None, callers, letting_go, controls }, refresh))
    }

    /// Clients can follow what was committed, though they may not have been told of it yet.
    pub(super) fn show_committed(&mut self, transcript: &Transcript) {
        // A change that failed leaves nothing in memory, and the next decision reads it.
        let Some(through) = self.chat.logged_through() else { return };
        let Ok(saved) = self.chat.read(&self.store) else { return };
        let run = saved.run().map(|run| run.id);
        let conversing = !saved.interaction.is_typing();
        let events = self.chat.committed().into_iter().flat_map(|committed| &committed.events);
        transcript.committed(events.map(|appended| &appended.event), &Now { through, run, conversing });
        transcript.speaking(self.chat.read_through().cloned());
    }

    pub(super) fn cursor(&mut self) -> Result<Option<Cursor>, Lost> {
        self.chat.read(&self.store).map(|s| s.cursor).map_err(|error| self.unsaved("reading its cursor", &error))
    }

    /// `build` is its worker's.
    pub(super) fn record(&mut self, event: &Event<WorkerEvent, u64>, build: Option<&str>) -> rrpc::Result<Report> {
        let (operation, title) = self.completes(&event.value);
        let known =
            FromWorker { asking: self.memory.asking(), launched: self.launched.as_ref(), build, title: title.as_ref() };
        let recorded = for_operation(operation, || self.store.record_worker_event(&mut self.chat, event, known));
        let recorded = recorded.map_err(|error| {
            self.failed("recording what its worker reported", &error);
            Error::Internal
        })?;
        match recorded {
            // A repeat can be from before the attempt in flight.
            Report::Repeated => {}
            Report::Recorded => {
                if let WorkerEvent::RunExited { run, .. } = &event.value {
                    self.callers.last_exit = self.callers.last_exit.max(Some(*run));
                }
                self.memory.learned(event.source, &event.value);
                self.control_answered(&event.value);
                if let WorkerEvent::EndRunCompleted { run, outcome } = &event.value {
                    self.end_run_answered(*run, outcome).map_err(StoreError::rpc_failure)?;
                }
            }
            Report::StopFinished => {
                self.memory.stopped();
                self.controls_lost("the chat was stopped before the agent answered");
            }
        }
        Ok(recorded)
    }

    pub(super) fn stop_for_archive(&mut self, link: Option<&Link>) -> Result<(), StoreError> {
        let may_be_running = self.facts_on(link)?.may_be_running();
        self.store.stop_for_archive(&mut self.chat, may_be_running)?;
        if self.chat.read(&self.store)?.hold == Some(super::Hold::EndingForArchive) {
            self.callers.stops.send_replace(());
        }
        Ok(())
    }

    pub(super) fn stop(&mut self, by: StoppedBy, link: Option<&Link>) -> Result<(), StoreError> {
        let facts = self.facts_on(link)?;
        let (may_be_running, may_be_asked) = (facts.may_be_running(), facts.may_be_asked());
        if may_be_asked {
            self.store.stop_asked(&mut self.chat, by)?;
        } else {
            self.store.stop_chat(&mut self.chat, by, may_be_running)?;
        }
        self.callers.stops.send_replace(());
        self.withdraw_controls();
        Ok(())
    }

    pub(super) fn close(&mut self, force: bool, link: Option<&Link>) -> Result<(), StoreError> {
        let facts = self.facts_on(link)?;
        let closing = if force { Closing::Anyway } else { Closing::Safely(facts.stream) };
        let may_be_running = facts.may_be_running();
        self.store.close_chat(&mut self.chat, closing, may_be_running)?;
        self.callers.stops.send_replace(());
        Ok(())
    }

    /// Whether the new text asks for a compaction depends on the agent the prompt is for.
    pub(super) fn edit(&mut self, edit: PromptEdit) -> Result<u64, StoreError> {
        let agents = &self.agents;
        self.store.edit_prompt(&mut self.chat, edit, |saved, prompt| {
            let agent = prompt.prompt.selection.as_ref().map_or(saved.conversation.agent, |to| to.agent);
            let running = saved.execution.as_ref().and_then(|work| work.run.as_ref());
            let running = running.filter(|run| run.selection.agent == agent).and_then(|run| run.capabilities.as_ref());
            let claims = running.or_else(|| agents.describe(agent).map(|described| &described.capabilities));
            read_as_compaction(&prompt.prompt, &prompt.from, claims)
        })
    }

    /// `login` is `None` only for a chat in a test.
    pub(super) fn prepared(&mut self, what: PreparedFor, selection: ModelSelection, login: Option<LaunchLogin>) {
        self.memory.prepared(what, selection);
        self.login = login;
    }

    pub(super) fn reading_closed(&mut self) {
        if let Err(error) = self.store.settle_closed_reading(&mut self.chat) {
            self.failed("recording how a reply ended", &error);
        }
    }

    pub(super) fn worker_gone(&mut self) -> Result<(), StoreError> {
        self.store.worker_lost(&mut self.chat)
    }

    /// A pending prompt fails as one whose launch did. A queued one stays, and the queue with it.
    pub(super) fn fail(&mut self, prompt: &ClientMessageId, cause: String) {
        if let Err(error) = self.store.prompt_unprepared(&mut self.chat, prompt, cause) {
            self.failed("saving why a prompt couldn't go", &error);
        }
    }

    /// Whether that ended the wait. It doesn't end a Stop's.
    pub(super) fn no_worker(&mut self, cause: String) -> bool {
        let Ok(facts) = self.facts_on(None) else { return false };
        if matches!(facts.saved.control, ScheduleControl::Stopping { .. }) {
            return false;
        }
        let next = facts.saved.next_in_line().map(|prompt| prompt.id.clone());
        self.cannot_start(&cause);
        if let Some(next) = next {
            self.fail(&next, cause);
        }
        true
    }

    pub(super) fn disconnected(&mut self) {
        self.memory.disconnected();
        self.controls_lost("its machine disconnected before it answered");
        self.let_go_ended(&Err(Kept::Unreachable));
    }

    /// Sends the next prompt, control or Stop if it can go.
    pub(super) fn decide(&mut self, link: Option<&Link>) -> Result<Decided, Lost> {
        self.settle_callers(link);
        self.settle_letting_go().map_err(|error| self.unsaved("checking which run it's on", &error))?;
        self.chat.refresh(&self.store).map_err(|error| self.unsaved("checking its workspace", &error))?;
        self.settle_controls(link).map_err(|error| self.unsaved("checking whether its agent can be asked", &error))?;
        let stream = super::link::stream_of(link, &self.memory);
        if self.memory.rules_out_delivery(stream)
            && self.chat.read(&self.store).map_err(|_| Lost::Storage)?.handoff.is_some()
        {
            self.store.never_handed_over(&mut self.chat).map_err(|error| self.unsaved("settling a prompt", &error))?;
        }
        let chat = self.chat.id.clone();
        let decided = |facts: Facts<'_>, next: Next<'_>, sent| Decided {
            sent,
            settled: facts.settled()
                && link.is_none_or(|link| {
                    // The processing watch advances its cursor only after writing the acknowledgement.
                    facts.stream == Stream::CaughtUp
                        && link.watch.as_ref().map(rrpc::ProcessedWatch::cursor) == facts.saved.cursor
                }),
            needs_a_worker: next == Next::Wait(Waiting::Connection),
            to_prepare: if let Next::Prepare(what) = next { to_prepare(&chat, what) } else { None },
        };
        let facts = self.facts(stream).map_err(|_| Lost::Storage)?;
        let next = facts.next();
        let sent = match (next, link) {
            (Next::Offer(prompt), Some(link)) => {
                // A pending prompt for this agent is already in the log. Only promotion or a switch changes the chat.
                let promote = prompt.disposition == Disposition::Queued || facts.saved.change_for(prompt).is_some();
                let released = if promote {
                    let id = prompt.id.clone();
                    let released = self.store.release_prompt(&mut self.chat, &id, &self.agents);
                    released.map_err(|error| self.unsaved("letting a prompt go", &error))?
                } else {
                    Some(prompt.clone())
                };
                if let Some(prompt) = released { self.deliver(link, prompt)? } else { None }
            }
            (Next::Stop(request), Some(link)) => {
                let reply = link.client.stop(self.chat.id.clone(), request).enqueue().map_err(Lost::Command)?;
                Some(Sent { command: SentCommand::Stop, reply })
            }
            (Next::Ask(question), Some(link)) => {
                let asked = match question {
                    Question::Requested(requested) => Asked::Requested(requested.clone()),
                    Question::Due(run, due) => Asked::Due(run, due.control()),
                };
                self.ask(link, asked)?
            }
            (Next::Offer(_) | Next::Stop(_) | Next::Ask(_), None)
            | (Next::Nothing | Next::Wait(_) | Next::Prepare(_), _) => return Ok(decided(facts, next, None)),
        };
        if let Some(sent) = &sent {
            self.memory.sent(&sent.command);
        }
        let facts = self.facts(stream).map_err(|_| Lost::Storage)?;
        Ok(decided(facts, facts.next(), sent))
    }

    pub(super) fn facts_on(&mut self, link: Option<&Link>) -> Result<Facts<'_>, StoreError> {
        self.facts(super::link::stream_of(link, &self.memory))
    }

    fn facts(&mut self, stream: Stream) -> Result<Facts<'_>, StoreError> {
        let saved = self.chat.read(&self.store)?;
        Ok(Facts { saved, memory: &self.memory, agents: &self.agents, stream })
    }

    fn deliver(&mut self, link: &Link, prompt: PromptRecord) -> Result<Option<Sent>, Lost> {
        let PromptRecord { id, mut prompt, from, intent, compaction, logged, .. } = prompt;
        if self.needs_an_account()? {
            self.fail(&id, NO_ACCOUNT_TO_SPARE.to_owned());
            return Ok(None);
        }
        let compaction = compaction.zip(logged).map(|(asked, at)| Compaction { asked: at, keeping: asked.keeping });
        let opening = self.opening()?;
        let login = self.login.take();
        let run = self.store.hand_over(&mut self.chat, &id, login.as_ref());
        let Some(run) = run.map_err(|error| self.unsaved("saving that a prompt is about to go", &error))? else {
            self.memory.unprepared();
            return Ok(None);
        };
        let opening = opening(run);
        self.launches(&opening, login);
        // The queue and the log keep the line a person reads.
        if let Some(news) = follow_prompt(&from) {
            prompt.text = news.to_string();
        }
        let context = logged.filter(|_| compaction.is_none()).map(|seq| from.agent_context(seq));
        let delivery = PromptDelivery { id: id.clone(), prompt, intent, opening, compaction, context };
        let reply = link.client.deliver(self.chat.id.clone(), delivery).enqueue().map_err(|refused| {
            if let Err(error) = self.store.never_handed_over(&mut self.chat) {
                self.failed("saving that a prompt didn't go", &error);
            }
            Lost::Command(refused)
        })?;
        Ok(Some(Sent { command: SentCommand::Deliver(id), reply }))
    }

    /// Whether what's about to go would only fail for want of an account, which the chat then says. It's failed here
    /// instead of by the worker, which would keep the chat from moving to an account until it had answered.
    fn needs_an_account(&mut self) -> Result<bool, Lost> {
        let none_to_spare = self.login.as_ref().is_some_and(|login| login.no_account_to_spare);
        if !none_to_spare || self.chat.read(&self.store).map_err(|_| Lost::Storage)?.run().is_some() {
            return Ok(false);
        }
        let needs_one = self.store.needs_an_account(&mut self.chat);
        let needs_one = needs_one.map_err(|error| self.unsaved("saving that it needs an account", &error))?;
        if needs_one {
            self.login = None;
            self.memory.unprepared();
        }
        // Otherwise it was put on one meanwhile, and what follows has it prepared again.
        Ok(needs_one)
    }

    fn ask(&mut self, link: &Link, asked: Asked) -> Result<Option<Sent>, Lost> {
        let request = match asked {
            Asked::Requested(requested) if requested.launch.is_some() && self.needs_an_account()? => {
                self.unprepared(PreparedFor::Control(requested.id), NO_ACCOUNT_TO_SPARE.to_owned());
                None
            }
            Asked::Requested(requested) => self.requested(requested)?,
            Asked::Due(run, control) => {
                let id = ControlId::from(uuid::Uuid::new_v4().to_string());
                let control = Some(Box::new(control));
                Some(ControlRequest { id, run, launch: None, control, without_secrets: None })
            }
        };
        let Some(request) = request else { return Ok(None) };
        let id = request.id.clone();
        let reply = link.client.control(self.chat.id.clone(), request).enqueue().map_err(Lost::Command)?;
        Ok(Some(Sent { command: SentCommand::Control(id), reply }))
    }

    pub(super) fn take_login(&mut self) -> Option<LaunchLogin> {
        self.login.take()
    }

    pub(super) fn launches(&mut self, opening: &Opening, login: Option<LaunchLogin>) {
        let resumed = matches!(opening.start, Start::Resume { .. });
        self.launched = Some(RunLaunch { run: opening.run, resumed, login: login.map(|login| login.supplied) });
    }

    pub(super) fn launched_run(&self) -> Option<RunId> {
        self.launched.as_ref().map(|launched| launched.run)
    }

    /// What a launch carries, as the chat is now. Reads it all before the caller takes a run number and saves that the
    /// launch is about to go.
    pub(super) fn opening(&mut self) -> Result<impl FnOnce(RunId) -> Opening + use<>, Lost> {
        let history = self.store.pending_history(&self.chat.id);
        let history = history.map_err(|error| self.unsaved("reading its conversation", &error))?;
        let saved = self.chat.read(&self.store).map_err(|_| Lost::Storage)?;
        let (agent, mode, interaction) = (saved.conversation.agent, saved.mode, saved.interaction.mode());
        let mut start = saved.conversation.clone().start(history, &self.agents);
        // The agent may no longer have the conversation, and only the worker finds out.
        if let Start::Resume { history, .. } = &mut start {
            let recent = self.store.history_through(&self.chat.id, None);
            *history = recent.map_err(|error| self.unsaved("reading its conversation", &error))?;
        }
        let mode = self.agents.launch_mode(agent, mode);
        Ok(move |run| Opening { run, mode, interaction, start })
    }

    pub(super) fn unsaved(&self, doing: &'static str, error: &StoreError) -> Lost {
        self.failed(doing, error);
        Lost::Storage
    }

    pub(super) fn failed(&self, doing: &'static str, error: &(dyn std::error::Error + 'static)) {
        error!(
            name: "scheduling.storage_failed",
            chat = %self.chat.id,
            doing,
            error = error_chain(error),
            "Couldn't use the database for a chat"
        );
    }
}

enum Asked {
    Requested(Requested),
    Due(RunId, Control),
}

fn to_prepare(chat: &ChatId, what: ToPrepare<'_>) -> Option<(PreparedFor, ModelSelection, hub::ToPrepare)> {
    let (what, selection, files) = match what {
        ToPrepare::Prompt(PromptRecord { id, prompt, .. }) => {
            (PreparedFor::Prompt(id.clone()), prompt.selection.as_deref()?.clone(), prompt.files.clone())
        }
        ToPrepare::Control(id, selection) => (PreparedFor::Control(id.clone()), selection.clone(), Vec::new()),
    };
    let agent = selection.agent;
    Some((what, selection, hub::ToPrepare { chat: chat.clone(), agent, files }))
}
