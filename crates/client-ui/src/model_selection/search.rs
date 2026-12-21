use protocol::capability::settings::{Effort, ModelCatalog, ModelOffer};
use protocol::model::{AgentKind, ModelName};
use protocol::prompt::ModelSelection;

use super::choices::{Choices, Source};

pub(super) struct Match<'a> {
    pub source: &'a Source,
    pub models: &'a ModelCatalog,
    pub offer: &'a ModelOffer,
    pub model: &'a ModelName,
    pub effort: Option<Effort>,
}

impl Match<'_> {
    pub(super) fn matches(&self, selection: &ModelSelection) -> bool {
        self.source.kind == selection.agent && *self.model == selection.model
    }

    pub(super) fn preview(&self, choices: &Choices) -> ModelSelection {
        let agent = self.source.kind;
        let current = choices.current.as_ref();
        let existing = current.filter(|s| self.matches(s));
        let at_level = current.and_then(|s| choices.level_index(s)).and_then(|index| {
            choices.levels()[index]
                .choices
                .iter()
                .find(|c| c.agent == agent && c.model == *self.model && self.offer.takes_effort(&c.effort))
        });
        let previous = existing.map(|s| &s.effort).or_else(|| at_level.map(|c| &c.effort));
        let effort = self.effort.clone().unwrap_or_else(|| self.models.effort_for_choice(self.model, previous));
        let preferred = existing.map_or_else(|| choices.usual(agent, self.model), |s| &s.speed);
        ModelSelection { agent, model: self.model.clone(), effort, speed: self.offer.preferred_speed(preferred) }
    }
}

impl Choices {
    pub(super) fn search(&self, query: &str, filter: Option<AgentKind>) -> Vec<Match<'_>> {
        let lower = query.to_lowercase();
        let terms: Vec<_> = lower.split_whitespace().collect();
        let mut matches = Vec::new();
        for source in self.agents.iter().filter(|s| filter.is_none_or(|kind| kind == s.kind)) {
            let Some(models) = self.models(source.kind) else { continue };
            for (model, offer) in models.selectors() {
                let mut row = Match { source, models, offer, model, effort: None };
                if row.includes(&terms) {
                    matches.push(row);
                }
            }
        }
        if !terms.is_empty() {
            matches.sort_by_cached_key(|row| {
                let name = row.offer.label_for(row.model).to_lowercase();
                let full_name = name.split_whitespace().all(|word| terms.contains(&word));
                let id = row.model.as_str().to_lowercase();
                let current = self.current.as_ref().is_some_and(|s| row.matches(s));
                (!full_name, !terms.contains(&id.as_str()), !current)
            });
        }
        matches
    }
}

impl Match<'_> {
    /// Only words left over after matching the model and agent need to describe a single effort.
    fn includes(&mut self, terms: &[&str]) -> bool {
        let name = self.offer.label_for(self.model);
        let title = format!("{} {} {} {}", self.source.name, self.source.kind.as_str(), name, self.model.as_str())
            .to_lowercase();
        let remaining: Vec<_> = terms.iter().copied().filter(|word| !title.contains(word)).collect();
        if remaining.is_empty() {
            return self.offer.efforts.is_empty() || self.offer.efforts.iter().any(|e| e.id().as_str().is_some());
        }
        let mut best = None;
        for e in &self.offer.efforts {
            let (Some(id), Some(label)) = (e.id().as_str(), e.label()) else { continue };
            let label = label.to_lowercase();
            if remaining.iter().all(|term| id.contains(term) || label.contains(term)) {
                let exact = remaining.contains(&id) || label == remaining.join(" ");
                if exact || best.is_none() {
                    best = Some(e.id().clone());
                }
                if exact {
                    break;
                }
            }
        }
        self.effort = best;
        self.effort.is_some()
    }
}
