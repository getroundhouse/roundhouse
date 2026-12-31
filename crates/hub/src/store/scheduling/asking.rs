use protocol::event::EventBody;
use protocol::event::diagnostic::Report;
use protocol::model::{AgentKind, ChatId, ClientMessageId, PromptDrop, RunId, StoppedBy};
use protocol::worker::executions::{PromptFailure, WorkerEvent};

use super::super::chats::{chat_login_of, close_on, set_settings};
use super::super::database::bump;
use super::super::events::{change_agent, insert_scheduled};
use super::super::follows::stopped_on;
use super::super::lifecycle::{inspect, warn_if_setup_failed};
use super::super::prompts::settled_on;
use super::super::run_logins::record_run_login;
use super::super::{Fact, LaunchLogin, Store, StoreError};
use super::commit::Commit;
use super::reporting::Recorder;
use super::rows::{read_conversation, read_hold, settle_prompt};
use super::said::cancel_approvals;
use super::submitting::log_prompt;
use super::{FromWorker, Schedule};
use crate::scheduling::{
    Agents, Attempt, Disposition, Ending, Failure, Hold, PromptRecord, SavedSchedule, ScheduleControl, Stream,
};

/// What closing a chat may interrupt.
#[derive(Clone, Copy)]
pub(crate) enum Closing {
    /// Nothing. An idle agent is only known to be once its worker has caught up.
    Safely(Stream),
    Anyway,
}

pub(super) struct Stop {
    pub(super) by: StoppedBy,
    /// What the starts and answers it withdraws are told.
    pub(super) why: PromptDrop,
    pub(super) may_be_running: bool,
}

impl Store {
    /// Changes the chat to the prompt's agent, which only a chat with no agent running can do, and takes the prompt
    /// out of the queue. It keeps its place and still asks for its own turn. The conversation before it is over, and
    /// its goal with it. `None`, with nothing saved, if something has changed since the chat chose this prompt, or the
    /// agent can't take over the chat as it is now.
    pub(crate) fn release_prompt(
        &self,
        chat: &mut Schedule,
        id: &ClientMessageId,
        agents: &Agents,
    ) -> Result<Option<PromptRecord>, StoreError> {
        chat.change(self, |tx, chat, now, saved| {
            let Some(mut prompt) = still_next(saved, id) else { return Ok(None) };
            if let Some(to) = saved.change_for(&prompt) {
                let Some((changed, settings)) = agents.change(saved.conversation.agent, to, saved.mode) else {
                    return Ok(None);
                };
                let conversation = agents.new_conversation_id(to.agent);
                change_agent(tx, chat, to.agent, conversation.as_ref())?;
                set_settings(tx, chat, &settings, None, false)?;
                insert_scheduled(tx, chat, now, None, &changed, None)?;
                (saved.conversation, saved.mode) = read_conversation(tx, chat)?;
                saved.goal = None;
            }
            if prompt.disposition == Disposition::Queued {
                log_prompt(tx, chat, now, saved, &mut prompt)?;
                super::rows::rewrite_prompt(tx, chat, &prompt)?;
                tx.changed(Fact::Queue);
                tx.changed(Fact::Work);
                if let Some(waiting) = saved.queue.iter_mut().find(|waiting| waiting.id == *id) {
                    waiting.clone_from(&prompt);
                }
            }
            Ok(Some(prompt))
        })
    }

    /// The run it would start, or `None` if something has changed since the chat chose this prompt. An archive that
    /// follows this commit must account for the delivery even before the worker sees it.
    pub(crate) fn hand_over(
        &self,
        chat: &mut Schedule,
        id: &ClientMessageId,
        login: Option<&LaunchLogin>,
    ) -> Result<Option<RunId>, StoreError> {
        chat.change(self, |tx, chat, now, saved| {
            let Some(prompt) = still_next(saved, id) else { return Ok(None) };
            let Some(selection) = prompt.prompt.selection.as_deref() else { return Ok(None) };
            let run = RunId::new(bump(tx, "run")?);
            if let Some(login) = login
                && !record_launch(tx, chat, saved, run, selection.agent, login)?
            {
                return Ok(None);
            }
            warn_if_setup_failed(tx, chat, now)?;
            saved.handoff = Some(id.clone());
            if let Some(prompt_seq) = prompt.logged {
                let sent = EventBody::Diagnostic { fact: Box::new(Report::PromptDispatched { prompt_seq }) };
                let to = saved.run().map_or(run, |running| running.id);
                insert_scheduled(tx, chat, now, Some(to), &sent, None)?;
            }
            Ok(Some(run))
        })
    }

