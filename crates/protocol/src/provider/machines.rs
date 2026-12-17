//! The machines a provider can supply to one hub. Public details never identify the connection.

use std::collections::HashSet;
use std::time::Duration;

use super::{
    Capabilities, ClonePersistence, Feature, ProviderInfo, WorkerEnvironment, WorkerFilesystem, WorkerMachines,
};
use crate::model::{HubId, ProviderDeclaration, WorkerTarget};

#[rrpc::message]
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Binding {
    #[n(1)]
    pub hub: HubId,
    /// The worker must match the hub even when the provider came from a different release.
    #[n(2)]
    pub worker_build: String,
}

impl Binding {
    pub fn is_valid(&self) -> bool {
        identifier(self.hub.as_str()) && identifier(&self.worker_build)
    }
}

#[rrpc::message]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GithubCredentials {
    #[n(1)]
    Machine,
    #[n(2)]
    Supplied,
}

#[rrpc::message]
#[derive(Clone, Debug, PartialEq, Eq)]
#[expect(clippy::struct_excessive_bools, reason = "each provider capability is independent")]
pub struct Declaration {
    #[n(1)]
    pub provider: String,
    #[n(2)]
    pub build: String,
    #[n(3)]
    pub info: Option<ProviderInfo>,
    #[n(4)]
    pub environment: WorkerEnvironment,
    #[n(5)]
    pub github: GithubCredentials,
    #[n(6)]
    pub targets: Vec<WorkerTarget>,
    #[n(7)]
    pub filesystem_survives_stop: bool,
    #[n(8)]
    pub sizes: bool,
    #[n(9)]
    pub base_images: bool,
    #[n(10)]
    pub snapshots: bool,
}

impl Declaration {
    pub fn new(provider: String, build: String, declared: ProviderDeclaration) -> Self {
        let ProviderDeclaration { info, capabilities, environment } = declared;
        Self {
            provider,
            build,
            info,
            environment,
            github: if capabilities.has(Feature::ProjectGithub) {
                GithubCredentials::Supplied
            } else {
                GithubCredentials::Machine
            },
            filesystem_survives_stop: capabilities.has(Feature::FilesystemSurvivesStop),
            sizes: capabilities.has(Feature::Sizes),
            base_images: capabilities.has(Feature::BaseImages),
            snapshots: capabilities.has(Feature::Snapshots),
            targets: capabilities.targets,
        }
    }

    /// Unknown placement must never give a worker paths on the hub or access to its credentials.
    pub fn validate(&self) -> rrpc::Result<()> {
        let mut seen = HashSet::new();
        if !identifier(&self.provider)
            || !identifier(&self.build)
            || self.environment.filesystem == WorkerFilesystem::Unknown
            || self.environment.clones == ClonePersistence::Unknown
            || self.environment.machines == WorkerMachines::Unknown
            || self.targets.iter().any(|target| !identifier(target.as_str()) || !seen.insert(target))
            || self
                .info
                .iter()
                .flat_map(|info| std::iter::once(&info.first).chain(&info.second))
                .any(|detail| !text(&detail.label) || !text(&detail.value))
        {
            return Err(rrpc::Error::Malformed);
        }
        Ok(())
    }
}

impl TryFrom<Declaration> for ProviderDeclaration {
    type Error = rrpc::Error;

    fn try_from(value: Declaration) -> rrpc::Result<Self> {
        value.validate()?;
        let features = [
            (value.filesystem_survives_stop, Feature::FilesystemSurvivesStop),
            (value.sizes, Feature::Sizes),
            (value.base_images, Feature::BaseImages),
            (value.github == GithubCredentials::Supplied, Feature::ProjectGithub),
            (value.snapshots, Feature::Snapshots),
        ]
        .into_iter()
        .filter_map(|(supported, feature)| supported.then_some(feature))
        .collect();
        Ok(Self {
            info: value.info,
            capabilities: Capabilities { targets: value.targets, features },
            environment: value.environment,
        })
    }
}

pub(super) fn identifier(value: &str) -> bool {
    text(value) && !matches!(value, "." | "..") && !value.contains(['/', '\\']) && !value.contains(char::is_whitespace)
}

fn text(value: &str) -> bool {
    !value.trim().is_empty() && !value.contains(char::is_control)
}

#[must_use]
#[rrpc::message]
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum OpenOutcome {
    #[n(1)]
    Opened(#[n(1)] Declaration),
    #[n(2)]
    AlreadyBound,
    #[n(3)]
    Unavailable,
}

// The declaration is local to the provider. Provisioning a machine has a separate budget.
pub const OPEN_TIMEOUT: Duration = Duration::from_secs(3);

#[rrpc::service]
pub trait Machines {
    /// Repeating the same binding returns this child's declaration. Another hub or worker build needs a new child.
    #[rpc(timeout = OPEN_TIMEOUT, retry = safe)]
    fn open(binding: Binding) -> Command<OpenOutcome>;
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::provider::{ProviderDetail, ProviderInfo};

    #[test]
    fn only_an_explicit_credential_source_enables_project_github() {
        let model = ProviderDeclaration {
            info: Some(ProviderInfo {
                first: ProviderDetail { label: "Host".into(), value: "Test".into() },
                second: None,
            }),
            capabilities: Capabilities {
                targets: vec!["aarch64-unknown-linux-gnu".into()],
                features: vec![Feature::Sizes, Feature::BaseImages, Feature::Unknown],
            },
            environment: WorkerEnvironment::default(),
        };
        let mut declaration = Declaration::new("provider".into(), "1.0".into(), model.clone());
        assert_eq!(declaration.github, GithubCredentials::Machine);
        let machine = ProviderDeclaration::try_from(declaration.clone()).unwrap();
        assert!(!machine.capabilities.has(Feature::ProjectGithub));
        assert_eq!(machine.info, model.info);
        assert_eq!(machine.capabilities.targets, model.capabilities.targets);
        assert!(machine.capabilities.has(Feature::BaseImages));
        assert!(machine.capabilities.has(Feature::Sizes));

        declaration.github = GithubCredentials::Supplied;
        let supplied = ProviderDeclaration::try_from(declaration).unwrap();
        assert!(supplied.capabilities.has(Feature::ProjectGithub));
    }

    #[test]
    fn reject_unknown_placement_bad_public_details_and_ambiguous_targets_before_use() {
        let valid = Declaration::new(
            "provider".into(),
            "1.0".into(),
            ProviderDeclaration {
                info: None,
                capabilities: Capabilities::default(),
                environment: WorkerEnvironment::default(),
            },
        );
        let mut bad = valid.clone();
        bad.environment.filesystem = WorkerFilesystem::Unknown;
        assert_eq!(bad.validate(), Err(rrpc::Error::Malformed));
        bad = valid.clone();
        bad.environment.clones = ClonePersistence::Unknown;
        assert_eq!(bad.validate(), Err(rrpc::Error::Malformed));

        for invalid in [
            Declaration { provider: String::new(), ..valid.clone() },
            Declaration { build: "../build".into(), ..valid.clone() },
            Declaration { targets: vec!["".into()], ..valid.clone() },
            Declaration { targets: vec!["same".into(), "same".into()], ..valid.clone() },
            Declaration {
                info: Some(ProviderInfo {
                    first: ProviderDetail { label: "Host".into(), value: "A".into() },
                    second: Some(ProviderDetail { label: "Zone".into(), value: "one\ntwo".into() }),
                }),
                ..valid
            },
        ] {
            assert_eq!(ProviderDeclaration::try_from(invalid), Err(rrpc::Error::Malformed));
        }
    }
}
