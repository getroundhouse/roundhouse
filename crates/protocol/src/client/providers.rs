//! The picker and machine pages share the hub's saved connections and last public display details.
use std::collections::BTreeMap;
use std::time::Duration;

use rrpc::{Error, Result};

use crate::model::{ConfiguredProvider, Project, ProjectId, ProviderDeclaration, ProviderName, Rev};
use crate::provider::{Feature, ProviderInfo, WorkerFilesystem};

#[rrpc::message]
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Configurations {
    #[n(1)]
    pub through: Rev,
    #[n(2)]
    pub items: Vec<ConfiguredProvider>,
    /// Last announced display details survive a disconnect. They never authorize a provider operation.
    #[n(3)]
    pub display: BTreeMap<ProviderName, Display>,
}

#[rrpc::message]
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Display {
    #[n(1)]
    pub info: Option<ProviderInfo>,
    #[n(2)]
    pub sizes: bool,
    #[n(3)]
    pub base_images: bool,
    // Goes at client protocol 8. Early Client 7 hubs omit these hints. Warn only on a known yes.
    #[n(4)]
    pub separate_filesystem: Option<bool>,
    #[n(5)]
    pub project_github: Option<bool>,
}

impl From<&ProviderDeclaration> for Display {
    fn from(value: &ProviderDeclaration) -> Self {
        Self {
            info: value.info.clone(),
            sizes: value.capabilities.has(Feature::Sizes),
            base_images: value.capabilities.has(Feature::BaseImages),
            separate_filesystem: Some(value.environment.filesystem == WorkerFilesystem::Separate),
            project_github: Some(value.capabilities.has(Feature::ProjectGithub)),
        }
    }
}

impl Configurations {
    pub fn get(&self, name: &ProviderName) -> Option<&ConfiguredProvider> {
        self.items.iter().find(|p| p.name == *name)
    }

    /// A folder still needs a remote while a provider is disconnected.
    pub fn has_separate_filesystem(&self) -> bool {
        self.display.values().any(|d| d.separate_filesystem == Some(true))
    }

    pub fn info(&self, name: &ProviderName) -> Option<&ProviderInfo> {
        self.display.get(name)?.info.as_ref()
    }

    /// Those a new workspace of `project` can be made on, by name.
    pub fn usable_by<'a, 'p>(
        &'a self,
        project: &'p ProjectId,
    ) -> impl Iterator<Item = &'a ConfiguredProvider> + use<'a, 'p> {
        self.items.iter().filter(move |provider| provider.available_to(project))
    }

    /// Where a new workspace of `project` runs unless another provider is chosen: where the project runs, or else
    /// the hub's default, as the hub decides.
    pub fn default_for<'a>(&'a self, project: &'a Project) -> Option<&'a ProviderName> {
        let hubs = || self.items.iter().find(|provider| provider.is_default).map(|provider| &provider.name);
        project.preferred_provider().or_else(hubs)
    }
}

impl rrpc::Apply<Self> for Configurations {
    fn validate(&self, through: u64) -> Result<()> {
        let mut previous = None;
        let mut default = false;
        if self.through.get() != through {
            return Err(Error::Malformed);
        }
        for row in &self.items {
            let (name, rev, is_default) = (&row.name, row.rev, row.is_default);
            // A missing imported default is meaningful. Never elect a replacement.
            if previous >= Some(name) || rev == Rev::default() || rev > self.through || default && is_default {
                return Err(Error::Malformed);
            }
            previous = Some(name);
            default |= is_default;
        }
        if self.display.keys().any(|name| self.items.binary_search_by(|row| row.name.cmp(name)).is_err()) {
            return Err(Error::Malformed);
        }
        Ok(())
    }

    fn apply(&mut self, next: Self, through: u64) -> Result<()> {
        next.validate(through)?;
        *self = next;
        Ok(())
    }

    fn progress(&mut self, through: u64) -> Result<()> {
        self.through = Rev::new(through);
        Ok(())
    }
}

#[must_use]
#[rrpc::message]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TestOutcome {
    #[n(1)]
    Reachable,
    #[n(2)]
    Missing,
    #[n(3)]
    EnvironmentUnavailable,
    #[n(4)]
    InventoryUnavailable,
}

// One budget covers contacting the provider and reading its inventory.
pub const EXTERNAL_TIMEOUT: Duration = Duration::from_secs(15);

#[rrpc::message]
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LocalStorage {
    #[n(1)]
    pub folder: String,
    #[n(2)]
    pub default_folder: String,
    #[n(3)]
    pub revision: u64,
    #[n(4)]
    pub problem: Option<String>,
}

