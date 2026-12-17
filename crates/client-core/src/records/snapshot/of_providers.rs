use protocol::model::{ConfiguredProvider, Observation, ObservationKey, Observed, ProviderDeclaration, ProviderName};
use protocol::provider::WorkerFilesystem;

use super::Snapshot;
use super::observed::said;

impl Snapshot {
    pub fn providers(&self) -> &[ConfiguredProvider] {
        &self.records.providers
    }

    pub fn provider_declaration(&self, name: &ProviderName) -> &Observed<ProviderDeclaration> {
        let key = ObservationKey::ProviderDeclared { name: name.clone() };
        match self.observation(&key) {
            Some(Observation::ProviderDeclared { declaration, .. }) => declaration,
            _ => &Observed::NotKnown,
        }
    }

    // Goes at client protocol 7. Until the configuration read is required, older hubs supply records.
    pub fn provider_configurations(&self) -> protocol::client::providers::Configurations {
        use protocol::client::providers::{Configurations, Display};

        let items = self.providers().to_vec();
        let display = items
            .iter()
            .filter_map(|row| {
                let last = said(self.provider_declaration(&row.name))?;
                Some((row.name.clone(), Display::from(last)))
            })
            .collect();
        // The legacy feed has no visibility guarantee across rows.
        Configurations { through: protocol::model::Rev::default(), items, display }
    }

    /// A folder still needs a remote for a provider that is temporarily disconnected.
    pub fn has_provider_with_separate_filesystem(&self) -> bool {
        self.providers().iter().any(|p| {
            said(self.provider_declaration(&p.name))
                .is_some_and(|d| d.environment.filesystem == WorkerFilesystem::Separate)
        })
    }
}

#[cfg(test)]
mod tests {
    use protocol::client::HubNotice;
    use protocol::model::{ProviderStatus, Records, Rev};
    use protocol::provider::{Capabilities, WorkerEnvironment};

    use super::*;
    use crate::records::HubRecords;

    #[test]
    fn the_folder_warning_follows_the_last_declaration_until_the_provider_goes() {
        let mut held = HubRecords::default();
        let name = ProviderName::from("remote");
        let provider = ConfiguredProvider {
            settings: None,
            kind: None,
            name: name.clone(),
            is_default: true,
            status: ProviderStatus::Connecting,
            rev: Rev::new(1),
        };
        held.apply_list(Records { providers: vec![provider.clone()], rev: Rev::new(1), ..Records::default() });
        assert!(!held.snapshot().has_provider_with_separate_filesystem());
        let value = ProviderDeclaration {
            info: None,
            capabilities: Capabilities::default(),
            environment: WorkerEnvironment::default(),
        };
        held.apply_notice(HubNotice::Observation(Observation::ProviderDeclared {
            name: name.clone(),
            declaration: Observed::AsOf { value, as_of_ms: 500 },
            rev: Rev::new(2),
        }));
        held.apply_notice(HubNotice::Provider(ConfiguredProvider {
            status: ProviderStatus::Disconnected,
            rev: Rev::new(3),
            ..provider.clone()
        }));
        held.apply_notice(HubNotice::Provider(provider));
        assert_eq!(held.snapshot().providers()[0].status, ProviderStatus::Disconnected);
        assert!(held.snapshot().has_provider_with_separate_filesystem());

        held.connected_again();
        held.apply_list(Records::default());
        assert!(!held.snapshot().has_provider_with_separate_filesystem());
        assert!(held.snapshot().providers().is_empty());
        assert_eq!(held.snapshot().provider_declaration(&name), &Observed::NotKnown);
    }
}
