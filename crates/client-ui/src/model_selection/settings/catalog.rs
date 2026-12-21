use std::sync::Arc;

use protocol::client::agent_catalog::Catalog;
use protocol::model::AgentKind;
use protocol::model_scale::ModelChoice;

use super::super::EmptyControl;
use super::super::choices::{Choices, Ready, Source, effort_name};

impl Choices {
    pub(super) fn for_settings(catalog: Arc<Catalog>) -> Self {
        let agents = catalog
            .all_models()
            .map(|(agent, models)| Source {
                kind: agent.kind,
                name: agent.name.clone(),
                ready: Some(Ready::Combined(Arc::new(models))),
                unavailable: None,
                retry: None,
            })
            .collect();
        Self { agents, catalog: Some(catalog), current: None, empty: EmptyControl::Choose }
    }

    pub(super) fn name(&self, agent: AgentKind) -> &str {
        self.source(agent).map_or(agent.as_str(), |s| &s.name)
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
