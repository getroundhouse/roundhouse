use std::sync::Arc;

use protocol::client::{ApiError, ErrorCode, HubNotice};
use protocol::event::{EventBody, TurnOutcome};
use protocol::model::{
    AttachmentId, ClientDevice, ClientMessageId, QueueDelivery, QueueIntent, QueueOrigin, QueuedPrompt, Seq, Session,
    SessionStatus,
};
use protocol::prompt::{Prompt, PromptFrom, PromptProblem};
use tokio::sync::oneshot;
use tracing::{error, warn};

use super::super::commands::{Asked, Unable, read_as_compaction};
use super::super::conversation::{Sending, has_the_conversation};
use super::super::{Command, LiveSession, LiveState};
use crate::hub::Hub;
use crate::store::{Changed, Queuing, Reading, Store, StoreError, Unqueued};

type Delivery = Seq;

/// What becomes of a compaction to queue when one is queued already.
pub(in super::super) enum IfOneIsQueued {
    /// As a typed one is, since what each says to keep may differ.
    QueueAnother,
    /// As `Compact` is, since a second would compact what the first just did.
    Leave,
}

#[derive(Debug, Default)]
pub(in super::super) struct QueueWatch {
    /// Oldest first. Until the agent has taken every one, a queued prompt could fold into the turn one of them starts.
    pub(super) untaken: Vec<Seq>,
    pub(super) held: bool,
}

impl QueueWatch {
    /// The hub has already dropped every prompt its last run's agents had.
    pub(in super::super) fn starting(held: bool) -> Self {
        Self { held, ..Self::default() }
    }

    pub(in super::super) fn is_held(&self) -> bool {
        self.held
    }

    /// One that went away mid-turn can, once the person lets the queue go on, since sending a prompt resumes the
    /// conversation.
    pub(in super::super) fn ready(&self, status: SessionStatus, closed: bool) -> bool {
        status.is_done() && self.untaken.is_empty() && !self.held && !closed
    }

    /// The agent stopped, went away or failed its turn, or the hub couldn't give it the prompt that started one, so
    /// it's for the person to say whether to go on, since the next prompt could fail as the turn did. A prompt the
    /// person sends lets it go on once its turn ends.
    pub(in super::super) fn held_after(
        &self,
        body: &EventBody,
        from: SessionStatus,
        to: SessionStatus,
        never_started: bool,
    ) -> Option<bool> {
        let stopped = matches!(body, EventBody::TurnEnded { outcome: TurnOutcome::Cancelled | TurnOutcome::Error, .. })
            || (from.in_turn() && matches!(body, EventBody::AgentExited { .. }));
        let went_away = to == SessionStatus::Interrupted && from != SessionStatus::Interrupted;
        // Only the person's prompt lets a held queue go on. One the hub wrote, such as an answer to a proposal, goes
        // from the queue once the queue's let go, or when the person sends it now, which sends only it.
        let held = if matches!(body, EventBody::UserPrompt { from: PromptFrom::Person | PromptFrom::FreshContext, .. })
        {
            false
        } else {
            self.held || stopped || went_away || never_started
        };
        (held != self.held).then_some(held)
    }

    pub(in super::super) fn hold(&mut self, held: bool) {
        self.held = held;
    }

    pub(in super::super) fn idle_is_stale(&self) -> bool {
        !self.untaken.is_empty()
    }

    pub(in super::super) fn untaken(&self) -> &[Seq] {
        &self.untaken
    }

    pub(in super::super) fn set_untaken(&mut self, untaken: Vec<Seq>) {
        self.untaken = untaken;
    }
}

impl LiveSession {
    /// Each of its files has to be one of the session's. One said out loud has to come from the device that has the
    /// conversation. A `/compact` is refused before the agent has had a turn, since there's nothing to compact.
    pub(crate) async fn queue(
        &self,
        client_msg_id: ClientMessageId,
        prompt: Prompt<AttachmentId>,
        device: Option<&ClientDevice>,
    ) -> Result<Session, ApiError> {
        let compaction =
            read_as_compaction(&prompt, &PromptFrom::Person, self.available_claims(&*self.hub()?).as_ref());
        let refused = if prompt.spoken {
            has_the_conversation(&self.state.lock().interaction, device).err()
        } else if compaction.is_some() && self.unable_to_compact() == Some(Unable::NothingYet) {
            Some(Unable::NothingYet.error())
        } else {
            None
        };
        if let Some(refusal) = refused {
            // Queued or sent already under its ID, so this is a retry, which gets what the first one got.
            let (id, retried) = (self.id.clone(), client_msg_id.clone());
            if !self.hub()?.blocking(move |store| store.queued_or_sent(&id, &retried)).await? {
                return Err(refusal);
            }
        }
        let id = self.id.clone();
        let ((), queued) = self
            .queue_with(move |store| {
                let files = store.attachments(&id, &prompt.files)?;
                let prompt = prompt.with_files(files);
                let prompt = QueuedPrompt {
                    intent: Some(QueueIntent::PERSON),
                    client_msg_id,
                    prompt,
                    from: PromptFrom::Person,
                    compaction,
                };
                Ok(((), store.queue_prompt(&id, &prompt)?.queuing()))
            })
            .await?;
        queued.ok_or_else(|| ApiError::new(ErrorCode::Conflict, "that prompt has already been sent"))
    }

