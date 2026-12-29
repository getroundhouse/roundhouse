use client_ui::model_selection::{Choices, Pick, Picker, Target};
use gpui_kit::{AnyElement, App, Context, Entity};
use protocol::capability::settings::{Effort, ModelCatalog};
use protocol::client::agent_catalog::Resolved;
use protocol::model::{AgentDescription, ModelName, ProviderName};
use protocol::model_scale::ScaleLevelId;
use protocol::prompt::ModelSelection;

use super::NewWorkspacePane;
use crate::composing::ModelHost;

impl NewWorkspacePane {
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
        let provider = self.effective_provider();
        if !catalog.is_agent_available(kind, &provider) {
            return None;
        }
        match catalog.for_new_chat(kind, &provider) {
            Resolved::Ready { models, entry, .. } => Some((models.clone(), entry.key.is_refreshable())),
            Resolved::Loading { .. }
            | Resolved::Failed { .. }
            | Resolved::Empty { .. }
            | Resolved::Unavailable { .. }
            | Resolved::Missing => None,
        }
    }

    pub(super) fn has_available_agents(&self) -> bool {
        let provider = self.effective_provider();
        self.model_lookup.catalog().ok().flatten().is_none_or(|c| !c.available_agents(&provider).is_empty())
    }

    pub(super) fn models_waiting(&self) -> bool {
        let provider = self.effective_provider();
        match self.model_lookup.catalog() {
            Ok(Some(catalog)) => {
                if catalog.is_checking_agents(&provider) {
                    return true;
                }
                let Some(kind) = self.base_agent().map(|agent| agent.kind) else { return false };
                if !catalog.is_agent_available(kind, &provider) {
                    return false;
                }
                match catalog.for_new_chat(kind, &provider) {
                    Resolved::Ready { .. } => false,
                    Resolved::Missing => catalog.agent(kind).is_some_and(|a| a.capabilities.settings.models.is_some()),
                    Resolved::Loading { .. }
                    | Resolved::Failed { .. }
                    | Resolved::Empty { .. }
                    | Resolved::Unavailable { .. } => true,
                }
            }
            Ok(None) => false,
            Err(_) => true,
        }
    }

    pub(super) fn models_status(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let kind = self.base_agent()?.kind;
        let provider = self.effective_provider();
        if !self.model_lookup.is_agent_available(kind, &provider) {
            return None;
        }
        self.model_lookup.status_for_new_chat(self.keeping.hub(), kind, &provider, cx)
    }

    pub(super) fn needs_selection_check(&self) -> bool {
        self.has_scale()
            || self.models().is_some_and(|(_, refreshable)| refreshable)
            || self
                .chosen_agent
                .is_some_and(|agent| !self.model_lookup.is_agent_available(agent, &self.effective_provider()))
    }

    pub(super) fn base_agent(&self) -> Option<&AgentDescription> {
        if let Some(agent) = self.chosen_agent.or_else(|| self.starting_choice().map(|(_, choice)| choice.agent)) {
            return self.offer.agents.of(agent);
        }
        if let Ok(Some(catalog)) = self.model_lookup.catalog() {
            let provider = self.effective_provider();
            return catalog.available_agents(&provider).into_iter().next().and_then(|a| self.offer.agents.of(a.kind));
        }
        self.offer.agents.new_chat()
    }

    fn has_scale(&self) -> bool {
        self.model_lookup.catalog().ok().flatten().is_some_and(|catalog| catalog.preferences.is_some())
    }

    pub(super) fn untouched(&self) -> bool {
        self.chosen_agent.is_none() && self.model.is_none() && self.effort.is_none()
    }

    pub(super) fn clear_model(&mut self) {
        self.chosen_agent = None;
        self.model = None;
        self.effort = None;
        self.level_id = None;
        self.speed = None;
    }

    fn starting_choice(&self) -> Option<(ScaleLevelId, ModelSelection)> {
        if !self.untouched() {
            return None;
        }
        let catalog = self.model_lookup.catalog().ok()??;
        let level_id = catalog.preferences.as_ref()?.start_level_id;
        let choice = catalog
            .resolve_level(level_id, &self.effective_provider(), None, |kind| self.offer.agents.of(kind).is_some())?;
        Some((level_id, choice))
    }

    pub(super) fn capture_selection(&mut self) {
        if !self.needs_selection_check() {
            return;
        }
        if let Some((level_id, choice)) = self.starting_choice() {
            self.level_id = Some(level_id);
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

    fn displayed(&self) -> Option<ModelSelection> {
        if self.untouched() && self.has_scale() {
            return self.starting_choice().map(|(_, s)| s);
        }
        let (model, effort) = self.shown()?;
        Some(ModelSelection {
            agent: self.base_agent()?.kind,
            model,
            effort,
            speed: self.speed.clone().unwrap_or_default(),
        })
    }
}

impl ModelHost for NewWorkspacePane {
    fn model_target(&self) -> Target {
        if self.opening.is_some() { Target::Chat } else { Target::Workspace }
    }

    fn can_choose_model(&self) -> bool {
        self.opening.is_none()
    }

    fn picker(&self) -> Option<&Entity<Picker>> {
        self.model_picker.as_ref()
    }

    fn set_picker(&mut self, picker: Option<Entity<Picker>>) {
        self.model_picker = picker;
    }

    fn field(&self) -> &client_ui::MessageEditor {
        &self.prompt
    }

    fn models_hub(&self) -> &client_core::Hub {
        self.keeping.hub()
    }

    fn manage(&self, level: Option<ScaleLevelId>, cx: &mut Context<Self>) {
        cx.emit(super::StartEvent::ManageModels(self.effective_provider(), level));
    }

    fn choices(&self, _: &App) -> Choices {
        let current = self.displayed();
        let Ok(Some(catalog)) = self.model_lookup.catalog() else { return Choices::waiting(current) };
        Choices::new(catalog, &self.effective_provider(), None, current, |a| self.offer.agents.of(a).is_some())
    }

    fn reset_model(&mut self, cx: &mut Context<Self>) {
        if self.untouched() || !self.can_choose_model() {
            return;
        }
        self.clear_model();
        self.plan(self.planning());
        self.keep(true, cx);
        cx.notify();
    }

    fn apply(&mut self, pick: Pick, cx: &mut Context<Self>) {
        let selected = pick.selection;
        self.level_id = pick.level_id;
        self.speed = Some(selected.speed);
        self.chosen_agent = Some(selected.agent);
        self.model = Some(selected.model);
        self.effort = Some(selected.effort);
        self.plan(self.planning());
        self.keep(true, cx);
    }
}
