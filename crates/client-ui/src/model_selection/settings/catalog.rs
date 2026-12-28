use std::sync::Arc;

use protocol::client::agent_catalog::Catalog;
use protocol::model::AgentKind;
use protocol::model_scale::{ModelChoice, ScaleLevel};

use super::super::EmptyControl;
use super::super::choices::{Choices, Ready, Source, effort_name};

impl Choices {
    pub(super) fn for_settings(catalog: Arc<Catalog>) -> Self {
        let agents: Vec<_> = catalog
            .all_models()
            .map(|(agent, models)| Source {
                kind: agent.kind,
                name: agent.name.clone(),
                ready: Some(Ready::Combined(Arc::new(models))),
                unavailable: None,
                retry: None,
            })
            .collect();
        let empty = if catalog.is_checking_agents_anywhere() {
            EmptyControl::Loading
        } else if agents.is_empty() {
            EmptyControl::NoAgents
        } else {
            EmptyControl::Choose
        };
        Self { agents, catalog: Some(catalog), current: None, empty }
    }

    /// Where the choices of connected agents are in the level. The rest keep their places in the saved order and show
    /// once their agent is connected, as in the pickers.
    pub(super) fn shown(&self, level: &ScaleLevel) -> impl Iterator<Item = usize> {
        (0..level.choices.len()).filter(|&i| self.source(level.choices[i].agent).is_some())
    }

    pub(super) fn default_at<'a>(&self, level: &'a ScaleLevel) -> Option<&'a ModelChoice> {
        self.shown(level).next().map(|i| &level.choices[i])
    }

    pub(super) fn default_title(&self, level: &ScaleLevel) -> String {
        self.default_at(level).map_or_else(|| "No model".to_owned(), |c| self.title(c))
    }

    pub(super) fn name(&self, agent: AgentKind) -> &str {
        self.catalog
            .as_deref()
            .and_then(|catalog| catalog.agent(agent))
            .map(|a| a.name.as_str())
            .or_else(|| self.source(agent).map(|s| s.name.as_str()))
            .unwrap_or_else(|| agent.as_str())
    }

    pub(super) fn model(&self, choice: &ModelChoice) -> String {
        crate::model_label(&choice.model, self.models(choice.agent))
    }

    pub(super) fn effort(&self, choice: &ModelChoice) -> Option<String> {
        let offer = self.models(choice.agent).and_then(|m| m.offer(&choice.model));
        effort_name(&choice.effort, offer)
    }

    pub(super) fn title(&self, choice: &ModelChoice) -> String {
        let mut title = self.model(choice);
        if let Some(effort) = self.effort(choice) {
            title.push(' ');
            title.push_str(&effort);
        }
        title
    }
}
