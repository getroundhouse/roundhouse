use std::collections::HashSet;

use super::Catalog;
use crate::model::{AgentDescription, AgentKind, ProviderName};

#[rrpc::message]
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AgentAvailability {
    #[n(1)]
    pub agent: AgentKind,
    #[n(2)]
    pub provider: ProviderName,
    #[n(3)]
    pub status: AvailabilityStatus,
}

#[rrpc::message(open)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AvailabilityStatus {
    /// Working hub-held credentials (even if currently out of usage) or a known ambient login on this provider.
    #[n(1)]
    Available,
    /// No credentials are configured for this agent on this provider.
    #[n(2)]
    Unconfigured,
    /// Ambient login status has not been observed yet and a check is still pending.
    #[n(3)]
    Checking,
    #[n(4)]
    Unknown,
}

impl Catalog {
    pub fn availability(&self, agent: AgentKind, provider: &ProviderName) -> Option<AvailabilityStatus> {
        if agent == AgentKind::Unknown {
            return None;
        }
        self.availability
            .as_ref()?
            .iter()
            .find(|row| row.agent == agent && row.provider == *provider)
            .map(|row| row.status)
    }

    /// Whether `agent` is configured to run on `provider`.
    /// Older hubs that omit `availability` (`None`) treat every supported agent as available.
    pub fn is_agent_available(&self, agent: AgentKind, provider: &ProviderName) -> bool {
        if self.agent(agent).is_none() {
            return false;
        }
        match &self.availability {
            None => true,
            Some(_) => self.availability(agent, provider) == Some(AvailabilityStatus::Available),
        }
    }

    /// Whether `agent` is configured to run on at least one provider on this hub.
    /// Older hubs that omit `availability` (`None`) treat every supported agent as available.
    pub fn is_agent_available_anywhere(&self, agent: AgentKind) -> bool {
        if self.agent(agent).is_none() {
            return false;
        }
        match &self.availability {
            None => true,
            Some(rows) => rows.iter().any(|row| row.agent == agent && row.status == AvailabilityStatus::Available),
        }
    }

    /// True while at least one supported agent is still checking ambient credentials on `provider`
    /// and no agent is known to be available there yet.
    pub fn is_checking_agents(&self, provider: &ProviderName) -> bool {
        self.availability.as_ref().is_some_and(|rows| any_checking(rows.iter().filter(|row| row.provider == *provider)))
    }

    /// True while at least one supported agent is still checking ambient credentials on some provider
    /// and no agent is known to be available anywhere on this hub yet.
    pub fn is_checking_agents_anywhere(&self) -> bool {
        self.availability.as_ref().is_some_and(|rows| any_checking(rows.iter()))
    }

    /// Supported agents configured to run on `provider`, in hub offer order.
    pub fn available_agents<'a>(&'a self, provider: &'a ProviderName) -> Vec<&'a AgentDescription> {
        self.agents
            .iter()
            .filter(|a| a.kind != AgentKind::Unknown && self.is_agent_available(a.kind, provider))
            .collect()
    }
}

fn any_checking<'a>(rows: impl Iterator<Item = &'a AgentAvailability>) -> bool {
    let mut checking = false;
    for row in rows.filter(|row| row.agent != AgentKind::Unknown) {
        match row.status {
            AvailabilityStatus::Available => return false,
            AvailabilityStatus::Checking => checking = true,
            AvailabilityStatus::Unconfigured | AvailabilityStatus::Unknown => {}
        }
    }
    checking
}