#[rrpc::message]
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum StorageOutcome {
    #[n(1)]
    Saved(#[n(1)] LocalStorage),
    #[n(2)]
    Refused(#[n(1)] String),
    #[n(3)]
    Changed(#[n(1)] LocalStorage),
}

#[rrpc::service]
pub trait Providers {
    /// Both sides of a default switch and the revision checked on Save belong to the same reading.
    #[subscription]
    fn configurations() -> State<Configurations, Configurations>;

    /// Use the configured connection's stable key, even after its display name changes.
    /// A timeout leaves reachability unknown.
    #[rpc(timeout = EXTERNAL_TIMEOUT)]
    fn test(provider: ProviderName) -> Query<TestOutcome>;

    #[rpc(timeout = EXTERNAL_TIMEOUT)]
    fn storage() -> Query<LocalStorage>;

    #[rpc(timeout = EXTERNAL_TIMEOUT)]
    fn change_storage(folder: String, expected: u64) -> Command<StorageOutcome>;
}

#[cfg(test)]
mod tests {
    use rrpc::Apply as _;

    use super::*;
    use crate::model::ProviderStatus;

    #[test]
    fn a_new_provider_status_stays_unknown_and_a_malformed_one_cannot_say_connected() {
        #[rrpc::message]
        enum FutureStatus {
            #[n(6)]
            New,
        }
        let encoded = rrpc::encode(FutureStatus::New).unwrap();
        assert_eq!(rrpc::decode::<ProviderStatus>(&encoded), Ok(ProviderStatus::Unknown));
        assert_eq!(serde_json::from_str::<ProviderStatus>(r#""new""#).unwrap(), ProviderStatus::Unknown);
        assert_eq!(rrpc::encode(ProviderStatus::Connected).unwrap(), [0x82, 2, 0xa0]);
        assert_eq!(rrpc::decode(&[0x82, 2, 0xa1, 1, 0xf5]), Ok(ProviderStatus::Connected));
        for invalid in [&[0x81, 2][..], &[0x82, 2], &[0x82, 2, 0x80], &[0x82, 2, 0xa1, 1]] {
            assert_eq!(rrpc::decode::<ProviderStatus>(invalid), Err(rrpc::Error::Malformed));
        }
    }

    #[test]
    fn a_bad_replacement_leaves_the_complete_picker_intact() {
        let row = |name: &str| ConfiguredProvider {
            name: name.into(),
            settings: None,
            kind: None,
            is_default: false,
            status: ProviderStatus::Disconnected,
            rev: Rev::new(4),
        };
        let before =
            Configurations { items: vec![row("farm"), row("local")], through: Rev::new(5), display: BTreeMap::new() };
        before.validate(5).unwrap();
        let mut baseline = before.clone();
        baseline.through = Rev::new(6);
        baseline.validate(6).unwrap();
        for change in [
            |list: &mut Configurations| list.items.reverse(),
            |list: &mut Configurations| list.items[0].rev = Rev::default(),
            |list: &mut Configurations| list.items.iter_mut().for_each(|p| p.is_default = true),
            |list: &mut Configurations| list.items[1].name = "farm".into(),
            |list: &mut Configurations| list.items[0].rev = Rev::new(7),
            |list: &mut Configurations| {
                list.display.insert(
                    "gone".into(),
                    Display {
                        info: None,
                        sizes: true,
                        base_images: true,
                        separate_filesystem: None,
                        project_github: None,
                    },
                );
            },
        ] {
            let mut next = baseline.clone();
            change(&mut next);
            let mut held = before.clone();
            assert_eq!(held.apply(next, 6), Err(Error::Malformed));
            assert_eq!(held, before);
        }
    }

    #[test]
    fn a_new_workspace_runs_where_its_project_does_or_on_the_hubs_default_among_those_it_can_use() {
        use crate::model::{MachineSettings, ProviderSettings};
        let row = |name: &str, is_default, only: Option<&str>| ConfiguredProvider {
            name: name.into(),
            settings: Some(ProviderSettings { project: only.map(Into::into), ..ProviderSettings::default() }),
            kind: None,
            is_default,
            status: ProviderStatus::Connected,
            rev: Rev::new(1),
        };
        let items = vec![row("local", false, None), row("sandbox", true, None), row("theirs", false, Some("two"))];
        let list = Configurations { items, through: Rev::new(1), display: BTreeMap::new() };
        let mut project = crate::fixtures::project("one");
        let usable = |id: &ProjectId| list.usable_by(id).map(|p| p.name.as_str()).collect::<Vec<_>>();

        assert_eq!(
            (usable(&project.id), usable(&"two".into())),
            (vec!["local", "sandbox"], vec!["local", "sandbox", "theirs"])
        );
        assert_eq!(list.default_for(&project).map(ProviderName::as_str), Some("sandbox"));
        project.machines.insert("local".into(), MachineSettings { preferred: true, ..MachineSettings::default() });
        assert_eq!(list.default_for(&project).map(ProviderName::as_str), Some("local"));
    }

    #[test]
    fn an_earlier_display_supplies_neither_warning() {
        #[rrpc::message]
        struct Earlier {
            #[n(1)]
            info: Option<ProviderInfo>,
            #[n(2)]
            sizes: bool,
            #[n(3)]
            base_images: bool,
        }

        let earlier = Earlier { info: None, sizes: true, base_images: false };
        let mut display: Display = rrpc::decode(&rrpc::encode(earlier).unwrap()).unwrap();
        assert_eq!((display.separate_filesystem, display.project_github), (None, None));

        display.separate_filesystem = Some(true);
        display.project_github = Some(false);
        let read: Earlier = rrpc::decode(&rrpc::encode(display).unwrap()).unwrap();
        assert!(read.sizes && !read.base_images && read.info.is_none());
    }
}
