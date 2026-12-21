use std::sync::Arc;

use protocol::capability::settings::{Effort, ModelCatalog, ModelOffer, Speed};
use protocol::client::agent_catalog::{Catalog, Resolved};
use protocol::model::{AgentKind, ModelListKey, ModelName, ProviderName, Session};
use protocol::model_scale::{ModelChoice, ModelPreferences, ScaleLevel, ScaleLevelId};
use protocol::prompt::ModelSelection;

/// A manual alternative can light a number without following future changes to its default.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Pick {
    pub selection: ModelSelection,
    pub level_id: Option<ScaleLevelId>,
}

#[derive(Clone, PartialEq, Eq)]
pub struct Choices {
    pub(super) agents: Vec<Source>,
    catalog: Option<Arc<Catalog>>,
    pub(super) current: Option<ModelSelection>,
}

#[derive(Clone, PartialEq, Eq)]
pub(super) struct Source {
    pub kind: AgentKind,
    pub name: String,
    ready: Option<ModelListKey>,
    pub unavailable: Option<String>,
    pub retry: Option<ModelListKey>,
}

impl Choices {
    pub fn waiting(current: Option<ModelSelection>) -> Self {
        Self { agents: vec![], catalog: None, current }
    }

    pub fn new(
        catalog: Arc<Catalog>,
        provider: &ProviderName,
        session: Option<&Session>,
        current: Option<ModelSelection>,
        enabled: impl Fn(AgentKind) -> bool,
    ) -> Self {
        let agents = catalog
            .agents
            .iter()
            .filter(|a| a.kind != AgentKind::Unknown)
            .map(|a| {
                let kind = a.kind;
                let resolved = match session {
                    Some(chat) if chat.agent == kind => catalog.for_session(chat, provider),
                    _ => catalog.for_new_chat(kind, provider),
                };
                let mut source = Source { kind, name: a.name.clone(), ready: None, unavailable: None, retry: None };
                let allowed = enabled(kind);
                if let Resolved::Failed { entry, .. } | Resolved::Empty { entry, .. } = resolved
                    && allowed
                    && entry.key.is_refreshable()
                {
                    source.retry = Some(entry.key.clone());
                }
                source.unavailable = match resolved {
                    _ if !allowed => Some(format!("{} is unavailable.", a.name)),
                    Resolved::Ready { entry, .. } => {
                        source.ready = Some(entry.key.clone());
                        None
                    }
                    Resolved::Loading { .. } => Some("Loading models…".into()),
                    Resolved::Failed { message, .. } => Some(message.to_owned()),
                    Resolved::Unavailable { reason, .. } => Some(reason.to_owned()),
                    Resolved::Empty { .. } | Resolved::Missing => Some("No models available".into()),
                };
                source
            })
            .collect();
        Self { agents, catalog: Some(catalog), current }
    }

    pub(super) fn source(&self, kind: AgentKind) -> Option<&Source> {
        self.agents.iter().find(|a| a.kind == kind)
    }

    // The composer redraws as the agent streams. Keep the shared snapshot and look up the
    // selected login’s offer in it, so each frame needn’t copy every model.
    pub(super) fn models(&self, kind: AgentKind) -> Option<&ModelCatalog> {
        let key = self.source(kind)?.ready.as_ref()?;
        self.catalog.as_ref()?.entry(key)?.choices.catalog()
    }

    fn preferences(&self) -> Option<&ModelPreferences> {
        self.catalog.as_ref()?.preferences.as_ref()
    }

    pub(super) fn levels(&self) -> &[ScaleLevel] {
        self.preferences().map_or(&[], |p| &p.levels)
    }

    pub(super) fn level_index(&self, selection: &ModelSelection) -> Option<usize> {
        self.levels().iter().position(|level| level.choices.iter().any(|c| c.matches(selection)))
    }

    pub fn at(&self, level_index: usize) -> Option<Pick> {
        let level_id = self.levels().get(level_index)?.id;
        let selection = self.preferences()?.resolve(level_id, |agent| self.models(agent))?;
        Some(Pick { selection, level_id: Some(level_id) })
    }

    pub(super) fn alternative(&self, level_index: usize, choice: &ModelChoice) -> Option<Pick> {
        let selection = self.preferences()?.select(choice, self.models(choice.agent)?)?;
        let level_id = self.at(level_index).filter(|p| p.selection == selection).and_then(|p| p.level_id);
        Some(Pick { selection, level_id })
    }

    pub(super) fn usual(&self, agent: AgentKind, model: &ModelName) -> &Speed {
        self.preferences().map_or(&Speed::Standard, |p| p.usual_speed(agent, model))
    }

    pub(super) fn label(&self, selection: &ModelSelection) -> SelectionLabel {
        let offer = self.models(selection.agent).and_then(|m| m.offer(&selection.model));
        let name = short_name(&selection.model, offer);
        SelectionLabel::from_offer(selection, offer, self.preferences(), name)
    }
}

pub struct SelectionLabel {
    pub number: Option<usize>,
    pub model: String,
    pub effort: Option<String>,
    pub speed: Option<String>,
}

impl SelectionLabel {
    pub fn new(selection: &ModelSelection, models: Option<&ModelCatalog>, prefs: Option<&ModelPreferences>) -> Self {
        let offer = models.and_then(|m| m.offer(&selection.model));
        Self::from_offer(selection, offer, prefs, model_name(&selection.model, offer))
    }

    fn from_offer(
        selection: &ModelSelection,
        offer: Option<&ModelOffer>,
        prefs: Option<&ModelPreferences>,
        model: String,
    ) -> Self {
        Self {
            number: prefs
                .and_then(|p| p.levels.iter().position(|l| l.choices.iter().any(|c| c.matches(selection))))
                .map(|i| i + 1),
            model,
            effort: effort_name(&selection.effort, offer),
            speed: (!selection.speed.is_standard()).then(|| speed_name(&selection.speed, offer)),
        }
    }
}

pub(super) fn model_name(id: &ModelName, offer: Option<&ModelOffer>) -> String {
    let mut name = short_name(id, offer);
    if follows_agent(id, offer) {
        name.push_str(" · Default version");
    }
    name
}

pub(super) fn follows_agent(id: &ModelName, offer: Option<&ModelOffer>) -> bool {
    offer.is_some_and(|o| o.model == *id && o.resolved_model.is_some())
}

pub(super) fn short_name(id: &ModelName, offer: Option<&ModelOffer>) -> String {
    let Some(o) = offer else { return id.as_str().to_owned() };
    if o.model != *id && o.label.eq_ignore_ascii_case(o.model.as_str()) {
        return id.as_str().to_owned();
    }
    o.label.clone()
}

pub(super) fn effort_name(effort: &Effort, offer: Option<&ModelOffer>) -> Option<String> {
    offer
        .and_then(|o| o.efforts.iter().find(|e| e.id() == effort)?.label())
        .or_else(|| effort.label())
        .map(str::to_owned)
}

pub(super) fn speed_name(speed: &Speed, offer: Option<&ModelOffer>) -> String {
    if let Some(tier) = offer.and_then(|o| o.speed_info.as_ref()).and_then(|s| s.labels.iter().find(|t| t.id == *speed))
    {
        return tier.name.clone();
    }
    match speed {
        Speed::Fast => "Fast",
        Speed::Flex => "Flex",
        Speed::Standard => "Standard",
        Speed::Named(_) | Speed::Unknown => speed.id().unwrap_or("Unknown"),
    }
    .to_owned()
}