pub(super) fn check_availability(rows: &[AgentAvailability]) -> rrpc::Result<()> {
    let mut seen = HashSet::new();
    for row in rows {
        if row.agent != AgentKind::Unknown && !seen.insert((row.agent, &row.provider)) {
            return Err(rrpc::Error::Malformed);
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use rrpc::Apply as _;

    use super::*;
    use crate::capability::settings::{Effort, ModelCatalog};
    use crate::client::agent_catalog::{AgentDefault, Change, Choices, Entry};
    use crate::model::{ModelListKey, ModelName, Rev};
    use crate::model_scale::{ModelChoice, ModelPreferences, ScaleLevel, ScaleLevelId};

    fn described(kind: AgentKind) -> AgentDescription {
        let mut description = crate::fixtures::claude();
        description.kind = kind;
        description
    }

    #[test]
    fn availability_decodes_from_older_catalogs_handles_future_status_and_applies_changes() {
        #[rrpc::message]
        struct OlderCatalog {
            #[n(1)]
            through: Rev,
            #[n(2)]
            agents: Vec<AgentDescription>,
            #[n(3)]
            entries: Vec<Entry>,
            #[n(4)]
            defaults: Vec<AgentDefault>,
        }
        #[rrpc::message]
        enum FutureStatus {
            #[n(9)]
            Paused,
        }

        let (local, sandbox) = (ProviderName::from("local"), ProviderName::from("sandbox"));
        let older = rrpc::encode(OlderCatalog {
            through: Rev::new(2),
            agents: vec![described(AgentKind::Codex)],
            entries: vec![],
            defaults: vec![],
        })
        .unwrap();
        let mut catalog: Catalog = rrpc::decode(&older).unwrap();
        assert_eq!(catalog.availability, None);
        assert_eq!(catalog.availability(AgentKind::Codex, &local), None);
        assert_eq!(
            rrpc::decode::<AvailabilityStatus>(&rrpc::encode(FutureStatus::Paused).unwrap()),
            Ok(AvailabilityStatus::Unknown)
        );

        let row =
            |agent, provider: &ProviderName, status| AgentAvailability { agent, provider: provider.clone(), status };
        let change = Change {
            put: vec![],
            remove: vec![],
            defaults: None,
            agents: None,
            preferences: None,
            availability: Some(vec![
                row(AgentKind::Codex, &local, AvailabilityStatus::Available),
                row(AgentKind::Codex, &sandbox, AvailabilityStatus::Unconfigured),
                row(AgentKind::Unknown, &local, AvailabilityStatus::Checking),
            ]),
        };
        catalog.apply(change, 3).unwrap();
        assert_eq!(catalog.availability(AgentKind::Codex, &local), Some(AvailabilityStatus::Available));
        assert_eq!(catalog.availability(AgentKind::Codex, &sandbox), Some(AvailabilityStatus::Unconfigured));
        assert_eq!(catalog.availability(AgentKind::Unknown, &local), None);
    }

    #[test]
    fn availability_helpers_filter_unconfigured_and_report_checking_state() {
        let local = ProviderName::from("local");
        let level_id = ScaleLevelId(1);
        let prefs = ModelPreferences {
            levels: vec![ScaleLevel {
                id: level_id,
                choices: vec![
                    ModelChoice { agent: AgentKind::Codex, model: ModelName::named("orchard"), effort: Effort::High },
                    ModelChoice { agent: AgentKind::Claude, model: ModelName::named("opus"), effort: Effort::High },
                ],
            }],
            rev: Rev::default(),
            custom: true,
            start_level_id: level_id,
            speeds: Vec::new(),
        };
        let orchard = ModelCatalog {
            offered: vec![crate::fixtures::offer("orchard", "Orchard", &[Effort::High], Effort::High)],
            default_model: Some(ModelName::named("orchard")),
        };
        let mut catalog = Catalog {
            through: Rev::new(1),
            agents: vec![described(AgentKind::Codex), crate::fixtures::claude(), described(AgentKind::Unknown)],
            entries: vec![
                Entry { key: ModelListKey::Static { agent: AgentKind::Codex }, choices: Choices::Ready(orchard) },
                Entry {
                    key: ModelListKey::Static { agent: AgentKind::Claude },
                    choices: Choices::Ready(crate::fixtures::claude_models()),
                },
            ],
            defaults: vec![],
            preferences: Some(prefs),
            availability: None,
        };
        // Older hub (availability: None): every supported named agent is available.
        assert!(!catalog.is_checking_agents(&local));
        assert_eq!(
            catalog.available_agents(&local).iter().map(|a| a.kind).collect::<Vec<_>>(),
            [AgentKind::Codex, AgentKind::Claude]
        );
        assert_eq!(catalog.resolve_level(level_id, &local, None, |_| true).unwrap().agent, AgentKind::Codex);

        let row = |agent, status| AgentAvailability { agent, provider: local.clone(), status };
        // Cold start: nothing available yet and Codex still checking.
        catalog.availability = Some(vec![
            row(AgentKind::Codex, AvailabilityStatus::Checking),
            row(AgentKind::Claude, AvailabilityStatus::Unconfigured),
        ]);
        assert!(catalog.is_checking_agents(&local));
        assert!(catalog.available_agents(&local).is_empty());
        assert!(catalog.resolve_level(level_id, &local, None, |_| true).is_none());

        // Once Claude is available, Checking Codex is still hidden and skipped by resolve_level.
        catalog.availability = Some(vec![
            row(AgentKind::Codex, AvailabilityStatus::Checking),
            row(AgentKind::Claude, AvailabilityStatus::Available),
        ]);
        assert!(!catalog.is_checking_agents(&local));
        assert_eq!(catalog.available_agents(&local).iter().map(|a| a.kind).collect::<Vec<_>>(), [AgentKind::Claude]);
        assert_eq!(catalog.resolve_level(level_id, &local, None, |_| true).unwrap().agent, AgentKind::Claude);

        // Zero configured: neither checking nor available.
        catalog.availability = Some(vec![
            row(AgentKind::Codex, AvailabilityStatus::Unconfigured),
            row(AgentKind::Claude, AvailabilityStatus::Unconfigured),
        ]);
        assert!(!catalog.is_checking_agents(&local));
        assert!(catalog.available_agents(&local).is_empty());
    }

    #[test]
    fn anywhere_availability_filters_all_models_across_providers() {
        let (local, sandbox) = (ProviderName::from("local"), ProviderName::from("sandbox"));
        let orchard = ModelCatalog {
            offered: vec![crate::fixtures::offer("orchard", "Orchard", &[Effort::High], Effort::High)],
            default_model: Some(ModelName::named("orchard")),
        };
        let mut catalog = Catalog {
            through: Rev::new(1),
            agents: vec![described(AgentKind::Codex), crate::fixtures::claude(), described(AgentKind::Unknown)],
            entries: vec![
                Entry { key: ModelListKey::Static { agent: AgentKind::Codex }, choices: Choices::Ready(orchard) },
                Entry {
                    key: ModelListKey::Static { agent: AgentKind::Claude },
                    choices: Choices::Ready(crate::fixtures::claude_models()),
                },
            ],
            defaults: vec![],
            preferences: None,
            availability: None,
        };
        assert_eq!(
            catalog.all_models().map(|(a, _)| a.kind).collect::<Vec<_>>(),
            [AgentKind::Codex, AgentKind::Claude]
        );

        let row =
            |agent, provider: &ProviderName, status| AgentAvailability { agent, provider: provider.clone(), status };
        catalog.availability = Some(vec![
            row(AgentKind::Codex, &local, AvailabilityStatus::Checking),
            row(AgentKind::Claude, &local, AvailabilityStatus::Unconfigured),
        ]);
        assert!(catalog.is_checking_agents_anywhere());
        assert!(catalog.all_models().next().is_none());

        catalog.availability = Some(vec![
            row(AgentKind::Codex, &local, AvailabilityStatus::Checking),
            row(AgentKind::Claude, &local, AvailabilityStatus::Unconfigured),
            row(AgentKind::Claude, &sandbox, AvailabilityStatus::Available),
        ]);
        assert!(!catalog.is_checking_agents_anywhere());
        assert!(catalog.is_agent_available_anywhere(AgentKind::Claude));
        assert!(!catalog.is_agent_available_anywhere(AgentKind::Codex));
        assert_eq!(catalog.all_models().map(|(a, _)| a.kind).collect::<Vec<_>>(), [AgentKind::Claude]);

        catalog.availability = Some(vec![
            row(AgentKind::Codex, &local, AvailabilityStatus::Unconfigured),
            row(AgentKind::Claude, &local, AvailabilityStatus::Unconfigured),
        ]);
        assert!(!catalog.is_checking_agents_anywhere());
        assert!(catalog.all_models().next().is_none());
    }
}
