//! A model proposes a title. Only the transaction that checks for intervening changes
//! and writes the title can say what happened.
use protocol::event::EventBody;
use protocol::event::titles::{ChatTitleCheck, Check, Outcome, Reason, TitleContext, Transition, WorkspaceTitleCheck};
use protocol::model::{AgentKind, RunId, Seq, SessionId, Title, TitleSource, WorkspaceId};
use protocol::prompt::ModelSelection;
use rusqlite::{Transaction, params};

use super::title_rows::{Retitle, TitleTarget, session};
use super::updates::{WorkspaceInput, blocked, workspace_input};
use crate::store::events::insert_scheduled;
use crate::store::sessions::session_on;
use crate::store::workspaces::workspace_from_row;
use crate::store::{OneValue, Schedule, Store, StoreError, seq_column, text_of};

/// The worker fills in the evidence before awaiting a reply, so even a timeout can explain what was sent.
pub(crate) struct Attempt<I, A> {
    pub evidence: I,
    pub reply: Result<A, Reason>,
}

pub(crate) type ChatAttempt = Attempt<ChatTitleCheck, ChatProposal>;
pub(crate) type WorkspaceAttempt = Attempt<Option<(ModelSelection, WorkspaceInput)>, Option<Title>>;

pub(crate) struct ChatProposal {
    pub title: Option<Title>,
    pub context: TitleContext,
    pub transition: Transition,
}

pub(in crate::store) fn supplied(agent: AgentKind, title: Title, workspace_named: bool) -> EventBody {
    EventBody::ChatTitleChecked(Box::new(ChatTitleCheck::supplied(agent, title, workspace_named)))
}

impl Store {
    pub(crate) fn apply_chat_title(
        &self,
        owner: &mut Schedule,
        run: Option<RunId>,
        name_workspace: bool,
        attempt: ChatAttempt,
    ) -> Result<(), StoreError> {
        owner.change(self, |tx, id, now, _| {
            let Attempt { evidence: mut event, reply } = attempt;
            let (outcome, reason) = match reply {
                Err(reason) => stopped(reason),
                Ok(proposal) => {
                    event.proposed_title = proposal.title;
                    let decision = match event.turn_seq {
                        None => accept_first(tx, id, &mut event, name_workspace)?,
                        Some(end) => {
                            event.transition = Some(proposal.transition);
                            accept(tx, id, &event, end)?
                        }
                    };
                    if decision.1.is_none() {
                        event.context = Some(proposal.context);
                    }
                    decision
                }
            };
            event.check.outcome = outcome;
            event.check.reason = reason;
            let agent = event.agent;
            let summary = event.context.as_ref().map(serde_json::to_string).transpose()?;
            let through = event.turn_seq.unwrap_or_default();
            let body = EventBody::ChatTitleChecked(Box::new(event));
            let seq = insert_scheduled(tx, id, now, run, &body, None)?;
            // Even when the title stayed, the accepted summary can have changed.
            if let Some(context) = summary {
                tx.execute(
                    "INSERT INTO chat_title_context(chat, agent, through, summary_seq, context) VALUES(?,?,?,?,?)
                     ON CONFLICT(chat) DO UPDATE SET agent=excluded.agent, through=excluded.through,
                         summary_seq=excluded.summary_seq, context=excluded.context",
                    params![id.as_str(), text_of(&agent), seq_column(through), seq_column(seq), context],
                )?;
            }
            Ok(())
        })
    }

