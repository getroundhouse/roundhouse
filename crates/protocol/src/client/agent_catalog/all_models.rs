use super::Catalog;
use crate::capability::settings::{EffortOffer, ModelCatalog, ModelOffer, SpeedInfo};
use crate::model::{AgentDescription, AgentKind, ModelName};

impl Catalog {
    /// Each configured agent in catalog order, with the choices seen across its machines and logins.
    /// Use `for_new_chat` or `for_session` to check what can run at a particular destination.
    pub fn all_models(&self) -> impl Iterator<Item = (&AgentDescription, ModelCatalog)> {
        self.agents
            .iter()
            .filter(|agent| agent.kind != AgentKind::Unknown && self.is_agent_available_anywhere(agent.kind))
            .map(|agent| {
                let mut models = ModelCatalog::default();
                let offers = self
                    .entries
                    .iter()
                    .filter(|entry| entry.key.agent() == agent.kind)
                    .filter_map(|entry| entry.choices.catalog())
                    .flat_map(ModelCatalog::selectors);
                for (id, offer) in offers {
                    merge(&mut models, id, offer);
                }
                (agent, models)
            })
    }
}

fn merge(models: &mut ModelCatalog, id: &ModelName, offer: &ModelOffer) {
    // An alias can point to different versions on different logins. Each pin gets its own row.
    let Some(row) = models.offered.iter_mut().find(|o| o.model == *id) else {
        models.offered.push(ModelOffer {
            model: id.clone(),
            label: offer.label_for(id),
            resolved_model: None,
            ..offer.clone()
        });
        return;
    };
    add_missing(&mut row.efforts, &offer.efforts, EffortOffer::id);
    add_missing(&mut row.speeds, &offer.speeds, |speed| speed);
    if let Some(info) = &offer.speed_info {
        let merged = row.speed_info.get_or_insert_with(|| SpeedInfo { labels: vec![], order: vec![] });
        add_missing(&mut merged.labels, &info.labels, |tier| &tier.id);
        add_missing(&mut merged.order, &info.order, |speed| speed);
    }
}

fn add_missing<T: Clone, K: Eq>(rows: &mut Vec<T>, other: &[T], id: impl Fn(&T) -> &K) {
    for item in other {
        if !rows.iter().any(|seen| id(seen) == id(item)) {
            rows.push(item.clone());
        }
    }
}
