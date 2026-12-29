//! What Settings follows of the hub's lists, for as long as it shows.

use client_core::records::Snapshot;
use client_core::{ClientError, Published};
use client_ui::{CommandHandle, use_command, use_subscription};
use gpui_kit::{App, EntityId, Window};
use protocol::client::providers::Configurations;
use protocol::client::switches::{HubSwitchesClient, SetOutcome, Switch};

use super::Within;

pub(super) struct Switches {
    pub keep_awake: Option<Preference>,
    pub browser: Option<Preference>,
    pub updates: Option<Preference>,
    pub skip_checks: Option<Preference>,
    pub credit_models: Option<Preference>,
    pub codex_apps: Option<Preference>,
    pub local_github: Option<Preference>,
    pub local_aws: Option<Preference>,
    pub public_address: Option<Preference>,
    pub title_updates: Option<Preference>,
    /// Settings has no switch for it yet.
    pub computer_use: bool,
}

#[derive(Clone)]
pub(super) struct Preference {
    pub on: bool,
    /// Whether the hub may have changed it since, while this device connects again.
    pub stale: bool,
    pub save: CommandHandle,
    api: HubSwitchesClient,
    setting: Switch,
}

impl Preference {
    pub(super) fn change(&self, on: bool) -> rrpc::Command<SetOutcome> {
        self.api.set(self.setting, on)
    }

    pub(super) fn set(&self, on: bool, cx: &mut App) {
        self.save.start("change the hub setting", self.change(on), cx);
    }
}

pub(super) fn switches(
    api: &HubSwitchesClient,
    settings: EntityId,
    window: &mut Window,
    cx: &mut App,
) -> Option<Switches> {
    let key = format!("hub-switches-{settings}");
    let switches = use_subscription(key.clone(), api.current(), window, cx);
    let current = switches.current().ok()??;
    let values = current.value;
    let mut control = |setting| {
        let on = values.value(setting)?;
        let save = use_command(format!("{key}-{setting:?}"), window, cx);
        Some(Preference { on, stale: !current.fresh, save, api: api.clone(), setting })
    };
    Some(Switches {
        keep_awake: control(Switch::KeepAwake),
        browser: control(Switch::Browser),
        updates: control(Switch::AutomaticUpdates),
        skip_checks: control(Switch::AllowAskedInFullAccess),
        credit_models: control(Switch::UsageCreditModels),
        codex_apps: control(Switch::CodexApps),
        local_github: control(Switch::LocalProjectGithub),
        local_aws: control(Switch::LocalProjectAws),
        public_address: control(Switch::PublicAddress),
        title_updates: control(Switch::KeepTitlesUpToDate),
        computer_use: values.computer_on == Some(true),
    })
}

impl Within {
    pub(super) fn configurations(
        &self,
        records: &Snapshot,
        window: &mut Window,
        cx: &mut App,
    ) -> Result<Published<Configurations>, String> {
        let key = format!("provider-list-{}", self.chosen.entity_id());
        use_subscription(key, self.providers.configurations(), window, cx)
            .configurations(records)
            .map_err(|error| ClientError::from(error).to_string())?
            .ok_or_else(|| "Waiting for the hub…".into())
    }
}