    /// The chat that started the timer owns the one event for the whole batch.
    pub(crate) fn apply_workspace_title(
        &self,
        owner: &mut Schedule,
        workspace: &WorkspaceId,
        changed_titles: u64,
        duration_ms: u64,
        attempt: WorkspaceAttempt,
    ) -> Result<(), StoreError> {
        owner.change(self, |tx, id, now, _| {
            let Attempt { evidence, reply } = attempt;
            let counts = evidence.as_ref().map(|(_, input)| input.counts());
            let (outcome, reason) = match (reply, &evidence) {
                (Err(reason), _) => stopped(reason),
                (Ok(_), None) => stopped(Reason::RequestFailed),
                (Ok(_), Some((model, input)))
                    if workspace_input(tx, workspace, model.agent)?.as_ref() != Some(input) =>
                {
                    stopped(Reason::InputsChanged)
                }
                (Ok(Some(title)), Some((_, input))) if input.before.generated() != Some(&title) => {
                    let target = TitleTarget::Workspace(workspace.clone());
                    target.write(tx, &title, input.before.replacement(), workspace_from_row)?;
                    (Outcome::Changed, None)
                }
                (Ok(_), Some(_)) => (Outcome::Kept, None),
            };
            let selection = evidence.map(|(model, _)| model);
            let result = WorkspaceTitleCheck {
                check: Check { outcome, reason, selection, duration_ms },
                changed_titles,
                chats: counts.map(|c| c.0),
                summaries: counts.map(|c| c.1),
            };
            insert_scheduled(tx, id, now, None, &EventBody::WorkspaceTitleChecked(Box::new(result)), None)?;
            Ok(())
        })
    }
}

fn accept_first(
    tx: &Transaction<'_>,
    id: &SessionId,
    event: &mut ChatTitleCheck,
    name_workspace: bool,
) -> Result<(Outcome, Option<Reason>), StoreError> {
    let Some(title) = &event.proposed_title else { return Ok(stopped(Reason::InvalidReply)) };
    // A manual rename protects each destination independently.
    if name_workspace {
        let workspace = session_on(tx, id)?.session.workspace_id;
        event.workspace_named =
            TitleTarget::Workspace(workspace).write(tx, title, Retitle::Generated, workspace_from_row)?.changed;
    }
    let newer: bool =
        tx.query_row("SELECT EXISTS(SELECT 1 FROM chat_title_context WHERE chat=?)", [id.as_str()], OneValue::read)?;
    if newer {
        return Ok(stopped(Reason::InputsChanged));
    }
    let edit = TitleTarget::Chat(id.clone()).write(tx, title, Retitle::Generated, session)?;
    Ok(if edit.changed {
        (Outcome::Changed, None)
    } else if edit.record.title_source == TitleSource::ByHand {
        stopped(Reason::Manual)
    } else {
        stopped(Reason::TitleChanged)
    })
}

fn accept(
    tx: &Transaction<'_>,
    id: &SessionId,
    event: &ChatTitleCheck,
    end: Seq,
) -> Result<(Outcome, Option<Reason>), StoreError> {
    let chat = session_on(tx, id)?.session;
    let renamed = chat.title != event.previous_title || chat.title_source != event.previous_source;
    if let Some(reason) = blocked(tx, &chat, event.agent, end)?.or(renamed.then_some(Reason::TitleChanged)) {
        return Ok((Outcome::Superseded, Some(reason)));
    }
    if let Some(title) = &event.proposed_title
        && (Some(title) != chat.title.as_ref() || chat.title_source != TitleSource::Generated)
    {
        let how = Retitle::Regenerated { over: chat.title.as_ref(), set: chat.title_source };
        TitleTarget::Chat(id.clone()).write(tx, title, how, session)?;
        return Ok((Outcome::Changed, None));
    }
    Ok((Outcome::Kept, None))
}

fn stopped(reason: Reason) -> (Outcome, Option<Reason>) {
    let outcome = match reason {
        Reason::InvalidReply | Reason::TimedOut | Reason::RequestFailed | Reason::Unknown => Outcome::Failed,
        Reason::NewPrompt | Reason::NewTurn | Reason::AgentChanged | Reason::TitleChanged | Reason::InputsChanged => {
            Outcome::Superseded
        }
        Reason::Manual
        | Reason::NoModel
        | Reason::Disabled
        | Reason::Unavailable
        | Reason::NoExchange
        | Reason::Busy => Outcome::Skipped,
    };
    (outcome, Some(reason))
}
