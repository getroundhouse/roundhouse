use client_ui::Picked;
use gpui_kit::{AnyElement, Context};
use protocol::capability::settings::{Effort, ModelCatalog};
use protocol::client::agent_catalog::Resolved;
use protocol::levels::LevelId;
use protocol::model::{AgentDescription, AgentKind, ModelName, ProviderName};
use protocol::prompt::ModelSelection;

use super::NewWorkspaceDialog;

impl NewWorkspaceDialog {
    pub(super) fn effective_provider(&self) -> ProviderName {
        if let Some(provider) = &self.provider {
            return provider.clone();
        }
        let records = &self.offer.models.0;
        if let Some(project) = records.project(&self.project) {
            if let Ok(Some(list)) = self.providers.configurations(records)
                && let Some(default) = list.value.default_for(project)
            {
                return default.clone();
            }
            if let Some(default) = records.provider_configurations().default_for(project) {
                return default.clone();
            }
        }
        ProviderName::from(ProviderName::LOCAL)
    }

    /// Current resolved model catalog and whether it is dynamically discovered (refreshable), or `None` while loading,
    /// failed, or unavailable.
    pub(super) fn models(&self) -> Option<(ModelCatalog, bool)> {
        let kind = self.base_agent()?.kind;
        let catalog = self.model_lookup.catalog().ok()??;
        match catalog.for_new_chat(kind, &self.effective_provider()) {
            Resolved::Ready { models, entry, .. } => Some((models.clone(), entry.key.is_refreshable())),
            Resolved::Loading { .. }
            | Resolved::Failed { .. }
            | Resolved::Empty { .. }
            | Resolved::Unavailable { .. }
            | Resolved::Missing => None,
        }
    }

    pub(super) fn models_waiting(&self) -> bool {
        let Some(kind) = self.base_agent().map(|agent| agent.kind) else { return false };
        match self.model_lookup.catalog() {
            Ok(Some(catalog)) => match catalog.for_new_chat(kind, &self.effective_provider()) {
                Resolved::Ready { .. } => false,
                Resolved::Missing => catalog.agent(kind).is_some_and(|a| a.capabilities.settings.models.is_some()),
                Resolved::Loading { .. }
                | Resolved::Failed { .. }
                | Resolved::Empty { .. }
                | Resolved::Unavailable { .. } => true,
            },
            Ok(None) => false,
            Err(_) => true,
        }
    }

    pub(super) fn models_status(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let kind = self.base_agent()?.kind;
        self.model_lookup.status_for_new_chat(self.keeping.hub(), kind, &self.effective_provider(), cx)
    }

    pub(super) fn needs_selection_check(&self) -> bool {
        self.has_scale() || self.models().is_some_and(|(_, refreshable)| refreshable)
    }

    pub(super) fn base_agent(&self) -> Option<&AgentDescription> {
        match self.chosen_agent.or_else(|| self.starting_choice().map(|(_, choice)| choice.agent)) {
            Some(agent) => self.offer.agents.of(agent),
            None => self.offer.agents.new_chat(),
        }
    }

    fn has_scale(&self) -> bool {
        self.model_lookup.catalog().ok().flatten().is_some_and(|catalog| catalog.preferences.is_some())
    }

    pub(super) fn untouched(&self) -> bool {
        self.chosen_agent.is_none() && self.model.is_none() && self.effort.is_none()
    }

    fn starting_choice(&self) -> Option<(LevelId, ModelSelection)> {
        if !self.untouched() {
            return None;
        }
        let catalog = self.model_lookup.catalog().ok()??;
        let level = catalog.preferences.as_ref()?.start;
        let choice = catalog
            .resolve_level(level, &self.effective_provider(), None, |kind| self.offer.agents.of(kind).is_some())?;
        Some((level, choice))
    }

    pub(super) fn capture_selection(&mut self) {
        if !self.needs_selection_check() {
            return;
        }
        if let Some((level, choice)) = self.starting_choice() {
            self.level = Some(level);
            self.speed = Some(choice.speed);
            self.model = Some(choice.model);
            self.effort = Some(choice.effort);
            self.chosen_agent = Some(choice.agent);
            return;
        }
        (self.model, self.effort) = self.to_run();
        self.chosen_agent = self.base_agent().map(|agent| agent.kind);
        if self.speed.is_none()
            && let (Some(agent), Some(model)) = (self.chosen_agent, &self.model)
            && let Ok(Some(catalog)) = self.model_lookup.catalog()
            && let Some(prefs) = &catalog.preferences
            && let Resolved::Ready { models, .. } = catalog.for_new_chat(agent, &self.effective_provider())
            && let Some(offer) = models.offer(model)
        {
            self.speed = Some(offer.preferred_speed(prefs.usual_speed(agent, model)));
        }
    }

    pub(super) fn pick_agent(&mut self, agent: AgentKind, cx: &mut Context<Self>) {
        if self.offer.agents.of(agent).is_none() {
            return;
        }
        self.level = None;
        self.speed = None;
        self.chosen_agent = Some(agent);
        self.model = None;
        self.effort = None;
        self.plan(self.planning());
        self.keep(true, cx);
        cx.notify();
    }

    /// Either is `None` until it's picked or kept, while the catalog names no model to start with, which leaves it to
    /// the hub.
    pub(super) fn to_run(&self) -> (Option<ModelName>, Option<Effort>) {
        if let Some((_, choice)) = self.starting_choice() {
            return (Some(choice.model), Some(choice.effort));
        }
        let base = self.base_agent();
        let catalog = self.models().map(|(models, _)| models);
        let model = self.model.clone().or_else(|| base.and_then(|a| a.defaults(catalog.as_ref()).model));
        let effort = self
            .effort
            .clone()
            .or_else(|| catalog.as_ref().zip(model.as_ref()).map(|(c, m)| c.effort_for_choice(m, None)));
        (model, effort)
    }

    pub(super) fn selection_available(&self) -> bool {
        if self.untouched() && self.has_scale() {
            return self.starting_choice().is_some();
        }
        self.models().zip(self.shown()).is_some_and(|((models, _), (model, effort))| {
            models.offer(&model).is_some_and(|offer| {
                offer.takes_effort(&effort) && self.speed.as_ref().is_none_or(|speed| offer.offers_speed(speed))
            })
        })
    }

    pub(super) fn shown(&self) -> Option<(ModelName, Effort)> {
        let (model, effort) = self.to_run();
        Some((model?, effort?))
    }

    /// Closing the menu gives focus back to the prompt, so typing carries on there.
    pub(super) fn pick(&mut self, picked: Picked, cx: &mut Context<Self>) {
        let agent = self.base_agent().map(|agent| agent.kind);
        match picked {
            Picked::Model(model) => {
                let (_, previous) = self.to_run();
                self.effort = self.models().map(|(models, _)| models.effort_for_choice(&model, previous.as_ref()));
                self.model = Some(model);
            }
            Picked::Effort(effort) => {
                self.model = self.to_run().0;
                self.effort = Some(effort);
            }
        }
        self.chosen_agent = agent;
        self.level = None;
        self.speed = None;
        self.keep(true, cx);
        cx.notify();
    }
}
