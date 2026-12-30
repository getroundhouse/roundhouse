use std::sync::Arc;

use protocol::capability::settings::{Effort, ModelCatalog, ModelOffer, Speed};
use protocol::client::agent_catalog::{Catalog, Resolved};
use protocol::client::chat_controls::ChatControlState;
use protocol::model::{AgentKind, ModelListKey, ModelName, ProviderName};
use protocol::model_scale::{ModelChoice, ModelPreferences, ScaleLevel, ScaleLevelId};
use protocol::prompt::ModelSelection;

use super::EmptyControl;

/// A manual alternative can light a number without following future changes to its default.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Pick {
    pub selection: ModelSelection,
    pub level_id: Option<ScaleLevelId>,
}

#[derive(Clone, PartialEq, Eq)]
pub struct Choices {
    pub(super) agents: Vec<Source>,
    pub(super) catalog: Option<Arc<Catalog>>,
    pub(super) current: Option<ModelSelection>,
    pub(super) empty: EmptyControl,
}

#[derive(Clone, PartialEq, Eq)]
pub(super) struct Source {
    pub kind: AgentKind,
    pub name: String,
    pub(super) ready: Option<Ready>,
    pub unavailable: Option<String>,
    pub retry: Option<ModelListKey>,
}

#[derive(Clone, PartialEq, Eq)]
pub(super) enum Ready {
    Entry(ModelListKey),
    Combined(Arc<ModelCatalog>),
}

impl Choices {
    pub fn waiting(current: Option<ModelSelection>) -> Self {
        Self { agents: vec![], catalog: None, current, empty: EmptyControl::Choose }
    }

    pub fn for_chat(
        catalog: Arc<Catalog>,
        provider: &ProviderName,
        chat: &ChatControlState,
        records: &client_core::records::Snapshot,
    ) -> Self {
        Self::new(catalog, provider, Some(chat), Some(chat.composer_selection()), |kind| {
            records
                .agents()
                .of(kind)
                .is_some_and(|a| kind == chat.agent.selection.agent || a.capabilities.conversation.handoff.is_some())
        })
    }

    pub fn new(
        catalog: Arc<Catalog>,
        provider: &ProviderName,
        chat: Option<&ChatControlState>,
        current: Option<ModelSelection>,
        enabled: impl Fn(AgentKind) -> bool,
    ) -> Self {
        let agents: Vec<_> = catalog
            .available_agents(provider)
            .into_iter()
            .map(|a| {
                let kind = a.kind;
                let resolved = match chat {
                    Some(chat) if chat.agent.selection.agent == kind => catalog.for_chat(chat, provider),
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
                        source.ready = Some(Ready::Entry(entry.key.clone()));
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
        let empty = if catalog.is_checking_agents(provider) {
            EmptyControl::Loading
        } else if agents.is_empty() {
            EmptyControl::NoAgents
        } else {
            EmptyControl::Choose
        };
        Self { agents, catalog: Some(catalog), current, empty }
    }

    pub fn empty_state(&self) -> EmptyControl {
        self.empty
    }

    pub(super) fn source(&self, kind: AgentKind) -> Option<&Source> {
        self.agents.iter().find(|a| a.kind == kind)
    }

    // The composer redraws as the agent streams. Keep the shared snapshot and look up the
    // selected login’s offer in it, so each frame needn’t copy every model.
    pub(super) fn models(&self, kind: AgentKind) -> Option<&ModelCatalog> {
        match self.source(kind)?.ready.as_ref()? {
            Ready::Entry(key) => self.catalog.as_ref()?.entry(key)?.choices.catalog(),
            Ready::Combined(models) => Some(models),
        }
    }

    pub(super) fn preferences(&self) -> Option<&ModelPreferences> {
        self.catalog.as_ref()?.preferences.as_ref()
    }

    pub(super) fn levels(&self) -> &[ScaleLevel] {
        self.preferences().map_or(&[], |p| &p.levels)
    }

    pub(super) fn level_choices(&self, level_index: usize) -> Vec<&ModelChoice> {
        self.levels()
            .get(level_index)
            .map_or_default(|level| level.choices.iter().filter(|c| self.source(c.agent).is_some()).collect())
    }

    pub(super) fn visible_levels(&self) -> Vec<usize> {
        (0..self.levels().len()).filter(|&index| !self.level_choices(index).is_empty()).collect()
    }

    pub(super) fn has_visible_levels(&self) -> bool {
        (0..self.levels().len()).any(|index| !self.level_choices(index).is_empty())
    }

    pub(super) fn level_index(&self, selection: &ModelSelection) -> Option<usize> {
        self.levels()
            .iter()
            .position(|level| level.choices.iter().any(|c| self.source(c.agent).is_some() && c.matches(selection)))
    }

    pub fn at(&self, level_index: usize) -> Option<Pick> {
        let level_id = self.levels().get(level_index)?.id;
        let selection = self.preferences()?.resolve(level_id, |agent| self.models(agent))?;
        Some(Pick { selection, level_id: Some(level_id) })
    }

    /// From outside the scale, Right starts at the lowest available level and Left at the highest.
    pub fn level_pick(&self, action: &super::ChooseModel) -> Option<Pick> {
        use super::ChooseModel;
        let at = self.current.as_ref().and_then(|s| self.level_index(s));
        let end = self.levels().len();
        match action {
            ChooseModel::At(i) => self.at(*i),
            ChooseModel::Higher => (at.map_or(0, |i| i + 1)..end).find_map(|i| self.at(i)),
            ChooseModel::Lower => (0..at.unwrap_or(end)).rev().find_map(|i| self.at(i)),
            ChooseModel::Search => None,
        }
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
        SelectionLabel::new(selection, self.models(selection.agent), self.preferences())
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
        Self {
            number: prefs
                .and_then(|p| p.levels.iter().position(|l| l.choices.iter().any(|c| c.matches(selection))))
                .map(|i| i + 1),
            model: crate::model_label(&selection.model, models),
            effort: effort_name(&selection.effort, offer),
            speed: (!selection.speed.is_standard()).then(|| speed_name(&selection.speed, offer)),
        }
    }
}

pub(super) fn model_tip(id: &ModelName, models: &ModelCatalog, agent: &str, switching: Option<&str>) -> Option<String> {
    let Some(current) = models.resolved_label(id) else {
        return switching.map(str::to_owned);
    };
    let mut tip = format!("Currently {current}. Follows the version configured in {agent}.");
    if let Some(note) = switching {
        tip.push(' ');
        tip.push_str(note);
    }
    Some(tip)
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