    /// Fails the prompt as a launch that failed does, since only the person can put right what keeps it from going. One
    /// still queued stays there, and the queue waits for them.
    pub(crate) fn prompt_unprepared(
        &self,
        chat: &mut Schedule,
        id: &ClientMessageId,
        cause: String,
    ) -> Result<(), StoreError> {
        chat.change(self, |tx, chat, now, saved| {
            let Some(prompt) = still_next(saved, id) else { return Ok(()) };
            let mut recorder = Recorder::new(tx, chat, now, saved, FromWorker::default());
            if prompt.disposition == Disposition::Queued {
                recorder.fail(Failure::Launch { cause });
                return Ok(());
            }
            recorder.record(&WorkerEvent::PromptFailed { prompt: id.clone(), failure: PromptFailure::Launch(cause) })
        })
    }

    /// The connection refused it or its worker has caught up without it.
    pub(crate) fn never_handed_over(&self, chat: &mut Schedule) -> Result<(), StoreError> {
        chat.change(self, |tx, chat, now, saved| {
            let Some(prompt) = saved.handoff.clone() else { return Ok(()) };
            Recorder::new(tx, chat, now, saved, FromWorker::default()).record(&WorkerEvent::PromptBlocked { prompt })
        })
    }

    /// For a used chat. Closing it is also a Stop.
    pub(crate) fn close_chat(
        &self,
        chat: &mut Schedule,
        closing: Closing,
        may_be_running: bool,
    ) -> Result<(), StoreError> {
        chat.change(self, |tx, chat, now, saved| {
            if let Closing::Safely(stream) = closing
                && saved.hold != Some(Hold::ChatClosed)
                && !inspect(tx, std::slice::from_ref(chat), |_| stream == Stream::CaughtUp)?.at_risk.is_empty()
            {
                return Err(StoreError::WorkAtRisk);
            }
            let (files, mut told) = close_on(tx, chat, now)?;
            if !files.is_empty() {
                told.files.chats.push((chat.clone(), files));
            }
            tx.told(told);
            saved.hold = read_hold(tx, chat)?;
            let why = PromptDrop::ChatClosed;
            stop(tx, chat, now, saved, Stop { by: StoppedBy::Person, why, may_be_running })?;
            tx.changed(Fact::Draft);
            tx.changed(Fact::Answers);
            tx.changed(Fact::Decision);
            tx.changed(Fact::Reading);
            if saved.interaction.device().is_some() {
                tx.changed(Fact::Conversation);
            }
            Ok::<_, StoreError>(())
        })?;
        self.grant_changes.send_replace(());
        Ok(())
    }

    /// Leaves the chat stopped.
    pub(crate) fn reopen_chat(&self, chat: &mut Schedule) -> Result<(), StoreError> {
        chat.change(self, |tx, chat, _, saved| {
            tx.execute(
                "UPDATE chats SET closed_at_ms = NULL WHERE id = ? AND closed_at_ms IS NOT NULL",
                [chat.as_str()],
            )?;
            saved.hold = read_hold(tx, chat)?;
            tx.changed(Fact::Reading);
            if saved.interaction.device().is_some() {
                tx.changed(Fact::Conversation);
            }
            Ok::<_, StoreError>(())
        })
    }

