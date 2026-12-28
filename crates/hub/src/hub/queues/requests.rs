//! Every prompt waits in its chat's one queue. An answer here says that a change is saved, and nothing of delivery.

use std::sync::Arc;

use protocol::capability::Capabilities;
use protocol::client::{ApiError, ErrorCode};
use protocol::model::{AttachmentId, ClientDevice, ClientMessageId, Session, SessionId};
use protocol::prompt::{Prompt, PromptFrom};

use crate::hub::{Hub, new_id};
use crate::scheduling::{Submission, SubmitError, Timing};
use crate::session::{compaction, read_as_compaction};
use crate::store::Submitted;

impl Hub {
    pub(crate) async fn submit_prompt(
        self: &Arc<Self>,
        chat: SessionId,
        id: ClientMessageId,
        prompt: Prompt<AttachmentId>,
        timing: Timing,
        device: Option<&ClientDevice>,
    ) -> Result<Submitted, SubmitError> {
        prompt.check().map_err(ApiError::from)?;
        let (session, repeated) = (chat.clone(), id.clone());
        // Looking up what an agent offers can fail, and a retry has to get the first one's answer all the same.
        let before = self.blocking(move |store| store.submitted(&session, &repeated)).await?;
        if let Some(submitted) = before {
            return Ok(submitted);
        }
        let record = self.session_get(chat.clone()).await?;
        let from = PromptFrom::Person;
        let compaction = read_as_compaction(&prompt, &from, self.claims_of(&record));
        if compaction.is_none() {
            let choice = prompt.selection.as_deref();
            let choice =
                choice.ok_or_else(|| ApiError::new(ErrorCode::InvalidRequest, "choose a model before sending"))?;
            self.check_selection(&record, choice).await?;
        }
        let names_the_chat = compaction.is_none().then(|| prompt.clone());
        let submission =
            Submission { device: device.cloned(), compaction, ..Submission::new(id, prompt, from, timing) };
        let submitted = self.scheduled_session(&chat).await?.submit(submission).await?;
        if let Some(prompt) = names_the_chat.filter(|_| !submitted.again) {
            let (session, named) = (chat.clone(), prompt.files.clone());
            // It's saved whether or not its files can name it.
            let files = self.blocking(move |store| store.attachments(&session, &named)).await.unwrap_or_default();
            self.title_from_prompt(&chat, &record.workspace_id, &prompt.with_files(files)).await;
        }
        Ok(submitted)
    }

    pub(crate) async fn session_compact(
        self: &Arc<Self>,
        chat: SessionId,
        id: Option<ClientMessageId>,
        keeping: Option<String>,
    ) -> Result<(), ApiError> {
        let record = self.session_get(chat.clone()).await?;
        self.compacts(record.agent)?;
        // A second would compact what the first just did.
        if record.queued.iter().any(|queued| queued.compaction.is_some()) {
            return Ok(());
        }
        let compaction = compaction(keeping.as_deref(), self.claims_of(&record));
        let text = compaction.keeping.as_ref().map_or_else(|| "/compact".to_owned(), |k| format!("/compact {k}"));
        let id = id.unwrap_or_else(|| new_id().into());
        let asked = Submission::new(id, Prompt::new(text), PromptFrom::Person, Timing::Now);
        let submission = Submission { compaction: Some(compaction), ..asked };
        self.scheduled_session(&chat).await?.submit(submission).await?;
        Ok(())
    }

    pub(crate) async fn edit_queued(
        self: &Arc<Self>,
        chat: SessionId,
        id: ClientMessageId,
        text: String,
        editor: PromptFrom,
    ) -> Result<(), SubmitError> {
        self.scheduled_session(&chat).await?.edit(id, text, editor).await
    }

    pub(crate) async fn withdraw_queued(
        self: &Arc<Self>,
        chat: SessionId,
        id: ClientMessageId,
        by: PromptFrom,
    ) -> Result<(), SubmitError> {
        self.scheduled_session(&chat).await?.withdraw(id, by).await
    }

    pub(crate) async fn send_queued_now(
        self: &Arc<Self>,
        chat: SessionId,
        id: ClientMessageId,
    ) -> Result<(), SubmitError> {
        self.scheduled_session(&chat).await?.send_now(id).await
    }

    /// Its run's, or its kind's with none running.
    fn claims_of<'a>(&'a self, chat: &'a Session) -> Option<&'a Capabilities> {
        let running = chat.agent_capabilities.as_ref().map(|run| &*run.claims);
        running.or_else(|| self.agent(chat.agent).ok().map(|kind| &kind.capabilities))
    }
}
