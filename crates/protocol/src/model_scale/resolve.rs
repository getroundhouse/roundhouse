use super::{ModelChoice, ModelPreferences, ScaleLevelId};
use crate::capability::settings::ModelCatalog;
use crate::client::agent_catalog::{Catalog, DefaultLogin, Resolved};
use crate::model::{AgentKind, ProviderName};
use crate::prompt::ModelSelection;

impl ModelPreferences {
    /// Preview and selection use the same ordering. Delivery only validates the captured result.
    pub fn resolve<'a>(
        &self,
        id: ScaleLevelId,
        mut available: impl FnMut(AgentKind) -> Option<&'a ModelCatalog>,
    ) -> Option<ModelSelection> {
        self.level(id)?.choices.iter().find_map(|choice| self.select(choice, available(choice.agent)?))
    }

    pub fn select(&self, choice: &ModelChoice, catalog: &ModelCatalog) -> Option<ModelSelection> {
        let offer = catalog.offer(&choice.model)?;
        if !offer.takes_effort(&choice.effort) {
            return None;
        }
        let speed = offer.preferred_speed(self.usual_speed(choice.agent, &choice.model));
        Some(ModelSelection { agent: choice.agent, model: choice.model.clone(), effort: choice.effort.clone(), speed })
    }
}

impl Catalog {
    /// The current agent keeps its bound account. Each alternative would start with its own login.
    pub fn resolve_level(
        &self,
        id: ScaleLevelId,
        provider: &ProviderName,
        bound: Option<(AgentKind, &DefaultLogin)>,
        mut enabled: impl FnMut(AgentKind) -> bool,
    ) -> Option<ModelSelection> {
        self.preferences.as_ref()?.resolve(id, |agent| {
            if !enabled(agent) || !self.is_agent_available(agent, provider) {
                return None;
            }
            let resolved = match bound {
                Some((kind, login)) if kind == agent => self.for_login(agent, provider, login),
                _ => self.for_new_chat(agent, provider),
            };
            let Resolved::Ready { models, .. } = resolved else { return None };
            Some(models)
        })
    }
}