    pub(in super::super) async fn queue_compaction(
        &self,
        prompt: QueuedPrompt,
        if_one_is_queued: IfOneIsQueued,
    ) -> Result<Session, ApiError> {
        let id = self.id.clone();
        let ((), queued) = self
            .queue_with(move |store| {
                let queued = match if_one_is_queued {
                    IfOneIsQueued::QueueAnother => store.queue_prompt(&id, &prompt)?,
                    IfOneIsQueued::Leave => store.queue_unless_compacting(&id, &prompt)?,
                };
                Ok(((), queued.queuing()))
            })
            .await?;
        queued.ok_or_else(|| ApiError::new(ErrorCode::Conflict, "that compaction has already been asked for"))
    }

    /// `write` keeps it in the store with whatever else it writes, such as the answer to a proposal. Returns what
    /// `write` did, and the session as queuing left it, unless the prompt had been sent already.
    pub(crate) async fn queue_with<T: Send + 'static>(
        &self,
        write: impl FnOnce(&Store) -> Result<(T, Option<Queuing>), StoreError> + Send + 'static,
    ) -> Result<(T, Option<Session>), ApiError> {
        let hub = self.hub()?;
        let (written, queued) = {
            let _not_while_sending = self.queue_lock.lock().await;
            hub.committing(write).await?
        };
        let Some(Queuing { reading, noted_active, account }) = queued else { return Ok((written, None)) };
        // Queuing the person's prompt moved when they last did something in its workspace, if it changed the queue,
        // and maybe when its account was last used.
        let session = self.changed_queue(reading);
        if noted_active {
            hub.announce_workspace(&self.workspace_id).await;
        }
        if let Some(account) = account {
            hub.notify(HubNotice::Account(account));
        }
        // The turn may have ended while this was on its way.
        if self.ready_for_queue() {
            self.wake_queue();
        }
        Ok((written, Some(session)))
    }

    pub(crate) async fn change_queued(
        &self,
        client_msg_id: ClientMessageId,
        text: String,
        editor: PromptFrom,
    ) -> Result<Session, ApiError> {
        let hub = self.hub()?;
        let (id, claims) = (self.id.clone(), self.available_claims(&hub));
        let read = move |queued: &QueuedPrompt| read_as_compaction(&queued.prompt, &queued.from, claims.as_ref());
        let changed = {
            let _not_while_sending = self.queue_lock.lock().await;
            hub.committing(move |store| store.change_queued(&id, &client_msg_id, &text, editor, read)).await?
        };
        match changed {
            Changed::Done(reading) => Ok(self.changed_queue(*reading)),
            Changed::AlreadySent => Err(ApiError::new(ErrorCode::Conflict, "that prompt has already been sent")),
            Changed::NotQueued => Err(ApiError::new(ErrorCode::NotFound, "that prompt isn't queued")),
            Changed::WouldBeEmpty => Err(PromptProblem::Empty.into()),
            Changed::NotWritten => {
                Err(ApiError::new(ErrorCode::Conflict, "the hub wrote that prompt, so it can't be changed"))
            }
        }
    }

    pub(crate) async fn unqueue(&self, client_msg_id: ClientMessageId, by_agent: bool) -> Result<Session, ApiError> {
        let hub = self.hub()?;
        let id = self.id.clone();
        let Unqueued { reading, taken_back, told } = {
            let _not_while_sending = self.queue_lock.lock().await;
            hub.committing(move |store| store.remove_queued(&id, &client_msg_id, by_agent)).await?
        };
        if let Some(proposal) = taken_back {
            hub.notify(HubNotice::Proposal(proposal));
        }
        let session = self.changed_queue(reading);
        hub.after_judging(told).await;
        Ok(session)
    }

    pub(in super::super) fn ready_for_queue(&self) -> bool {
        self.state.lock().ready_for_queue()
    }

    /// It looks again whether the agent is ready when it gets there, so asking when it's no longer ready, or twice,
    /// does nothing.
    pub(in super::super) fn wake_queue(&self) {
        if let Err(e) = self.commands.try_send(Command::SendQueued) {
            warn!(name: "queue.unasked", session_id = %self.id, error = %e, "Couldn't ask for the queue to be sent");
        }
    }

    pub(in super::super) async fn send_queued(&self) {
        let Ok(hub) = self.hub() else { return };
        let to_deliver = {
            let _no_changes_meanwhile = self.queue_lock.lock().await;
            if !self.ready_for_queue() {
                return;
            }
            let id = self.id.clone();
            let mut next = match hub.blocking(move |store| store.first_queued(&id)).await {
                Ok(Some(next)) => next,
                Ok(None) => return,
                Err(e) => {
                    return error!(
                        name: "queue.unread",
                        session_id = %self.id,
                        error = %e,
                        "Couldn't read the queue"
                    );
                }
            };
            next.prompt.separate_turn = true;
            match self.send_from_queue(&hub, next, Sending::Automatic).await {
                Ok(to_deliver) => to_deliver,
                Err(_) if !self.ready_for_queue() => return,
                Err(e) => {
                    self.hold_the_queue().await;
                    self.record_or_log(
                        super::super::Origin::Hub,
                        EventBody::Notice {
                            level: protocol::event::NoticeLevel::Error,
                            message: e.message.clone(),
                            subagent: None,
                        },
                    )
                    .await;
                    return warn!(
                        name: "queue.prompt_unsent",
                        session_id = %self.id,
                        error = e.message,
                        "Couldn't send a queued prompt"
                    );
                }
            }
        };
        if let Some(seq) = to_deliver {
            self.hand_over_line(seq).await;
        }
    }

    /// Sends a queued prompt now, into the turn the agent is working on, which steers it, or as a new turn.
    /// Answers once the prompt is recorded.
    pub(in super::super) async fn send_queued_now(
        &self,
        client_msg_id: ClientMessageId,
        by_agent: bool,
        reply: oneshot::Sender<Result<Session, ApiError>>,
    ) {
        let hub = match self.hub() {
            Ok(hub) => hub,
            Err(e) => {
                let _ = reply.send(Err(e));
                return;
            }
        };
        let sent = {
            let _no_changes_meanwhile = self.queue_lock.lock().await;
            let (id, wanted) = (self.id.clone(), client_msg_id);
            match hub.blocking(move |store| store.queued_prompt(&id, &wanted)).await {
                Ok(Some(mut prompt)) => {
                    prompt.prompt.separate_turn = false;
                    let sending = if by_agent { Sending::Agent } else { Sending::Now };
                    self.send_from_queue(&hub, prompt, sending).await
                }
                Ok(None) if by_agent => Err(ApiError::new(ErrorCode::NotFound, "that prompt isn't queued")),
                // Sent already, or taken out.
                Ok(None) => Ok(None),
                Err(e) => Err(e),
            }
        };
        let to_deliver = match sent {
            Ok(to_deliver) => to_deliver,
            Err(e) => {
                let _ = reply.send(Err(e));
                return;
            }
        };
        let id = self.id.clone();
        let _ = reply.send(hub.blocking(move |store| store.get_session(&id)).await.map(|stored| stored.session));
        if let Some(seq) = to_deliver {
            self.hand_over_line(seq).await;
        }
    }

    /// The caller holds `queue_lock`, so a change can't land between reading the prompt and recording it, and be lost.
    /// Returns nothing if the prompt was recorded already. A compaction is refused while the agent is on a turn, and
    /// stays queued. One with nothing to compact, since the agent never opened a conversation, is taken out, so the
    /// queue goes on past it. A prompt goes as `sending` says.
    pub(super) async fn send_from_queue(
        &self,
        hub: &Arc<Hub>,
        prompt: QueuedPrompt,
        sending: Sending<'_>,
    ) -> Result<Option<Delivery>, ApiError> {
        let intent = prompt.intent();
        if intent.origin == QueueOrigin::Unknown
            || intent.delivery == QueueDelivery::Unknown
            || prompt.from == PromptFrom::Unknown
        {
            return Err(ApiError::new(ErrorCode::Unsupported, "this hub can't deliver that kind of prompt"));
        }
        let QueuedPrompt { client_msg_id, prompt, from, compaction, .. } = prompt;
        if let Some(compaction) = compaction {
            return match self.ask_to_compact(hub, Some(client_msg_id.clone()), &compaction, sending).await? {
                Asked::Recorded { seq, duplicate } => Ok((!duplicate).then_some(seq)),
                Asked::Unable(Unable::Busy) => Err(Unable::Busy.error()),
                Asked::Unable(Unable::NothingYet) => {
                    let id = self.id.clone();
                    let Unqueued { reading, .. } =
                        hub.blocking(move |store| store.unqueue_prompt(&id, &client_msg_id)).await?;
                    self.changed_queue(reading);
                    self.wake_queue();
                    Ok(None)
                }
            };
        }
        let (seq, prompt) = self.record_carrying(hub, Some(client_msg_id), prompt, from, sending).await?;
        Ok(prompt.map(|_| seq))
    }

    pub(super) fn changed_queue(&self, reading: Reading) -> Session {
        if reading.changed
            && let Ok(hub) = self.hub()
        {
            hub.notify(HubNotice::Session(reading.session.session.clone()));
        }
        reading.session.session
    }
}

impl LiveState {
    pub(in super::super) fn ready_for_queue(&self) -> bool {
        self.progress.approvals.is_empty() && self.progress.queue.ready(self.progress.status, !self.is_open())
    }
}