    /// A delayed wakeup can't stop a chat after the workspace has reopened.
    pub(crate) fn stop_for_archive(&self, chat: &mut Schedule, may_be_running: bool) -> Result<(), StoreError> {
        chat.change(self, |tx, chat, now, saved| {
            if saved.hold == Some(Hold::EndingForArchive)
                && matches!(saved.control, ScheduleControl::Active | ScheduleControl::Failed { .. })
            {
                let why = PromptDrop::Archived;
                stop(tx, chat, now, saved, Stop { by: StoppedBy::Unknown, why, may_be_running })?;
            }
            Ok(())
        })
    }

    pub(crate) fn stop_chat(&self, chat: &mut Schedule, by: StoppedBy, may_be_running: bool) -> Result<(), StoreError> {
        chat.change(self, |tx, chat, now, saved| {
            stop(tx, chat, now, saved, Stop { by, why: PromptDrop::NotTaken, may_be_running })
        })
    }
}

/// Records whose login a launch has, in the transaction that gives its run a number. False, with nothing to keep, if
/// the chat has moved to another login since this one was chosen. An agent that's running takes the prompt under its
/// own login, so the chat isn't put on this one.
pub(super) fn record_launch(
    tx: &Commit<'_>,
    chat: &ChatId,
    saved: &SavedSchedule,
    run: RunId,
    agent: AgentKind,
    login: &LaunchLogin,
) -> Result<bool, StoreError> {
    if chat_login_of(tx, chat)?.as_ref() != Some(&login.on) {
        return Ok(false);
    }
    if let Some((account, placed)) = &login.given {
        let placed = (!saved.has_running(agent)).then_some(*placed);
        tx.assigned(record_run_login(tx, chat, run, account, placed)?);
    }
    Ok(true)
}

/// Another chat's commit, a hold or a Stop can have come between the decision and this.
fn still_next(saved: &SavedSchedule, id: &ClientMessageId) -> Option<PromptRecord> {
    let next = if saved.hold.is_none() { saved.next_in_line() } else { None };
    next.filter(|prompt| prompt.id == *id).cloned()
}

/// Withdraws every pending prompt, and ends all that could start the chat again or that waits for an answer. The worker
/// can already have a pending prompt, so whether its agent got it stays open until the stream settles it.
pub(super) fn stop(
    tx: &Commit<'_>,
    chat: &ChatId,
    now: i64,
    saved: &mut SavedSchedule,
    stop: Stop,
) -> Result<(), StoreError> {
    let Stop { by, why, may_be_running } = stop;
    if let Some(control) = saved.control.stopped(by, may_be_running) {
        saved.control = control;
    }
    if let Some(turn) = saved.turn() {
        super::super::archive_after_turn::take_archive_request(tx, chat, turn)?;
    }
    // Whatever they let the agent do is what's being stopped.
    saved.answered.clear();
    for prompt in saved.queue.iter_mut().filter(|prompt| prompt.disposition == Disposition::Pending) {
        let attempt = if saved.handoff.as_ref() == Some(&prompt.id) {
            if let Some(prompt) = prompt.logged {
                let unconfirmed = EventBody::PromptUnconfirmed { prompt, withdrawn: true };
                insert_scheduled(tx, chat, now, None, &unconfirmed, None)?;
            }
            Attempt::Unknown
        } else {
            log_drop(tx, chat, now, prompt)?;
            Attempt::NotDelivered
        };
        prompt.disposition = Disposition::Ended { how: Ending::Withdrawn(attempt) };
        settle_prompt(tx, chat, prompt)?;
        tx.changed(Fact::Work);
        tx.told(settled_on(tx, chat, prompt, why, now)?);
    }
    saved.queue.retain(|prompt| prompt.disposition == Disposition::Queued);
    tx.told(stopped_on(tx, chat, now)?);
    cancel_approvals(tx, chat, now, None)
}

/// For a prompt that never reached the agent and won't.
pub(super) fn log_drop(tx: &Commit<'_>, chat: &ChatId, now: i64, prompt: &PromptRecord) -> Result<(), StoreError> {
    if let Some(prompt) = prompt.logged {
        insert_scheduled(tx, chat, now, None, &EventBody::PromptDropped { prompt }, None)?;
    }
    Ok(())
}
