use protocol::capability::Control;
use protocol::capability::settings::Settings;
use protocol::client::{ApiError, ErrorCode};
use protocol::event::EventBody;
use protocol::model::{Session, Title};
use protocol::worker::Delivery;

use super::LiveSession;
use super::controls::Askable;
use crate::hub::{Hub, ModelContext};
use crate::store::operations::Operation;

impl LiveSession {
    /// Saved only once a running agent has agreed, so what's shown is never ahead of what's true. With none running, a
    /// change of mode goes in the log here, so the log says when every change was made. *Unconfirmed:* that the hub
    /// records it.
    ///
    /// Refused unless the chat's kind takes the settings the change leaves it with, so this is the only check a change
    /// needs. They're judged under the lock that keeps changes in order.
    pub(crate) async fn configure(&self, mut change: Settings, title: Option<Title>) -> Result<Session, ApiError> {
        let _slot = self.reserve()?;
        let hub = self.hub()?;
        // Before the lock, which a launch takes, since the agent may be asked what it offers, which can take a while.
        let kind = self.agent();
        let discovered = if hub.agent_offer(kind)?.discovers_models()
            && (change.model.is_some() || change.effort.is_some() || change.speed.is_some())
        {
            Some(hub.agent_for(kind, ModelContext::Session(self.id.clone())).await?)
        } else {
            None
        };
        let _one_at_a_time = self.configuring.lock().await;
        if self.agent() != kind {
            return Err(ApiError::new(ErrorCode::Conflict, "the agent changed while choosing settings"));
        }
        if (change.model.is_some() || change.effort.is_some() || change.speed.is_some())
            && self.state.lock().progress.queue.idle_is_stale()
        {
            return Err(ApiError::new(ErrorCode::Conflict, "wait for the agent to take the pending prompt"));
        }
        let current = self.state.lock().execution.settings.clone();
        current.validate_change(&hub, kind, &mut change, discovered)?;
        let mut agent_took_it = false;
        let mut operation = Operation::current();
        if let Some(link) = hub.existing_worker(&self.workspace_id)
            && let Askable::Claimed(claims) = self.askable()?
        {
            let request = self.checked_control(Control::Change(change.clone()), &claims)?;
            if let Some(op) = operation {
                operation = Some(op.begin_control(&hub).await?);
            }
            agent_took_it = link.call(request).await? == Delivery::Delivered;
        }
        let was = self.state.lock().execution.settings.clone();
        // Confirm a live change in the same transaction that saves it. An idle edit needs just that transaction.
        Operation::resume(operation, async {
            match change.mode.filter(|mode| *mode != was.mode && !agent_took_it) {
                Some(mode) => {
                    self.record_settings(EventBody::AgentMode { mode, from: None }, change.clone(), title).await
                }
                None => self.keep_settings(&hub, change.clone(), title).await,
            }
        })
        .await?;
        // Another model's cache doesn't hold the conversation, so the next request finds nothing cached.
        if change.model.is_some_and(|model| model != was.model) {
            self.forget_cache().await;
        }
        self.announce(&hub).await
    }

    /// Where no event says they changed.
    async fn keep_settings(&self, hub: &Hub, change: Settings, title: Option<Title>) -> Result<(), ApiError> {
        let (id, saved) = (self.id.clone(), change.clone());
        hub.committing(move |store| store.set_session_settings(&id, &saved, title.as_ref())).await?;
        let mut state = self.state.lock();
        state.execution.settings = state.execution.settings.clone().changed(&change);
        Ok(())
    }
}

impl super::ChatSettings {
    fn validate_change(
        self,
        hub: &Hub,
        kind: protocol::model::AgentKind,
        change: &mut Settings,
        discovered: Option<(protocol::model::AgentDescription, protocol::capability::settings::ModelCatalog)>,
    ) -> Result<(), ApiError> {
        if change.model.as_ref().is_some_and(|model| *model != self.model)
            && !self.speed.is_standard()
            && change.speed.is_none()
        {
            change.speed = Some(protocol::capability::settings::Speed::Standard);
        }
        match discovered {
            Some((description, catalog)) => {
                // Whoever asks, so a model the agent stopped offering can't be chosen as a full ID instead.
                if let Some(model) = &change.model
                    && catalog.offer(model).is_none()
                {
                    return Err(ApiError::new(ErrorCode::InvalidRequest, "the agent doesn't offer that model here"));
                }
                if let Some(model) = &change.model
                    && change.effort.is_none()
                {
                    change.effort = Some(catalog.effort_for_choice(model, Some(&self.effort)));
                }
                description
                    .takes(Some(&catalog), &self.changed(change).settings())
                    .map_err(|e| ApiError::new(ErrorCode::InvalidRequest, e.to_string()))?;
            }
            None => hub.offered(kind, &self.changed(change).settings())?,
        }
        Ok(())
    }
}
