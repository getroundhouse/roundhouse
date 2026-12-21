use std::collections::HashSet;

use protocol::capability::settings::{ModelCatalog, ModelOffer, Speed};
use protocol::client::agent_catalog::Resolved;
use protocol::model::{AgentKind, ModelName};
use serde_json::{Value, json};

use super::super::input::invalid;
use super::super::pages::page;
use super::super::values::optional;
use super::current::Models;
use crate::hub::tools::mcp::selection;

impl Models<'_> {
    pub(super) fn catalog(&self, filter: Option<AgentKind>, after: usize) -> Result<Value, Value> {
        let mut unavailable = Vec::new();
        let mut offers = Vec::new();
        for agent in AgentKind::ALL.into_iter().filter(|a| filter.is_none_or(|f| f == *a)) {
            let reason = match self.catalog.for_new_chat(agent, self.provider) {
                Resolved::Ready { models, .. } => {
                    offers.extend(selectors(models).map(|(name, offer)| (agent, name, offer)));
                    continue;
                }
                Resolved::Loading { .. } => "Models are loading.",
                Resolved::Failed { .. } => "Model discovery failed.",
                Resolved::Empty { .. } => "The agent offered no models.",
                Resolved::Unavailable { .. } | Resolved::Missing => "No catalog available here.",
            };
            unavailable.push(json!({"agent":agent,"reason":reason}));
        }
        if after > 0 && after >= offers.len() {
            return Err(invalid("after"));
        }
        let groups = offers.iter().enumerate().skip(after).map(|(i, &(agent, name, offer))| {
            let speed = offer.preferred_speed(self.prefs.usual_speed(agent, name));
            let next = (i + 1 < offers.len()).then(|| json!({"after":i+1}));
            ([model(agent, name, offer, &speed)], next)
        });
        Ok(page(json!({"unavailable_agents":unavailable}), |v| &mut v["models"], groups))
    }
}

/// A pin might also have its own offer, or several aliases. Resolve it as the start will.
fn selectors(models: &ModelCatalog) -> impl Iterator<Item = (&ModelName, &ModelOffer)> {
    let mut seen = HashSet::new();
    models
        .offered
        .iter()
        .flat_map(|m| std::iter::once(&m.model).chain(&m.resolved_model))
        .filter(move |&id| seen.insert(id))
        .filter_map(|id| Some((id, models.offer(id)?)))
}

fn model(agent: AgentKind, name: &ModelName, offer: &ModelOffer, usual: &Speed) -> Value {
    let efforts: Vec<_> = offer
        .efforts
        .iter()
        .filter_map(|e| {
            let id = e.id().as_str()?;
            Some(json!({"id":id, "label":e.label().unwrap_or(id)}))
        })
        .collect();
    let mut speeds = Vec::new();
    let mut selections = Vec::new();
    for speed in std::iter::once(&Speed::Standard).chain(offer.speeds.iter().filter(|s| !s.is_standard())) {
        let Some(id) = speed.id() else { continue };
        let label = offer.speed_info.as_ref().and_then(|info| info.labels.iter().find(|s| &s.id == speed));
        let label = label.map_or(
            match speed {
                Speed::Standard => "Standard",
                Speed::Fast => "Fast",
                Speed::Flex => "Flex",
                Speed::Named(_) | Speed::Unknown => id,
            },
            |tier| tier.name.as_str(),
        );
        speeds.push(json!({"id":id, "label":label}));
        let mut add = |effort: Option<&str>| {
            selections.push(optional(json!({"effort":effort, "speed":id,
                "selection_id":selection::id(agent, name, effort, id)})));
        };
        if offer.efforts.is_empty() {
            add(None);
        }
        for effort in offer.efforts.iter().filter_map(|e| e.id().as_str()) {
            add(Some(effort));
        }
    }
    let mut row = optional(json!({"agent":agent, "model":name,"label":offer.label,
        "resolves_to":offer.resolved_model.as_ref().filter(|&id| id != name),
        "default_effort":offer.default_effort.as_ref().and_then(|e| e.as_str()),
        "usual_speed":usual.id()}));
    row["efforts"] = Value::Array(efforts);
    row["speeds"] = Value::Array(speeds);
    row["selections"] = Value::Array(selections);
    row
}
